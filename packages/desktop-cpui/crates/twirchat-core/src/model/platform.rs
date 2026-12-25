use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Twitch,
    Kick,
    YouTube,
    VkPlay,
    Plugin,
}

impl Platform {
    pub const ALL: [Platform; 4] = [
        Platform::Twitch,
        Platform::YouTube,
        Platform::VkPlay,
        Platform::Kick,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Platform::Twitch => "twitch",
            Platform::Kick => "kick",
            Platform::YouTube => "youtube",
            Platform::VkPlay => "vkplay",
            Platform::Plugin => "plugin",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Platform::Twitch => "Twitch",
            Platform::Kick => "Kick",
            Platform::YouTube => "YouTube",
            Platform::VkPlay => "VK Play Live",
            Platform::Plugin => "Plugin",
        }
    }

    /// Normalizes a channel identifier according to platform rules.
    /// YouTube `UC...` channel IDs and plugin transport identifiers are case-sensitive.
    pub fn normalize_channel_id(self, raw: &str) -> String {
        if matches!(self, Platform::YouTube | Platform::Plugin) {
            return raw.to_string();
        }
        let trimmed = raw.trim();
        let stripped = trimmed
            .strip_prefix('#')
            .or_else(|| trimmed.strip_prefix('@'))
            .unwrap_or(trimmed);
        stripped.to_lowercase()
    }

    /// Normalizes a watched channel slug stored in SQLite.
    /// YouTube and plugin transport channel IDs are trimmed without lowercasing.
    pub fn normalize_channel_slug(self, raw: &str) -> String {
        if matches!(self, Platform::YouTube | Platform::Plugin) {
            raw.trim().to_string()
        } else {
            self.normalize_channel_id(raw)
        }
    }
}

impl fmt::Display for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown platform: {0}")]
pub struct ParsePlatformError(pub String);

impl FromStr for Platform {
    type Err = ParsePlatformError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "twitch" => Ok(Platform::Twitch),
            "kick" => Ok(Platform::Kick),
            "youtube" => Ok(Platform::YouTube),
            "vkplay" => Ok(Platform::VkPlay),
            "plugin" => Ok(Platform::Plugin),
            other if other.starts_with("plugin:") => Ok(Platform::Plugin),
            other => Err(ParsePlatformError(other.to_string())),
        }
    }
}
