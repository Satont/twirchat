use std::borrow::Cow;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::layout::{PanelContent, SplitDirection};
use super::message::{
    EmoteProvider, EmoteScaleUrls, EmoteSource, InlineEmoteScale, infer_emote_provider_opt,
    resolve_emote_hover_url, resolve_emote_inline_url,
};
use super::platform::Platform;

const fn default_true() -> bool {
    true
}

const fn default_false() -> bool {
    false
}

// ============================================================
// 1. Chat Tab Configuration (gpuix_ui_chat_tabs_v1)
// ============================================================

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTabMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default)]
    pub locked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosedTabEntry {
    pub id: String,
    pub index: usize,
    #[serde(default)]
    pub metadata: ChatTabMetadata,
    pub closed_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClosedSplitEntry {
    pub tab_id: String,
    pub panel_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_split_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<SplitDirection>,
    pub content: PanelContent,
    pub closed_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTabConfiguration {
    #[serde(default)]
    pub open_ids: Vec<String>,
    #[serde(default)]
    pub metadata: HashMap<String, ChatTabMetadata>,
    #[serde(default)]
    pub closed: Vec<ClosedTabEntry>,
    #[serde(default)]
    pub closed_splits: Vec<ClosedSplitEntry>,
}

// ============================================================
// 2. Chat Rules (gpuix_ui_chat_rules_v1)
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HighlightTarget {
    Message,
    User,
    Badge,
    Filter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightRule {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub pattern: String,
    pub enabled: bool,
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub target: HighlightTarget,
    pub color: String,
    pub mentions: bool,
    pub sound: bool,
    pub flash: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IgnoreTarget {
    Message,
    User,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IgnoreAction {
    Hide,
    Replace,
    SuppressHighlights,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoreRule {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub pattern: String,
    pub enabled: bool,
    pub regex: bool,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub target: IgnoreTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<Platform>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    pub placeholder: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<IgnoreAction>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedFilter {
    pub id: String,
    pub name: String,
    pub expression: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRules {
    #[serde(default)]
    pub highlights: Vec<HighlightRule>,
    #[serde(default)]
    pub ignores: Vec<IgnoreRule>,
    #[serde(default)]
    pub filters: Vec<SavedFilter>,
    #[serde(default)]
    pub pane_filters: HashMap<String, Vec<String>>,
    #[serde(default = "default_false")]
    pub highlight_own_messages: bool,
    #[serde(default = "default_true")]
    pub highlight_replies: bool,
    #[serde(default = "default_true")]
    pub provider_highlights: bool,
    #[serde(default = "default_true")]
    pub filter_own_messages: bool,
}

impl Default for ChatRules {
    fn default() -> Self {
        Self {
            highlights: Vec::new(),
            ignores: Vec::new(),
            filters: Vec::new(),
            pane_filters: HashMap::new(),
            highlight_own_messages: false,
            highlight_replies: true,
            provider_highlights: true,
            filter_own_messages: true,
        }
    }
}

// ============================================================
// 3. Emote Preferences & Catalog (gpuix_ui_emote_preferences_v1)
// ============================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityBadgePreferences {
    #[serde(default = "default_true")]
    pub ffzap: bool,
    #[serde(default = "default_true")]
    pub dankchat: bool,
    #[serde(default = "default_true")]
    pub chatsen: bool,
    #[serde(default = "default_true")]
    pub homies: bool,
    #[serde(default = "default_true")]
    pub twir: bool,
}

impl Default for CommunityBadgePreferences {
    fn default() -> Self {
        Self {
            ffzap: true,
            dankchat: true,
            chatsen: true,
            homies: true,
            twir: true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmoteOwnerInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_avatar_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmoteCatalogEntry {
    pub id: String,
    pub name: String,
    pub image_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_urls: Option<Box<EmoteScaleUrls>>,
    #[serde(default)]
    pub animated: bool,
    #[serde(default)]
    pub zero_width: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<EmoteProvider>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<EmoteSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_name: Option<String>,
    #[serde(default)]
    pub locked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tier: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub twitch_emote_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<Box<EmoteOwnerInfo>>,
}

impl EmoteCatalogEntry {
    pub fn effective_provider(&self) -> Option<EmoteProvider> {
        infer_emote_provider_opt(self.provider, self.source, &self.image_url)
    }

    pub fn inline_url(&self, scale: InlineEmoteScale) -> Cow<'_, str> {
        resolve_emote_inline_url(&self.image_url, self.scale_urls.as_deref(), scale)
    }

    pub fn hover_preview_url(&self) -> Cow<'_, str> {
        resolve_emote_hover_url(&self.image_url, self.scale_urls.as_deref())
    }

    /// Returns `true` when this Twitch emote was unlocked via Channel Points rewards.
    pub fn is_channel_points_emote(&self) -> bool {
        is_channel_points_emote_type(self.twitch_emote_type.as_deref())
    }

    pub fn owner_id(&self) -> Option<&str> {
        self.owner.as_deref().and_then(|o| o.owner_id.as_deref())
    }

    pub fn owner_name(&self) -> Option<&str> {
        self.owner.as_deref().and_then(|o| o.owner_name.as_deref())
    }

    pub fn owner_avatar_url(&self) -> Option<&str> {
        self.owner
            .as_deref()
            .and_then(|o| o.owner_avatar_url.as_deref())
    }

    pub fn owner_mut(&mut self) -> &mut EmoteOwnerInfo {
        self.owner
            .get_or_insert_with(|| Box::new(EmoteOwnerInfo::default()))
    }
}

/// Returns `true` when a Twitch `emote_type` string identifies a Channel Points unlock.
pub fn is_channel_points_emote_type(emote_type: Option<&str>) -> bool {
    matches!(
        emote_type.map(str::to_ascii_lowercase).as_deref(),
        Some("channelpoints" | "channel_points" | "rewards" | "unlocked")
    )
}

fn default_emote_enabled() -> HashMap<EmoteProvider, bool> {
    HashMap::from([
        (EmoteProvider::Twitch, true),
        (EmoteProvider::SevenTv, true),
        (EmoteProvider::Bttv, true),
        (EmoteProvider::Ffz, true),
    ])
}

fn default_emote_precedence() -> Vec<EmoteProvider> {
    vec![
        EmoteProvider::Twitch,
        EmoteProvider::SevenTv,
        EmoteProvider::Bttv,
        EmoteProvider::Ffz,
    ]
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmotePreferences {
    #[serde(default = "default_emote_enabled")]
    pub enabled: HashMap<EmoteProvider, bool>,
    #[serde(default = "default_emote_precedence")]
    pub precedence: Vec<EmoteProvider>,
    #[serde(default = "default_true")]
    pub zero_width: bool,
    #[serde(default = "default_true")]
    pub modifiers: bool,
    #[serde(default = "default_true")]
    pub personal: bool,
    #[serde(default = "default_true")]
    pub badges: bool,
    #[serde(default = "default_true")]
    pub paints: bool,
    #[serde(default)]
    pub community_badges: CommunityBadgePreferences,
    #[serde(default = "default_false")]
    pub send_presence: bool,
    #[serde(default = "default_true")]
    pub emoji_completion: bool,
    #[serde(default)]
    pub favorites: Vec<EmoteCatalogEntry>,
}

impl Default for EmotePreferences {
    fn default() -> Self {
        Self {
            enabled: default_emote_enabled(),
            precedence: default_emote_precedence(),
            zero_width: true,
            modifiers: true,
            personal: true,
            badges: true,
            paints: true,
            community_badges: CommunityBadgePreferences::default(),
            send_presence: false,
            emoji_completion: true,
            favorites: Vec::new(),
        }
    }
}

// ============================================================
// 4. Message Similarity (R9K) (gpuix_ui_message_similarity_v1)
// ============================================================

fn default_similarity_threshold() -> f64 {
    0.9
}
const fn default_similarity_max_messages() -> usize {
    3
}
const fn default_similarity_delay_seconds() -> u32 {
    5
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSimilaritySettings {
    #[serde(default = "default_false")]
    pub enabled: bool,
    #[serde(default = "default_false")]
    pub hide_similar: bool,
    #[serde(default = "default_similarity_threshold")]
    pub threshold: f64,
    #[serde(default = "default_similarity_max_messages")]
    pub max_messages: usize,
    #[serde(default = "default_similarity_delay_seconds")]
    pub delay_seconds: u32,
    #[serde(default = "default_true")]
    pub same_user_only: bool,
    #[serde(default = "default_true")]
    pub exclude_own: bool,
    #[serde(default = "default_true")]
    pub gray_similar: bool,
    #[serde(default = "default_false")]
    pub shown_similar_trigger_highlights: bool,
}

impl Default for MessageSimilaritySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            hide_similar: false,
            threshold: 0.9,
            max_messages: 3,
            delay_seconds: 5,
            same_user_only: true,
            exclude_own: true,
            gray_similar: true,
            shown_similar_trigger_highlights: false,
        }
    }
}

// ============================================================
// 5. Notification Preferences (gpuix_ui_notifications_v1)
// ============================================================

fn default_excluded_notification_users() -> Vec<String> {
    vec![
        "twirapp".to_string(),
        "nightbot".to_string(),
        "streamelements".to_string(),
        "streamlabs".to_string(),
        "moobot".to_string(),
    ]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationPreferences {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub mentions_enabled: bool,
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    #[serde(default = "default_true")]
    pub desktop_enabled: bool,
    #[serde(default = "default_true")]
    pub background_only: bool,
    #[serde(default = "default_true")]
    pub exclude_bot_badges: bool,
    #[serde(default = "default_excluded_notification_users")]
    pub excluded_users: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_path: Option<String>,
    #[serde(default)]
    pub muted_channels: Vec<String>,
}

impl Default for NotificationPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            mentions_enabled: true,
            sound_enabled: true,
            desktop_enabled: true,
            background_only: true,
            exclude_bot_badges: true,
            excluded_users: default_excluded_notification_users(),
            sound_path: None,
            muted_channels: Vec::new(),
        }
    }
}

// ============================================================
// 6. Streamer Mode (gpuix_ui_streamer_mode_v1)
// ============================================================

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StreamerMode {
    #[default]
    Auto,
    On,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamerModeSettings {
    #[serde(default)]
    pub mode: StreamerMode,
    #[serde(default = "default_false")]
    pub hide_usercard_avatars: bool,
    #[serde(default = "default_true")]
    pub hide_link_thumbnails: bool,
    #[serde(default = "default_false")]
    pub hide_mod_actions: bool,
    #[serde(default = "default_true")]
    pub hide_restricted_users: bool,
    #[serde(default = "default_true")]
    pub mute_mentions: bool,
    #[serde(default = "default_true")]
    pub suppress_inline_whispers: bool,
    #[serde(default = "default_true")]
    pub hide_blocked_term_text: bool,
    #[serde(default = "default_false")]
    pub hide_viewer_count_and_duration: bool,
    #[serde(default = "default_true")]
    pub suppress_live_notifications: bool,
}

impl Default for StreamerModeSettings {
    fn default() -> Self {
        Self {
            mode: StreamerMode::Auto,
            hide_usercard_avatars: false,
            hide_link_thumbnails: true,
            hide_mod_actions: false,
            hide_restricted_users: true,
            mute_mentions: true,
            suppress_inline_whispers: true,
            hide_blocked_term_text: true,
            hide_viewer_count_and_duration: false,
            suppress_live_notifications: true,
        }
    }
}

// ============================================================
// 7. Translation Settings (translation_settings_v1)
// ============================================================

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TranslationProvider {
    #[default]
    GoogleFree,
    MicrosoftFree,
    Deepl,
    Libretranslate,
    GoogleCloud,
    Azure,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutgoingTranslationMode {
    #[default]
    Off,
    Preview,
    Send,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelTranslationOverride {
    pub platform: Platform,
    pub channel_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incoming: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outgoing_mode: Option<OutgoingTranslationMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_language: Option<String>,
}

fn default_source_language() -> String {
    "auto".to_string()
}

fn default_target_language() -> String {
    "en".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationSettings {
    #[serde(default)]
    pub provider: TranslationProvider,
    #[serde(default = "default_source_language")]
    pub source_language: String,
    #[serde(default = "default_target_language")]
    pub target_language: String,
    #[serde(default = "default_false")]
    pub auto_incoming: bool,
    #[serde(default)]
    pub outgoing_mode: OutgoingTranslationMode,
    #[serde(default = "default_false")]
    pub decode_morse: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub libre_endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub azure_endpoint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub azure_region: Option<String>,
    #[serde(default)]
    pub channels: Vec<ChannelTranslationOverride>,
}

impl Default for TranslationSettings {
    fn default() -> Self {
        Self {
            provider: TranslationProvider::GoogleFree,
            source_language: "auto".to_string(),
            target_language: "en".to_string(),
            auto_incoming: false,
            outgoing_mode: OutgoingTranslationMode::Off,
            decode_morse: false,
            libre_endpoint: None,
            azure_endpoint: None,
            azure_region: None,
            channels: Vec::new(),
        }
    }
}

// ============================================================
// 8. Moderation Settings (gpuix_ui_moderation_settings_v1)
// ============================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeoutPreset {
    pub label: String,
    pub seconds: u32,
}

fn default_timeout_presets() -> Vec<TimeoutPreset> {
    vec![
        TimeoutPreset {
            label: "1m".to_string(),
            seconds: 60,
        },
        TimeoutPreset {
            label: "5m".to_string(),
            seconds: 300,
        },
        TimeoutPreset {
            label: "10m".to_string(),
            seconds: 600,
        },
        TimeoutPreset {
            label: "30m".to_string(),
            seconds: 1_800,
        },
        TimeoutPreset {
            label: "1h".to_string(),
            seconds: 3_600,
        },
        TimeoutPreset {
            label: "6h".to_string(),
            seconds: 21_600,
        },
        TimeoutPreset {
            label: "1d".to_string(),
            seconds: 86_400,
        },
        TimeoutPreset {
            label: "1w".to_string(),
            seconds: 604_800,
        },
    ]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModerationSettings {
    #[serde(default = "default_timeout_presets")]
    pub timeout_presets: Vec<TimeoutPreset>,
    #[serde(default)]
    pub reasons: Vec<String>,
    #[serde(default)]
    pub default_reason: String,
}

impl Default for ModerationSettings {
    fn default() -> Self {
        Self {
            timeout_presets: default_timeout_presets(),
            reasons: Vec::new(),
            default_reason: String::new(),
        }
    }
}

// ============================================================
// 9. Custom Commands (gpuix_ui_custom_commands_v1)
// ============================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomCommand {
    pub id: String,
    pub name: String,
    pub template: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<Platform>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[serde(default)]
    pub show_in_message_menu: bool,
}

// ============================================================
// 10. Action Bindings (4 categories, 73 actions) (gpuix_ui_action_bindings_v1)
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ActionCategory {
    Window,
    Split,
    SplitInput,
    PopupWindow,
}

impl ActionCategory {
    pub const ALL: [ActionCategory; 4] = [
        ActionCategory::Window,
        ActionCategory::Split,
        ActionCategory::SplitInput,
        ActionCategory::PopupWindow,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionKind {
    // window (18)
    #[serde(rename = "newSplit")]
    NewSplit,
    #[serde(rename = "newTab")]
    NewTab,
    #[serde(rename = "openSettings")]
    OpenSettings,
    #[serde(rename = "openAccountSelector")]
    OpenAccountSelector,
    #[serde(rename = "openQuickSwitcher")]
    OpenQuickSwitcher,
    #[serde(rename = "quit")]
    Quit,
    #[serde(rename = "removeTab")]
    RemoveTab,
    #[serde(rename = "reopenSplit")]
    ReopenSplit,
    #[serde(rename = "selectTabHistoryBack")]
    SelectTabHistoryBack,
    #[serde(rename = "selectTabHistoryForward")]
    SelectTabHistoryForward,
    #[serde(rename = "toggleLocalR9K")]
    ToggleLocalR9k,
    #[serde(rename = "openFollowedChannels")]
    OpenFollowedChannels,
    #[serde(rename = "moveTab")]
    MoveTab,
    #[serde(rename = "openTab")]
    OpenTab,
    #[serde(rename = "popup")]
    Popup,
    #[serde(rename = "setStreamerMode")]
    SetStreamerMode,
    #[serde(rename = "zoom")]
    Zoom,
    #[serde(rename = "setTabVisibility")]
    SetTabVisibility,

    // split (30)
    #[serde(rename = "changeChannel")]
    ChangeChannel,
    #[serde(rename = "clearMessages")]
    ClearMessages,
    #[serde(rename = "createClip")]
    CreateClip,
    #[serde(rename = "delete")]
    Delete,
    #[serde(rename = "openInBrowser")]
    OpenInBrowser,
    #[serde(rename = "openPlayerInBrowser")]
    OpenPlayerInBrowser,
    #[serde(rename = "openInCustomPlayer")]
    OpenInCustomPlayer,
    #[serde(rename = "openInStreamlink")]
    OpenInStreamlink,
    #[serde(rename = "openModView")]
    OpenModView,
    #[serde(rename = "openUnbanRequests")]
    OpenUnbanRequests,
    #[serde(rename = "openRewardQueue")]
    OpenRewardQueue,
    #[serde(rename = "openViewerList")]
    OpenViewerList,
    #[serde(rename = "pickFilters")]
    PickFilters,
    #[serde(rename = "reconnect")]
    Reconnect,
    #[serde(rename = "scrollToBottom")]
    ScrollToBottom,
    #[serde(rename = "scrollToTop")]
    ScrollToTop,
    #[serde(rename = "showSearch")]
    ShowSearch,
    #[serde(rename = "showGlobalSearch")]
    ShowGlobalSearch,
    #[serde(rename = "debug")]
    Debug,
    #[serde(rename = "popupOverlay")]
    PopupOverlay,
    #[serde(rename = "openSubscriptionPage")]
    OpenSubscriptionPage,
    #[serde(rename = "focus")]
    Focus,
    #[serde(rename = "reloadEmotes")]
    ReloadEmotes,
    #[serde(rename = "runCommand")]
    RunCommand,
    #[serde(rename = "scrollPage")]
    ScrollPage,
    #[serde(rename = "setChannelNotification")]
    SetChannelNotification,
    #[serde(rename = "setModerationMode")]
    SetModerationMode,
    #[serde(rename = "toggleOverlayInertia")]
    ToggleOverlayInertia,
    #[serde(rename = "setHighlightSounds")]
    SetHighlightSounds,
    #[serde(rename = "changeMultichannelContext")]
    ChangeMultichannelContext,

    // splitInput (16)
    #[serde(rename = "clear")]
    Clear,
    #[serde(rename = "nextMessage")]
    NextMessage,
    #[serde(rename = "openEmotesPopup")]
    OpenEmotesPopup,
    #[serde(rename = "paste")]
    Paste,
    #[serde(rename = "previousMessage")]
    PreviousMessage,
    #[serde(rename = "redo")]
    Redo,
    #[serde(rename = "selectAll")]
    SelectAll,
    #[serde(rename = "selectWord")]
    SelectWord,
    #[serde(rename = "toggleTranslateOnSend")]
    ToggleTranslateOnSend,
    #[serde(rename = "undo")]
    Undo,
    #[serde(rename = "cancelReply")]
    CancelReply,
    #[serde(rename = "copy")]
    Copy,
    #[serde(rename = "cursorToStart")]
    CursorToStart,
    #[serde(rename = "cursorToEnd")]
    CursorToEnd,
    #[serde(rename = "sendMessage")]
    SendMessage,
    #[serde(rename = "incremental-search-history")]
    IncrementalSearchHistory,

    // popupWindow (9 total — 3 are shared names: delete, openTab, scrollPage)
    #[serde(rename = "reject")]
    Reject,
    #[serde(rename = "accept")]
    Accept,
    #[serde(rename = "search")]
    Search,
    #[serde(rename = "openProfilePictureMenu")]
    OpenProfilePictureMenu,
    #[serde(rename = "pin")]
    Pin,
    #[serde(rename = "execModeratorAction")]
    ExecModeratorAction,
}

impl ActionKind {
    pub const WINDOW_ACTIONS: [ActionKind; 18] = [
        ActionKind::NewSplit,
        ActionKind::NewTab,
        ActionKind::OpenSettings,
        ActionKind::OpenAccountSelector,
        ActionKind::OpenQuickSwitcher,
        ActionKind::Quit,
        ActionKind::RemoveTab,
        ActionKind::ReopenSplit,
        ActionKind::SelectTabHistoryBack,
        ActionKind::SelectTabHistoryForward,
        ActionKind::ToggleLocalR9k,
        ActionKind::OpenFollowedChannels,
        ActionKind::MoveTab,
        ActionKind::OpenTab,
        ActionKind::Popup,
        ActionKind::SetStreamerMode,
        ActionKind::Zoom,
        ActionKind::SetTabVisibility,
    ];

    pub const SPLIT_ACTIONS: [ActionKind; 30] = [
        ActionKind::ChangeChannel,
        ActionKind::ClearMessages,
        ActionKind::CreateClip,
        ActionKind::Delete,
        ActionKind::OpenInBrowser,
        ActionKind::OpenPlayerInBrowser,
        ActionKind::OpenInCustomPlayer,
        ActionKind::OpenInStreamlink,
        ActionKind::OpenModView,
        ActionKind::OpenUnbanRequests,
        ActionKind::OpenRewardQueue,
        ActionKind::OpenViewerList,
        ActionKind::PickFilters,
        ActionKind::Reconnect,
        ActionKind::ScrollToBottom,
        ActionKind::ScrollToTop,
        ActionKind::ShowSearch,
        ActionKind::ShowGlobalSearch,
        ActionKind::Debug,
        ActionKind::PopupOverlay,
        ActionKind::OpenSubscriptionPage,
        ActionKind::Focus,
        ActionKind::ReloadEmotes,
        ActionKind::RunCommand,
        ActionKind::ScrollPage,
        ActionKind::SetChannelNotification,
        ActionKind::SetModerationMode,
        ActionKind::ToggleOverlayInertia,
        ActionKind::SetHighlightSounds,
        ActionKind::ChangeMultichannelContext,
    ];

    pub const SPLIT_INPUT_ACTIONS: [ActionKind; 16] = [
        ActionKind::Clear,
        ActionKind::NextMessage,
        ActionKind::OpenEmotesPopup,
        ActionKind::Paste,
        ActionKind::PreviousMessage,
        ActionKind::Redo,
        ActionKind::SelectAll,
        ActionKind::SelectWord,
        ActionKind::ToggleTranslateOnSend,
        ActionKind::Undo,
        ActionKind::CancelReply,
        ActionKind::Copy,
        ActionKind::CursorToStart,
        ActionKind::CursorToEnd,
        ActionKind::SendMessage,
        ActionKind::IncrementalSearchHistory,
    ];

    pub const POPUP_WINDOW_ACTIONS: [ActionKind; 9] = [
        ActionKind::Reject,
        ActionKind::Accept,
        ActionKind::Delete,
        ActionKind::Search,
        ActionKind::OpenProfilePictureMenu,
        ActionKind::Pin,
        ActionKind::OpenTab,
        ActionKind::ScrollPage,
        ActionKind::ExecModeratorAction,
    ];

    pub fn actions_for_category(category: ActionCategory) -> &'static [ActionKind] {
        match category {
            ActionCategory::Window => &Self::WINDOW_ACTIONS,
            ActionCategory::Split => &Self::SPLIT_ACTIONS,
            ActionCategory::SplitInput => &Self::SPLIT_INPUT_ACTIONS,
            ActionCategory::PopupWindow => &Self::POPUP_WINDOW_ACTIONS,
        }
    }

    pub fn is_valid_in(self, category: ActionCategory) -> bool {
        Self::actions_for_category(category).contains(&self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionBinding {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub category: ActionCategory,
    pub action: ActionKind,
    pub keys: Vec<String>,
    #[serde(default)]
    pub arguments: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionBindingsConfig {
    #[serde(default = "default_action_bindings")]
    pub bindings: Vec<ActionBinding>,
    #[serde(default = "default_true")]
    pub legacy_navigation: bool,
}

fn default_action_bindings() -> Vec<ActionBinding> {
    vec![ActionBinding {
        id: "default-cancel-reply".to_string(),
        name: "Cancel Reply".to_string(),
        enabled: true,
        category: ActionCategory::SplitInput,
        action: ActionKind::CancelReply,
        keys: vec!["escape".to_string()],
        arguments: Vec::new(),
    }]
}

impl Default for ActionBindingsConfig {
    fn default() -> Self {
        Self {
            bindings: default_action_bindings(),
            legacy_navigation: true,
        }
    }
}

// ============================================================
// 11. External Player Settings (gpuix_ui_player_settings_v1)
// ============================================================

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalPlayerConfig {
    pub executable: String,
    #[serde(default)]
    pub arguments: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSettings {
    #[serde(default)]
    pub custom: ExternalPlayerConfig,
    #[serde(default = "default_streamlink_config")]
    pub streamlink: ExternalPlayerConfig,
}

fn default_streamlink_config() -> ExternalPlayerConfig {
    ExternalPlayerConfig {
        executable: "streamlink".to_string(),
        arguments: vec!["best".to_string()],
    }
}

impl Default for PlayerSettings {
    fn default() -> Self {
        Self {
            custom: ExternalPlayerConfig::default(),
            streamlink: default_streamlink_config(),
        }
    }
}

// ============================================================
// 12. Chat Logging Settings (chat_logging_v1)
// ============================================================

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatLogRotation {
    #[default]
    Daily,
    Session,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatLogChannel {
    pub platform: Platform,
    pub channel_id: String,
}

const fn default_max_history_messages() -> usize {
    100_000
}

const fn default_max_file_bytes() -> u64 {
    32 * 1024 * 1024
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatLoggingSettings {
    #[serde(default = "default_true")]
    pub twitch_history_enabled: bool,
    #[serde(default = "default_max_history_messages")]
    pub max_messages: usize,
    #[serde(default)]
    pub max_age_days: u32,
    #[serde(default = "default_false")]
    pub enabled: bool,
    #[serde(default)]
    pub directory: String,
    #[serde(default = "default_true")]
    pub timestamps: bool,
    #[serde(default)]
    pub rotation: ChatLogRotation,
    #[serde(default = "default_max_file_bytes")]
    pub max_file_bytes: u64,
    #[serde(default)]
    pub channels: Vec<ChatLogChannel>,
}

impl Default for ChatLoggingSettings {
    fn default() -> Self {
        Self {
            twitch_history_enabled: true,
            max_messages: default_max_history_messages(),
            max_age_days: 0,
            enabled: false,
            directory: String::new(),
            timestamps: true,
            rotation: ChatLogRotation::Daily,
            max_file_bytes: default_max_file_bytes(),
            channels: Vec::new(),
        }
    }
}

// ============================================================
// 13. Chat Pause & Image Uploader Preferences
// ============================================================

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatPausePreferences {
    /// `0` = off, `-1` = while pointer inside chat, `> 0` = seconds on hover
    #[serde(default)]
    pub hover_seconds: i32,
    #[serde(default)]
    pub pause_on_ctrl: bool,
    #[serde(default)]
    pub pause_on_alt: bool,
    #[serde(default)]
    pub pause_on_shift: bool,
    #[serde(default)]
    pub pause_on_meta: bool,
    #[serde(default = "default_false")]
    pub double_click_links: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageUploaderProvider {
    #[default]
    Twir,
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageUploaderSettings {
    #[serde(default)]
    pub provider: ImageUploaderProvider,
    #[serde(default = "default_false")]
    pub enabled: bool,
    #[serde(default = "default_true")]
    pub confirm: bool,
    #[serde(default)]
    pub request_url: String,
    #[serde(default)]
    pub form_field: String,
    #[serde(default)]
    pub headers: String,
    #[serde(default)]
    pub image_link: String,
    #[serde(default)]
    pub deletion_link: String,
}

impl Default for ImageUploaderSettings {
    fn default() -> Self {
        Self {
            provider: ImageUploaderProvider::Twir,
            enabled: false,
            confirm: true,
            request_url: String::new(),
            form_field: "file".to_string(),
            headers: String::new(),
            image_link: String::new(),
            deletion_link: String::new(),
        }
    }
}
