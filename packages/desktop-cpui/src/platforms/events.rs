use serde::{Deserialize, Serialize};

use crate::model::{
    ModerationOutcome, NormalizedChatMessage, NormalizedEvent, Platform, PlatformConnectionState,
    RoomState, StreamStatus,
};
use crate::net::auth::DeviceCodePrompt;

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
    Notice(Box<NormalizedChatMessage>),
}
