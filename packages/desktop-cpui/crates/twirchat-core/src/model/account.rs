use serde::{Deserialize, Serialize};

use super::platform::Platform;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub platform: Platform,
    pub platform_user_id: String,
    pub username: String,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub scopes: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountUpsert {
    pub id: String,
    pub platform: Platform,
    pub platform_user_id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<i64>,
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlatformStatus {
    Connected,
    Disconnected,
    Connecting,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionMode {
    Anonymous,
    Authenticated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlatformConnectionState {
    pub platform: Platform,
    pub status: PlatformStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub mode: ConnectionMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_login: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchedChannel {
    pub id: String,
    pub platform: Platform,
    pub channel_slug: String,
    pub display_name: String,
    pub created_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport_name: Option<String>,
}

impl WatchedChannel {
    /// Returns the channel identifier used to key `channel_messages` buffers and
    /// `NormalizedChatMessage.channel_id`. Built-in platforms use `channel_slug` directly;
    /// plugin transports namespace by `plugin:<plugin_id>:<transport_id>/<channel_slug>`.
    pub fn buffer_channel_id(&self) -> std::borrow::Cow<'_, str> {
        if let Some(ref pp) = self.plugin_platform {
            std::borrow::Cow::Owned(format!("{pp}/{}", self.channel_slug))
        } else {
            std::borrow::Cow::Borrowed(&self.channel_slug)
        }
    }

    pub fn is_plugin_transport(&self) -> bool {
        self.platform == Platform::Plugin && self.plugin_platform.is_some()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserAlias {
    pub platform: Platform,
    pub platform_user_id: String,
    pub alias: String,
    pub created_at: i64,
    pub updated_at: i64,
}
