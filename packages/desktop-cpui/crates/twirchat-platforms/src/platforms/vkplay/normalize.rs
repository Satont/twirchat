use serde::Deserialize;

use crate::model::{
    ChatAuthor, ChatBadge, EmoteOccurrence, EmoteSource, EmoteSpan, MessageKind,
    NormalizedChatMessage, Platform,
};

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum VkPlayBadge {
    Text(String),
    Object(VkPlayBadgeObject),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VkPlayBadgeObject {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub small_url: Option<String>,
    #[serde(default)]
    pub medium_url: Option<String>,
    #[serde(default)]
    pub large_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VkPlayUser {
    pub id: i64,
    pub nick: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub badges: Vec<VkPlayBadge>,
    #[serde(default)]
    pub roles: Vec<VkPlayBadge>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VkPlayTextContent {
    #[serde(default)]
    pub content: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VkPlayLinkContent {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VkPlaySmileContent {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub animated: Option<bool>,
    #[serde(default)]
    pub small_url: Option<String>,
    #[serde(default)]
    pub medium_url: Option<String>,
    #[serde(default)]
    pub large_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum VkPlayPart {
    Text { text: VkPlayTextContent },
    Link { link: VkPlayLinkContent },
    Mention { mention: VkPlayTextContent },
    Smile { smile: VkPlaySmileContent },
}

#[derive(Debug, Clone, Deserialize)]
pub struct VkPlayMessage {
    pub id: i64,
    pub created_at: i64,
    pub author: VkPlayUser,
    #[serde(default)]
    pub parts: Vec<VkPlayPart>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VkPlayPublication {
    #[serde(rename = "type")]
    pub pub_type: String,
    pub data: VkPlayPublicationData,
}

#[derive(Debug, Clone, Deserialize)]
pub struct VkPlayPublicationData {
    pub chat_message: VkPlayMessage,
}

pub fn vkplay_timestamp_ms(raw: i64) -> i64 {
    if raw < 1_000_000_000_000 {
        raw.saturating_mul(1000)
    } else {
        raw
    }
}

fn convert_badges(list: &[VkPlayBadge], badge_type: &str) -> Vec<ChatBadge> {
    let mut out = Vec::new();
    for item in list {
        match item {
            VkPlayBadge::Text(s) if !s.is_empty() => {
                out.push(ChatBadge {
                    id: s.clone(),
                    badge_type: badge_type.to_string(),
                    text: s.clone(),
                    description: None,
                    image_url: None,
                });
            }
            VkPlayBadge::Object(obj) => {
                let text = obj
                    .name
                    .as_deref()
                    .or(obj.id.as_deref())
                    .unwrap_or("")
                    .to_string();
                if text.is_empty() {
                    continue;
                }
                let image_url = obj
                    .small_url
                    .clone()
                    .or_else(|| obj.medium_url.clone())
                    .or_else(|| obj.large_url.clone());
                out.push(ChatBadge {
                    id: obj.id.clone().unwrap_or_else(|| text.clone()),
                    badge_type: badge_type.to_string(),
                    text,
                    description: None,
                    image_url,
                });
            }
            _ => {}
        }
    }
    out
}

pub fn normalize_vkplay_message(msg: &VkPlayMessage, channel_slug: &str) -> NormalizedChatMessage {
    let mut text = String::new();
    let mut char_cursor = 0usize;
    let mut emotes = Vec::new();

    for part in &msg.parts {
        match part {
            VkPlayPart::Text { text: t } => {
                if let Some(c) = &t.content {
                    text.push_str(c);
                    char_cursor += c.chars().count();
                }
            }
            VkPlayPart::Link { link: l } => {
                let piece = l
                    .content
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .or(l.url.as_deref())
                    .unwrap_or("");
                text.push_str(piece);
                char_cursor += piece.chars().count();
            }
            VkPlayPart::Mention { mention: m } => {
                if let Some(c) = &m.content {
                    text.push_str(c);
                    char_cursor += c.chars().count();
                }
            }
            VkPlayPart::Smile { smile } => {
                let name = smile
                    .content
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .or(smile.name.as_deref())
                    .unwrap_or("");
                let name_chars = name.chars().count();
                if name_chars == 0 {
                    continue;
                }
                let start = char_cursor;
                text.push_str(name);
                char_cursor += name_chars;
                if let Some(id) = smile.id.as_deref().filter(|s| !s.is_empty()) {
                    let image_url = smile
                        .medium_url
                        .clone()
                        .or_else(|| smile.large_url.clone())
                        .or_else(|| smile.small_url.clone())
                        .unwrap_or_default();
                    emotes.push(EmoteOccurrence {
                        id: id.to_string(),
                        name: name.to_string(),
                        image_url,
                        scale_urls: None,
                        positions: vec![EmoteSpan {
                            start,
                            end: char_cursor - 1,
                        }],
                        aspect_ratio: None,
                        source: Some(EmoteSource::Channel),
                        provider: None,
                        animated: smile.animated,
                        zero_width: None,
                        modifier: None,
                    });
                }
            }
        }
    }

    let mut badges = convert_badges(&msg.author.badges, "vkplay");
    badges.extend(convert_badges(&msg.author.roles, "vkplay-role"));

    NormalizedChatMessage {
        id: msg.id.to_string(),
        local_twitch_echo_id: None,
        platform: Platform::VkPlay,
        channel_id: Platform::VkPlay.normalize_channel_id(channel_slug),
        author: ChatAuthor {
            id: msg.author.id.to_string(),
            username: Some(msg.author.nick.clone()),
            display_name: msg.author.nick.clone(),
            color: None,
            avatar_url: msg.author.avatar_url.clone().filter(|s| !s.is_empty()),
            badges,
        },
        text,
        emotes,
        timestamp_ms: vkplay_timestamp_ms(msg.created_at),
        kind: MessageKind::Message,
        metadata: None,
        reply: None,
        delivery: None,
    }
}
