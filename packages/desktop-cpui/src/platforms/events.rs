use chrono::DateTime;
use serde::{Deserialize, Serialize};

use crate::domain::sanitize_display_text;
use crate::model::{
    ModerationOutcome, NormalizedChatMessage, NormalizedEvent, Platform, PlatformConnectionState,
    RoomState, StreamStatus,
};
use crate::net::auth::DeviceCodePrompt;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinnedChatMessage {
    pub id: String,
    pub message_id: String,
    pub author_name: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

impl PinnedChatMessage {
    /// Returns the GPUIX-matching display string (`"{author}: {text}"` or `"{text}"`).
    pub fn display_text(&self) -> String {
        let author = sanitize_display_text(&self.author_name);
        let author = author.trim();
        let body = sanitize_display_text(&self.text);
        let body = body.trim();
        if author.is_empty() {
            body.to_string()
        } else {
            format!("{author}: {body}")
        }
    }

    /// Stable key used to track per-pane dismissal so a newly pinned message reappears.
    pub fn dismiss_key(&self) -> String {
        if !self.id.is_empty() {
            format!("{}:{}", self.id, self.text)
        } else if !self.message_id.is_empty() {
            format!("{}:{}", self.message_id, self.text)
        } else {
            self.display_text()
        }
    }

    /// Returns `true` if `expires_at` is an RFC3339 timestamp earlier than `now_ms`.
    pub fn is_expired(&self, now_ms: i64) -> bool {
        self.expires_at
            .as_deref()
            .and_then(|ts| DateTime::parse_from_rfc3339(ts).ok())
            .is_some_and(|dt| dt.timestamp_millis() <= now_ms)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoModHeldEvent {
    pub channel_slug: String,
    pub channel_id: String,
    pub message_id: String,
    pub user_id: String,
    pub user_login: String,
    pub user_display_name: String,
    pub text: String,
    pub category: String,
    pub level: u32,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwitchWhisperEvent {
    pub whisper_id: String,
    pub from_user_id: String,
    pub from_user_login: String,
    pub from_user_name: String,
    pub to_user_id: String,
    pub to_user_login: String,
    pub to_user_name: String,
    pub text: String,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlatformRuntimeEvent {
    ChatMessage(Box<NormalizedChatMessage>),
    ChatBatch(Vec<NormalizedChatMessage>),
    ChatEvent(Box<NormalizedEvent>),
    RoomState {
        platform: Platform,
        channel_id: String,
        state: RoomState,
    },
    Moderation(ModerationOutcome),
    ConnectionState {
        owner_id: String,
        platform: Platform,
        channel_slug: String,
        state: PlatformConnectionState,
    },
    StreamStatuses(Vec<StreamStatus>),
    DeviceCode(DeviceCodePrompt),
    AutoModHeld(Box<AutoModHeldEvent>),
    Whisper(Box<TwitchWhisperEvent>),
    PinnedMessage {
        platform: Platform,
        channel_id: String,
        pinned: Option<PinnedChatMessage>,
    },
    Notice(Box<NormalizedChatMessage>),
}
