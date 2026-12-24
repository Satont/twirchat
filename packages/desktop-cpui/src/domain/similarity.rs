use std::collections::{HashMap, VecDeque};

use crate::model::{
    Account, MessageKind, MessageSimilaritySettings, NormalizedChatMessage, Platform,
};

const CLASSIFICATION_LIMIT: usize = 4_000;
const MAX_TRACKED_CHANNELS: usize = 256;

/// Exact longest common contiguous UTF-16 substring score, case-sensitive.
/// Matches `packages/desktop/src/services/message-similarity.ts`.
pub fn message_similarity_score(first: &str, second: &str) -> f64 {
    let a: Vec<u16> = first.encode_utf16().collect();
    let b: Vec<u16> = second.encode_utf16().collect();
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let (shorter, longer) = if a.len() <= b.len() {
        (&a[..], &b[..])
    } else {
        (&b[..], &a[..])
    };
    let mut row = vec![0u32; shorter.len() + 1];
    let mut longest = 0u32;
    for &outer in longer {
        for inner in (1..=shorter.len()).rev() {
            let len = if outer == shorter[inner - 1] {
                row[inner - 1] + 1
            } else {
                0
            };
            row[inner] = len;
            if len > longest {
                longest = len;
            }
        }
    }
    f64::from(longest) / (a.len().max(b.len()).max(1) as f64)
}

/// Tests whether `message_similarity_score(first, second) > threshold` using a fast
/// contiguous-window substring check.
pub fn exceeds_message_similarity(first: &str, second: &str, threshold: f64) -> bool {
    if !threshold.is_finite() || !(0.0..=1.0).contains(&threshold) {
        return false;
    }
    let a: Vec<u16> = first.encode_utf16().collect();
    let b: Vec<u16> = second.encode_utf16().collect();
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let length = a.len().max(b.len());
    let mut required = ((threshold * length as f64).floor() as usize) + 1;
    while required > 1 && ((required - 1) as f64 / length as f64) > threshold {
        required -= 1;
    }
    while (required as f64 / length as f64) <= threshold {
        required += 1;
    }
    let (shorter, longer) = if a.len() <= b.len() {
        (&a[..], &b[..])
    } else {
        (&b[..], &a[..])
    };
    if required > shorter.len() {
        return false;
    }
    if a == b {
        return true;
    }
    for start in 0..=(shorter.len() - required) {
        let needle = &shorter[start..start + required];
        if longer.windows(required).any(|w| w == needle) {
            return true;
        }
    }
    false
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MessageSimilarityFlags {
    pub similar: bool,
    pub gray: bool,
    pub trigger_highlights: bool,
}

#[derive(Debug, Clone)]
struct PreviousMessage {
    id: String,
    text: String,
    timestamp_ms: i64,
    author: String,
}

pub struct MessageSimilarityClassifier {
    settings: MessageSimilaritySettings,
    own_accounts: Vec<(Platform, String, String)>,
    history: HashMap<String, Vec<PreviousMessage>>,
    channel_order: VecDeque<String>,
    classifications: HashMap<String, (String, bool)>,
    classification_keys: VecDeque<String>,
}

impl MessageSimilarityClassifier {
    pub fn new(settings: MessageSimilaritySettings, own_accounts: &[Account]) -> Self {
        Self {
            settings,
            own_accounts: own_accounts
                .iter()
                .map(|a| (a.platform, a.platform_user_id.clone(), a.username.clone()))
                .collect(),
            history: HashMap::new(),
            channel_order: VecDeque::new(),
            classifications: HashMap::new(),
            classification_keys: VecDeque::new(),
        }
    }

    pub fn configure(
        &mut self,
        settings: MessageSimilaritySettings,
        own_accounts: Option<&[Account]>,
    ) {
        self.settings = settings;
        if let Some(accounts) = own_accounts {
            self.own_accounts = accounts
                .iter()
                .map(|a| (a.platform, a.platform_user_id.clone(), a.username.clone()))
                .collect();
        }
        let max_messages = self.settings.max_messages;
        for list in self.history.values_mut() {
            list.truncate(max_messages);
        }
    }

    pub fn get_similarity(&self, message: &NormalizedChatMessage) -> Option<bool> {
        self.classifications
            .get(&message_key(message))
            .map(|&(_, sim)| sim)
    }

    pub fn classify_incoming(&mut self, message: &NormalizedChatMessage) -> MessageSimilarityFlags {
        let channel_key = similarity_channel_key(message);
        let id = message_key(message);
        if let Some(&(_, similar)) = self.classifications.get(&id) {
            return self.flags(similar);
        }

        let prior = self.history.get(&channel_key).cloned().unwrap_or_default();
        if prior.iter().any(|p| p.id == id) {
            return self.flags(false);
        }

        let incoming = PreviousMessage {
            id: id.clone(),
            text: message.text.clone(),
            timestamp_ms: message.timestamp_ms,
            author: author_key(message),
        };

        let is_own = self.settings.exclude_own
            && self.own_accounts.iter().any(|(platform, uid, uname)| {
                *platform == message.platform
                    && (uid == &message.author.id
                        || message.author.username.as_deref() == Some(uname.as_str()))
            });

        let mut similar = false;
        if self.settings.enabled
            && message.kind != MessageKind::System
            && matches!(message.platform, Platform::Twitch | Platform::Kick)
            && !is_own
        {
            for prev in &prior {
                let elapsed_secs = (incoming.timestamp_ms - prev.timestamp_ms) / 1000;
                if elapsed_secs >= i64::from(self.settings.delay_seconds) {
                    break;
                }
                if self.settings.same_user_only && prev.author != incoming.author {
                    continue;
                }
                if exceeds_message_similarity(&incoming.text, &prev.text, self.settings.threshold) {
                    similar = true;
                    break;
                }
            }
        }

        let mut next_history = Vec::with_capacity(self.settings.max_messages);
        if self.settings.max_messages > 0 {
            next_history.push(incoming);
            for prev in prior
                .into_iter()
                .take(self.settings.max_messages.saturating_sub(1))
            {
                next_history.push(prev);
            }
        }
        self.remember_channel(channel_key.clone(), next_history);

        if self.settings.enabled {
            self.remember_classification(id, channel_key, similar);
        }

        self.flags(similar)
    }

    pub fn reset(&mut self, channel_key: Option<&str>) {
        match channel_key {
            None => {
                self.history.clear();
                self.channel_order.clear();
                self.classifications.clear();
                self.classification_keys.clear();
            }
            Some(key) => {
                self.history.remove(key);
                self.channel_order.retain(|k| k != key);
                self.classifications.retain(|_, (ck, _)| ck != key);
                self.classification_keys
                    .retain(|id| self.classifications.contains_key(id));
            }
        }
    }

    fn flags(&self, similar: bool) -> MessageSimilarityFlags {
        MessageSimilarityFlags {
            similar,
            gray: similar && self.settings.gray_similar,
            trigger_highlights: !similar
                || (!self.settings.hide_similar && self.settings.shown_similar_trigger_highlights),
        }
    }

    fn remember_channel(&mut self, key: String, messages: Vec<PreviousMessage>) {
        if !self.history.contains_key(&key) {
            if self.history.len() >= MAX_TRACKED_CHANNELS
                && let Some(oldest) = self.channel_order.pop_front()
            {
                self.history.remove(&oldest);
            }
            self.channel_order.push_back(key.clone());
        }
        self.history.insert(key, messages);
    }

    fn remember_classification(&mut self, id: String, channel_key: String, similar: bool) {
        if !self.classifications.contains_key(&id) {
            if self.classification_keys.len() >= CLASSIFICATION_LIMIT
                && let Some(oldest) = self.classification_keys.pop_front()
            {
                self.classifications.remove(&oldest);
            }
            self.classification_keys.push_back(id.clone());
        }
        self.classifications.insert(id, (channel_key, similar));
    }
}

pub fn similarity_channel_key(message: &NormalizedChatMessage) -> String {
    format!("{}:{}", message.platform.as_str(), message.channel_id)
}

fn author_key(message: &NormalizedChatMessage) -> String {
    let name = message
        .author
        .username
        .as_deref()
        .filter(|s| !s.is_empty())
        .unwrap_or(if !message.author.id.is_empty() {
            &message.author.id
        } else {
            &message.author.display_name
        });
    format!("{}:{name}", message.platform.as_str())
}

fn message_key(message: &NormalizedChatMessage) -> String {
    format!(
        "{}:{}:{}{}",
        message.platform.as_str(),
        message.channel_id.len(),
        message.channel_id,
        message.id
    )
}
