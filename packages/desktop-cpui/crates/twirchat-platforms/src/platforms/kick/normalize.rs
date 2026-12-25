use std::collections::HashMap;
use std::sync::OnceLock;

use chrono::DateTime;
use regex::Regex;
use serde::Deserialize;

use super::channel::KickSubscriberBadge;
use crate::domain::sanitize_display_text;
use crate::model::{
    ChatAuthor, ChatBadge, EmoteOccurrence, EmoteSource, EmoteSpan, EventUser, MessageKind,
    NormalizedChatMessage, NormalizedEvent, NormalizedEventKind, Platform, ReplyParentAuthor,
    ReplyReference,
};
use crate::net::http::now_unix_ms;
use crate::platforms::events::PinnedChatMessage;

const MAX_KICK_BADGES: usize = 4;

#[derive(Debug, Clone, Deserialize)]
pub struct KickChatMessagePayload {
    pub id: String,
    pub chatroom_id: u64,
    pub content: String,
    #[serde(rename = "type")]
    pub msg_type: String,
    pub created_at: String,
    pub sender: KickSenderPayload,
    #[serde(default)]
    pub metadata: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KickSenderPayload {
    pub id: u64,
    pub username: String,
    #[serde(default)]
    pub slug: String,
    pub identity: KickIdentityPayload,
    #[serde(default)]
    pub profile_picture: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KickIdentityPayload {
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub badges: Vec<KickLegacyBadge>,
    #[serde(default)]
    pub badges_v2: Vec<KickBadgeV2>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KickLegacyBadge {
    #[serde(rename = "type")]
    pub badge_type: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub count: Option<u32>,
    #[serde(default)]
    pub active: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KickBadgeV2 {
    #[serde(rename = "type")]
    pub badge_type: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i32>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KickFollowPayload {
    pub channel_id: u64,
    pub user_id: u64,
    pub username: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    pub followed_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KickSubscriptionPayload {
    pub channel_id: u64,
    pub user_id: u64,
    pub username: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub gifted_by: Option<String>,
    #[serde(default)]
    pub duration: Option<u32>,
    pub created_at: String,
}

fn kick_emote_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[emote:(\d+):([^\]]+)\]").expect("kick emote regex compiles"))
}

pub fn kick_emote_cdn_url(emote_id: &str) -> String {
    format!("https://files.kick.com/emotes/{emote_id}/fullsize")
}

/// Parses `[emote:<id>:<name>]` markers into clean text + Unicode scalar (`char`) `EmoteOccurrence`s.
pub fn parse_kick_content_emotes(content: &str) -> (String, Vec<EmoteOccurrence>) {
    let mut clean = String::with_capacity(content.len());
    let mut emotes: Vec<EmoteOccurrence> = Vec::new();
    let mut last_byte = 0usize;
    let mut char_cursor = 0usize;

    for cap in kick_emote_regex().captures_iter(content) {
        let Some(full) = cap.get(0) else { continue };
        let Some(id_m) = cap.get(1) else { continue };
        let Some(name_m) = cap.get(2) else { continue };

        let prefix = &content[last_byte..full.start()];
        clean.push_str(prefix);
        char_cursor += prefix.chars().count();

        let emote_id = id_m.as_str();
        let emote_name = name_m.as_str();
        let name_chars = emote_name.chars().count();
        if name_chars > 0 {
            let start = char_cursor;
            let end = char_cursor + name_chars - 1;
            clean.push_str(emote_name);
            char_cursor += name_chars;

            emotes.push(EmoteOccurrence {
                id: emote_id.to_string(),
                name: emote_name.to_string(),
                image_url: kick_emote_cdn_url(emote_id),
                scale_urls: None,
                positions: vec![EmoteSpan { start, end }],
                aspect_ratio: None,
                source: Some(EmoteSource::Channel),
                provider: None,
                animated: None,
                zero_width: None,
                modifier: None,
            });
        }
        last_byte = full.end();
    }

    if last_byte < content.len() {
        clean.push_str(&content[last_byte..]);
    }
    (clean, emotes)
}

/// Normalizes Kick `badges_v2` or legacy `badges` (with channel `subscriber_badges` lookup and
/// embedded role SVG key tags), capped at 4.
pub fn normalize_kick_badges(
    identity: &KickIdentityPayload,
    subscriber_badges: &[KickSubscriberBadge],
) -> Vec<ChatBadge> {
    if !identity.badges_v2.is_empty() {
        let mut sorted: Vec<&KickBadgeV2> = identity.badges_v2.iter().collect();
        sorted.sort_by_key(|b| b.sort_order.unwrap_or(i32::MAX));
        return sorted
            .into_iter()
            .take(MAX_KICK_BADGES)
            .map(|b| ChatBadge {
                id: format!("kick:{}", b.badge_type),
                badge_type: b.badge_type.clone(),
                text: if b.text.is_empty() {
                    b.badge_type.clone()
                } else {
                    b.text.clone()
                },
                description: None,
                image_url: b.image_url.clone().filter(|u| !u.is_empty()),
            })
            .collect();
    }

    let mut out = Vec::new();
    for b in &identity.badges {
        if b.active == Some(false) {
            continue;
        }
        let image_url = if b.badge_type == "subscriber" {
            let months = b.count.unwrap_or(0);
            subscriber_badges
                .iter()
                .filter(|sb| sb.months <= months)
                .max_by_key(|sb| sb.months)
                .map(|sb| sb.image_url.clone())
        } else {
            embedded_kick_role_badge_uri(&b.badge_type).map(str::to_string)
        };

        out.push(ChatBadge {
            id: match b.count {
                Some(c) => format!("kick:{}/{c}", b.badge_type),
                None => format!("kick:{}", b.badge_type),
            },
            badge_type: b.badge_type.clone(),
            text: if b.text.is_empty() {
                b.badge_type.clone()
            } else {
                b.text.clone()
            },
            description: None,
            image_url,
        });
        if out.len() >= MAX_KICK_BADGES {
            break;
        }
    }
    out
}

/// Maps standard Kick role badge types to embedded `kick-badge://` asset keys.
fn embedded_kick_role_badge_uri(badge_type: &str) -> Option<&'static str> {
    match badge_type {
        "broadcaster" => Some("kick-badge://broadcaster"),
        "moderator" => Some("kick-badge://moderator"),
        "vip" => Some("kick-badge://vip"),
        "og" => Some("kick-badge://og"),
        "founder" => Some("kick-badge://founder"),
        "verified" => Some("kick-badge://verified"),
        "staff" => Some("kick-badge://staff"),
        "sub_gifter" => Some("kick-badge://sub_gifter"),
        "sidekick" => Some("kick-badge://sidekick"),
        _ => None,
    }
}

pub fn normalize_kick_chat_message(
    msg: &KickChatMessagePayload,
    channel_slug: Option<&str>,
    broadcaster_user_id: Option<u64>,
    subscriber_badges: &[KickSubscriberBadge],
) -> NormalizedChatMessage {
    let (clean_text, emotes) = parse_kick_content_emotes(&msg.content);
    let badges = normalize_kick_badges(&msg.sender.identity, subscriber_badges);
    let timestamp_ms = DateTime::parse_from_rfc3339(&msg.created_at)
        .map(|dt| dt.timestamp_millis())
        .unwrap_or_else(|_| now_unix_ms());

    let reply = if msg.msg_type == "reply" {
        parse_kick_reply_metadata(msg.metadata.as_ref())
    } else {
        None
    };

    let channel_id = channel_slug
        .map(|slug| Platform::Kick.normalize_channel_id(slug))
        .filter(|slug| !slug.is_empty())
        .unwrap_or_else(|| broadcaster_user_id.unwrap_or(msg.chatroom_id).to_string());

    NormalizedChatMessage {
        id: msg.id.clone(),
        local_twitch_echo_id: None,
        platform: Platform::Kick,
        channel_id,
        author: ChatAuthor {
            id: msg.sender.id.to_string(),
            username: Some(msg.sender.username.clone()),
            display_name: msg.sender.username.clone(),
            color: (!msg.sender.identity.color.is_empty())
                .then(|| msg.sender.identity.color.clone()),
            avatar_url: msg.sender.profile_picture.clone().filter(|s| !s.is_empty()),
            badges,
        },
        text: clean_text,
        emotes,
        timestamp_ms,
        kind: MessageKind::Message,
        metadata: None,
        reply,
        delivery: None,
    }
}

fn parse_kick_reply_metadata(raw: Option<&serde_json::Value>) -> Option<ReplyReference> {
    let val = match raw? {
        serde_json::Value::String(s) => serde_json::from_str::<serde_json::Value>(s).ok()?,
        other => other.clone(),
    };
    let sender = val.get("original_sender")?;
    let orig_msg = val.get("original_message")?;

    let parent_id = orig_msg.get("id")?.as_str()?.to_string();
    let parent_text = orig_msg
        .get("content")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let sender_id = sender
        .get("id")
        .and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.as_u64().map(|n| n.to_string()))
        })
        .unwrap_or_default();
    let sender_name = sender
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    Some(ReplyReference {
        parent_message_id: parent_id,
        parent_message_text: parent_text,
        thread_root_message_id: None,
        parent_author: ReplyParentAuthor {
            id: sender_id,
            username: sender_name.clone(),
            display_name: sender_name,
        },
    })
}

pub fn normalize_kick_follow(
    payload: &KickFollowPayload,
    channel_slug: Option<&str>,
) -> NormalizedEvent {
    let timestamp_ms = DateTime::parse_from_rfc3339(&payload.followed_at)
        .map(|dt| dt.timestamp_millis())
        .unwrap_or_else(|_| now_unix_ms());
    let mut data = HashMap::new();
    data.insert(
        "channelId".to_string(),
        serde_json::json!(payload.channel_id),
    );
    if let Some(norm_slug) = channel_slug
        .map(|slug| Platform::Kick.normalize_channel_id(slug))
        .filter(|slug| !slug.is_empty())
    {
        data.insert("channelSlug".to_string(), serde_json::json!(norm_slug));
    }
    NormalizedEvent {
        id: format!("kick:follow:{}:{}", payload.user_id, payload.followed_at),
        platform: Platform::Kick,
        kind: NormalizedEventKind::Follow,
        user: EventUser {
            id: payload.user_id.to_string(),
            display_name: if payload.display_name.is_empty() {
                payload.username.clone()
            } else {
                payload.display_name.clone()
            },
            avatar_url: payload.avatar_url.clone(),
        },
        data,
        timestamp_ms,
    }
}

pub fn normalize_kick_subscription(
    payload: &KickSubscriptionPayload,
    channel_slug: Option<&str>,
) -> NormalizedEvent {
    let timestamp_ms = DateTime::parse_from_rfc3339(&payload.created_at)
        .map(|dt| dt.timestamp_millis())
        .unwrap_or_else(|_| now_unix_ms());
    let is_gift = payload.gifted_by.as_deref().is_some_and(|g| !g.is_empty());
    let mut data = HashMap::new();
    data.insert(
        "channelId".to_string(),
        serde_json::json!(payload.channel_id),
    );
    if let Some(norm_slug) = channel_slug
        .map(|slug| Platform::Kick.normalize_channel_id(slug))
        .filter(|slug| !slug.is_empty())
    {
        data.insert("channelSlug".to_string(), serde_json::json!(norm_slug));
    }
    if let Some(d) = payload.duration {
        data.insert("duration".to_string(), serde_json::json!(d));
    }
    if let Some(gifter) = &payload.gifted_by {
        data.insert("giftedBy".to_string(), serde_json::json!(gifter));
    }
    NormalizedEvent {
        id: format!("kick:sub:{}:{}", payload.user_id, payload.created_at),
        platform: Platform::Kick,
        kind: if is_gift {
            NormalizedEventKind::GiftSub
        } else {
            NormalizedEventKind::Sub
        },
        user: EventUser {
            id: payload.user_id.to_string(),
            display_name: if payload.display_name.is_empty() {
                payload.username.clone()
            } else {
                payload.display_name.clone()
            },
            avatar_url: payload.avatar_url.clone(),
        },
        data,
        timestamp_ms,
    }
}

/// Parses a Kick Centrifugo `App\Events\PinnedMessageCreatedEvent` payload into a
/// `PinnedChatMessage`.
pub fn parse_kick_pinned_message_event(data: &serde_json::Value) -> Option<PinnedChatMessage> {
    let msg = data.get("message")?;
    let raw_content = msg.get("content").and_then(|v| v.as_str()).unwrap_or("");
    let (clean_content, _) = parse_kick_content_emotes(raw_content);
    let text = sanitize_display_text(&clean_content).trim().to_string();
    if text.is_empty() {
        return None;
    }
    let msg_id = msg
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let raw_author = msg
        .pointer("/sender/username")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let author_name = sanitize_display_text(raw_author).trim().to_string();
    let pinned_at = data
        .get("pinned_at")
        .or_else(|| msg.get("created_at"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let expires_at = data
        .get("finish_at")
        .or_else(|| data.get("ends_at"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            let dur_mins = data.get("duration").and_then(|v| v.as_i64())?;
            if dur_mins <= 0 {
                return None;
            }
            let base = pinned_at
                .as_deref()
                .and_then(|ts| DateTime::parse_from_rfc3339(ts).ok())
                .map(|dt| dt.to_utc())
                .unwrap_or_else(chrono::Utc::now);
            Some((base + chrono::Duration::minutes(dur_mins)).to_rfc3339())
        });
    Some(PinnedChatMessage {
        id: if msg_id.is_empty() {
            text.clone()
        } else {
            msg_id.clone()
        },
        message_id: msg_id,
        author_name,
        text,
        pinned_at,
        expires_at,
    })
}
