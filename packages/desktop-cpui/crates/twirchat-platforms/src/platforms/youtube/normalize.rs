use std::collections::{HashMap, VecDeque};

use chrono::DateTime;

use super::proto::LiveChatMessageListResponse;
use crate::model::{
    ChatAuthor, ChatBadge, EventUser, MessageKind, ModerationAction, ModerationOutcome,
    NormalizedChatMessage, NormalizedEvent, NormalizedEventKind, Platform,
};
use crate::net::http::now_unix_ms;

const MAX_SEEN: usize = 10_000;

#[derive(Debug, Default)]
pub struct YouTubeChatBatch {
    pub messages: Vec<NormalizedChatMessage>,
    pub events: Vec<NormalizedEvent>,
    pub moderation: Vec<ModerationOutcome>,
    pub ended: bool,
}

struct BoundedMap<V> {
    map: HashMap<String, V>,
    order: VecDeque<String>,
    cap: usize,
}

impl<V> BoundedMap<V> {
    fn new(cap: usize) -> Self {
        Self {
            map: HashMap::with_capacity(cap.min(1024)),
            order: VecDeque::with_capacity(cap.min(1024)),
            cap,
        }
    }

    fn get(&self, k: &str) -> Option<&V> {
        self.map.get(k)
    }

    fn contains_key(&self, k: &str) -> bool {
        self.map.contains_key(k)
    }

    fn insert(&mut self, k: String, v: V) {
        if !self.map.contains_key(&k) {
            self.order.push_back(k.clone());
        }
        self.map.insert(k, v);
        while self.map.len() > self.cap {
            if let Some(oldest) = self.order.pop_front() {
                self.map.remove(&oldest);
            }
        }
    }
}

pub struct YouTubeChatNormalizer {
    channel_id: String,
    seen: BoundedMap<String>,
    combos: BoundedMap<i32>,
}

impl YouTubeChatNormalizer {
    pub fn new(channel_id: String) -> Self {
        Self {
            channel_id,
            seen: BoundedMap::new(MAX_SEEN),
            combos: BoundedMap::new(MAX_SEEN),
        }
    }

    pub fn normalize(&mut self, response: &LiveChatMessageListResponse) -> YouTubeChatBatch {
        let mut batch = YouTubeChatBatch::default();
        if response
            .offline_at
            .as_deref()
            .is_some_and(|s| !s.is_empty())
        {
            batch.ended = true;
        }

        let all_items = response
            .items
            .iter()
            .chain(response.active_poll_item.iter());

        for item in all_items {
            let Some(snippet) = &item.snippet else {
                continue;
            };
            if item.id.is_empty() {
                continue;
            }
            let id = format!("youtube:{}", item.id);
            let fingerprint = serde_json::to_string(snippet).unwrap_or_default();
            if self.seen.get(&id).is_some_and(|prev| prev == &fingerprint) {
                continue;
            }
            if self.seen.contains_key(&id)
                && snippet.snippet_type != 21
                && snippet.snippet_type != 20
            {
                continue;
            }
            self.seen.insert(id.clone(), fingerprint);

            let details = item.author_details.as_ref();
            let user_id = details
                .map(|d| d.channel_id.as_str())
                .filter(|s| !s.is_empty())
                .or(snippet.author_channel_id.as_deref())
                .unwrap_or("")
                .to_string();
            let display_name = details.map(|d| d.display_name.clone()).unwrap_or_default();
            let avatar_url = details.and_then(|d| d.profile_image_url.clone());

            let timestamp_ms = snippet
                .published_at
                .as_deref()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|dt| dt.timestamp_millis())
                .unwrap_or_else(now_unix_ms);

            let mut badges = Vec::new();
            if let Some(d) = details {
                if d.is_chat_owner {
                    badges.push(ChatBadge {
                        id: "owner".to_string(),
                        badge_type: "broadcaster".to_string(),
                        text: "Owner".to_string(),
                        description: None,
                        image_url: None,
                    });
                }
                if d.is_chat_moderator {
                    badges.push(ChatBadge {
                        id: "mod".to_string(),
                        badge_type: "moderator".to_string(),
                        text: "Moderator".to_string(),
                        description: None,
                        image_url: None,
                    });
                }
                if d.is_chat_sponsor {
                    badges.push(ChatBadge {
                        id: "member".to_string(),
                        badge_type: "subscriber".to_string(),
                        text: "Member".to_string(),
                        description: None,
                        image_url: None,
                    });
                }
                if d.is_verified {
                    badges.push(ChatBadge {
                        id: "verified".to_string(),
                        badge_type: "staff".to_string(),
                        text: "Verified".to_string(),
                        description: None,
                        image_url: None,
                    });
                }
            }

            if snippet.snippet_type == 4 {
                batch.ended = true;
                continue;
            }

            let deleted_id = snippet
                .message_deleted_details
                .as_ref()
                .map(|d| d.deleted_message_id.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    snippet
                        .message_retracted_details
                        .as_ref()
                        .map(|d| d.retracted_message_id.as_str())
                        .filter(|s| !s.is_empty())
                });
            if let Some(del) = deleted_id {
                batch.moderation.push(ModerationOutcome {
                    platform: Platform::YouTube,
                    channel_id: self.channel_id.clone(),
                    action: ModerationAction::DeleteMessage,
                    message_id: Some(format!("youtube:{del}")),
                    target_user_id: None,
                    duration_seconds: None,
                });
                continue;
            }

            if let Some(ban) = &snippet.user_banned_details {
                batch.moderation.push(ModerationOutcome {
                    platform: Platform::YouTube,
                    channel_id: self.channel_id.clone(),
                    action: if ban.ban_type == 2 {
                        ModerationAction::Timeout
                    } else {
                        ModerationAction::Ban
                    },
                    message_id: None,
                    target_user_id: ban
                        .banned_user_details
                        .as_ref()
                        .map(|u| u.channel_id.clone())
                        .filter(|s| !s.is_empty()),
                    duration_seconds: ban.ban_duration_seconds,
                });
                continue;
            }

            let event_user = EventUser {
                id: user_id.clone(),
                display_name: display_name.clone(),
                avatar_url: avatar_url.clone(),
            };

            if let Some(sc) = &snippet.super_chat_details {
                let mut data = HashMap::new();
                data.insert("channelId".to_string(), serde_json::json!(&self.channel_id));
                data.insert(
                    "amount".to_string(),
                    serde_json::json!(sc.amount_micros as f64 / 1_000_000.0),
                );
                data.insert(
                    "amountDisplayString".to_string(),
                    serde_json::json!(&sc.amount_display_string),
                );
                data.insert("currency".to_string(), serde_json::json!(&sc.currency));
                data.insert("tier".to_string(), serde_json::json!(sc.tier));
                if let Some(comment) = &sc.user_comment {
                    data.insert("comment".to_string(), serde_json::json!(comment));
                }
                batch.events.push(NormalizedEvent {
                    id,
                    platform: Platform::YouTube,
                    kind: NormalizedEventKind::Superchat,
                    user: event_user,
                    data,
                    timestamp_ms,
                });
                continue;
            }

            if let Some(ss) = &snippet.super_sticker_details {
                let mut data = HashMap::new();
                data.insert("channelId".to_string(), serde_json::json!(&self.channel_id));
                data.insert(
                    "amount".to_string(),
                    serde_json::json!(ss.amount_micros as f64 / 1_000_000.0),
                );
                data.insert(
                    "amountDisplayString".to_string(),
                    serde_json::json!(&ss.amount_display_string),
                );
                data.insert("currency".to_string(), serde_json::json!(&ss.currency));
                data.insert("tier".to_string(), serde_json::json!(ss.tier));
                data.insert("sticker".to_string(), serde_json::json!(true));
                if let Some(meta) = &ss.super_sticker_metadata {
                    data.insert(
                        "stickerMetadata".to_string(),
                        serde_json::to_value(meta).unwrap_or(serde_json::Value::Null),
                    );
                }
                batch.events.push(NormalizedEvent {
                    id,
                    platform: Platform::YouTube,
                    kind: NormalizedEventKind::Superchat,
                    user: event_user,
                    data,
                    timestamp_ms,
                });
                continue;
            }

            if let Some(gift) = &snippet.gift_details {
                let total = gift.combo_count.unwrap_or(1).max(1);
                let prev = self.combos.get(&id).copied().unwrap_or(0);
                if total <= prev {
                    continue;
                }
                self.combos.insert(id.clone(), total);
                let mut data = HashMap::new();
                data.insert("channelId".to_string(), serde_json::json!(&self.channel_id));
                data.insert("gift".to_string(), serde_json::json!(true));
                data.insert("count".to_string(), serde_json::json!(total - prev));
                data.insert("comboCount".to_string(), serde_json::json!(total));
                if let Some(name) = &gift.gift_name {
                    data.insert("giftName".to_string(), serde_json::json!(name));
                }
                if let Some(url) = &gift.gift_url {
                    data.insert("giftUrl".to_string(), serde_json::json!(url));
                }
                if let Some(jewels) = gift.jewels_amount {
                    data.insert("jewels".to_string(), serde_json::json!(jewels));
                }
                batch.events.push(NormalizedEvent {
                    id: format!("{id}:combo:{total}"),
                    platform: Platform::YouTube,
                    kind: NormalizedEventKind::Superchat,
                    user: event_user,
                    data,
                    timestamp_ms,
                });
                continue;
            }

            if let Some(gifting) = &snippet.membership_gifting_details {
                let mut data = HashMap::new();
                data.insert("channelId".to_string(), serde_json::json!(&self.channel_id));
                data.insert(
                    "count".to_string(),
                    serde_json::json!(gifting.gift_memberships_count),
                );
                if let Some(level) = &gifting.gift_memberships_level_name {
                    data.insert("level".to_string(), serde_json::json!(level));
                }
                batch.events.push(NormalizedEvent {
                    id,
                    platform: Platform::YouTube,
                    kind: NormalizedEventKind::GiftSub,
                    user: event_user,
                    data,
                    timestamp_ms,
                });
                continue;
            }

            if snippet.new_sponsor_details.is_some()
                || snippet.member_milestone_chat_details.is_some()
                || snippet.gift_membership_received_details.is_some()
            {
                let mut data = HashMap::new();
                data.insert("channelId".to_string(), serde_json::json!(&self.channel_id));
                if let Some(ns) = &snippet.new_sponsor_details {
                    if let Some(level) = &ns.member_level_name {
                        data.insert("memberLevelName".to_string(), serde_json::json!(level));
                    }
                    data.insert("isUpgrade".to_string(), serde_json::json!(ns.is_upgrade));
                }
                if let Some(mm) = &snippet.member_milestone_chat_details {
                    if let Some(level) = &mm.member_level_name {
                        data.insert("memberLevelName".to_string(), serde_json::json!(level));
                    }
                    if let Some(months) = mm.member_month {
                        data.insert("memberMonth".to_string(), serde_json::json!(months));
                    }
                    if let Some(comment) = &mm.user_comment {
                        data.insert("userComment".to_string(), serde_json::json!(comment));
                    }
                }
                if let Some(gm) = &snippet.gift_membership_received_details {
                    data.insert("gifted".to_string(), serde_json::json!(true));
                    if let Some(gifter) = &gm.gifter_channel_id {
                        data.insert("gifterChannelId".to_string(), serde_json::json!(gifter));
                    }
                }
                batch.events.push(NormalizedEvent {
                    id,
                    platform: Platform::YouTube,
                    kind: NormalizedEventKind::Membership,
                    user: event_user,
                    data,
                    timestamp_ms,
                });
                continue;
            }

            if snippet.snippet_type == 2 {
                continue;
            }

            let text = snippet
                .text_message_details
                .as_ref()
                .map(|t| t.message_text.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| snippet.display_message.clone().filter(|s| !s.is_empty()))
                .or_else(|| {
                    snippet.poll_details.as_ref().and_then(|p| {
                        p.metadata.as_ref().map(|meta| {
                            let mut parts = vec![meta.question_text.clone()];
                            for opt in &meta.options {
                                parts.push(format!("{} ({})", opt.option_text, opt.tally));
                            }
                            parts.join(" · ")
                        })
                    })
                })
                .unwrap_or_default();

            if !text.is_empty() {
                batch.messages.push(NormalizedChatMessage {
                    id,
                    local_twitch_echo_id: None,
                    platform: Platform::YouTube,
                    channel_id: self.channel_id.clone(),
                    author: ChatAuthor {
                        id: user_id,
                        username: None,
                        display_name,
                        color: None,
                        avatar_url,
                        badges,
                    },
                    text,
                    emotes: Vec::new(),
                    timestamp_ms,
                    kind: if snippet.snippet_type == 1 {
                        MessageKind::Message
                    } else {
                        MessageKind::System
                    },
                    metadata: None,
                    reply: None,
                    delivery: None,
                });
            }
        }

        batch
    }
}
