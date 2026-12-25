pub mod kick;
pub mod twitch;
pub mod vkplay;
pub mod youtube;

use serde::{Deserialize, Serialize};

use crate::model::Platform;

pub use kick::*;
pub use twitch::*;
pub use vkplay::*;
pub use youtube::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceCodePurpose {
    TwitchMain,
    TwitchPoints,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCodePrompt {
    pub url: String,
    pub user_code: String,
    pub purpose: DeviceCodePurpose,
    pub expires_in: u64,
    pub interval_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthSignInEvent {
    pub platform: Platform,
    pub account_id: String,
    pub channel_slug: String,
    pub username: String,
    pub display_name: String,
}
