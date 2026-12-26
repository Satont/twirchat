use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::message::{EmoteProvider, InlineEmoteScale};
use super::platform::Platform;
use crate::config::DEFAULT_OVERLAY_SERVER_PORT;

pub const CHAT_FONT_INHERIT: &str = "inherit";
pub const APP_FONT_SIZE_DEFAULT: u16 = 14;
pub const APP_FONT_SIZE_MIN: u16 = 11;
pub const APP_FONT_SIZE_MAX: u16 = 20;
pub const MAX_MODERATION_BUTTONS: usize = 16;
pub const DEFAULT_WARN_REASON: &str = "Please follow channel rules";
pub const DEFAULT_SELF_PING_COLOR: &str = "rgba(167, 139, 250, 0.15)";
pub const AUTO_EMOTE_1X_MAX_PHYSICAL_HEIGHT: f32 = 32.0;

/// User preference for inline chat emote asset resolution per provider.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmoteScalePreference {
    /// Automatically uses `1x` on 1x displays at normal chat sizes (`<= 32px` physical height)
    /// and upgrades to `2x` on HiDPI displays (`dpi_scale > 1.0`) or scaled-up emote heights.
    #[default]
    Auto,
    #[serde(rename = "1x")]
    Scale1x,
    #[serde(rename = "2x")]
    Scale2x,
}

/// Independent per-provider inline emote scale preferences persisted in `AppSettings`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmoteScaleSettings {
    #[serde(default)]
    pub twitch: EmoteScalePreference,
    #[serde(default)]
    pub seventv: EmoteScalePreference,
    #[serde(default)]
    pub bttv: EmoteScalePreference,
    #[serde(default)]
    pub ffz: EmoteScalePreference,
}

impl EmoteScaleSettings {
    pub const fn for_provider(&self, provider: EmoteProvider) -> EmoteScalePreference {
        match provider {
            EmoteProvider::Twitch => self.twitch,
            EmoteProvider::SevenTv => self.seventv,
            EmoteProvider::Bttv => self.bttv,
            EmoteProvider::Ffz => self.ffz,
        }
    }

    pub fn for_provider_mut(&mut self, provider: EmoteProvider) -> &mut EmoteScalePreference {
        match provider {
            EmoteProvider::Twitch => &mut self.twitch,
            EmoteProvider::SevenTv => &mut self.seventv,
            EmoteProvider::Bttv => &mut self.bttv,
            EmoteProvider::Ffz => &mut self.ffz,
        }
    }

    pub fn resolve_inline_scale(
        &self,
        provider: EmoteProvider,
        dpi_scale: f32,
        emote_height_logical: f32,
    ) -> InlineEmoteScale {
        resolve_emote_scale_preference(self.for_provider(provider), dpi_scale, emote_height_logical)
    }
}

/// Resolves a single `EmoteScalePreference` into a concrete `InlineEmoteScale`.
pub fn resolve_emote_scale_preference(
    pref: EmoteScalePreference,
    dpi_scale: f32,
    emote_height_logical: f32,
) -> InlineEmoteScale {
    match pref {
        EmoteScalePreference::Scale1x => InlineEmoteScale::Scale1x,
        EmoteScalePreference::Scale2x => InlineEmoteScale::Scale2x,
        EmoteScalePreference::Auto => {
            let effective_dpi = if dpi_scale.is_finite() && dpi_scale > 0.0 {
                dpi_scale
            } else {
                1.0
            };
            let logical_h = if emote_height_logical.is_finite() && emote_height_logical > 0.0 {
                emote_height_logical
            } else {
                28.0
            };
            let physical_h = logical_h * effective_dpi;
            if effective_dpi > 1.0 || physical_h > AUTO_EMOTE_1X_MAX_PHYSICAL_HEIGHT {
                InlineEmoteScale::Scale2x
            } else {
                InlineEmoteScale::Scale1x
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemePreset {
    Dark,
    Light,
    Midnight,
    Ocean,
    Forest,
    Ember,
    Rose,
    Paper,
    NewYear,
    Aura,
    Ayu,
    Carbonfox,
    Cobalt2,
    Cursor,
    Dracula,
    Everforest,
    Flexoki,
    Catppuccin,
    CatppuccinFrappe,
    CatppuccinMacchiato,
    Github,
    Gruvbox,
    Kanagawa,
    Material,
    Matrix,
    Mercury,
    Monokai,
    Nightowl,
    Nord,
    OneDark,
    Opencode,
    Orng,
    LucentOrng,
    OsakaJade,
    Palenight,
    Rosepine,
    Solarized,
    Synthwave84,
    Tokyonight,
    Vercel,
    Vesper,
    Zenburn,
}

impl ThemePreset {
    pub const ALL: [ThemePreset; 42] = [
        ThemePreset::Dark,
        ThemePreset::Light,
        ThemePreset::Midnight,
        ThemePreset::Ocean,
        ThemePreset::Forest,
        ThemePreset::Ember,
        ThemePreset::Rose,
        ThemePreset::Paper,
        ThemePreset::NewYear,
        ThemePreset::Aura,
        ThemePreset::Ayu,
        ThemePreset::Carbonfox,
        ThemePreset::Cobalt2,
        ThemePreset::Cursor,
        ThemePreset::Dracula,
        ThemePreset::Everforest,
        ThemePreset::Flexoki,
        ThemePreset::Catppuccin,
        ThemePreset::CatppuccinFrappe,
        ThemePreset::CatppuccinMacchiato,
        ThemePreset::Github,
        ThemePreset::Gruvbox,
        ThemePreset::Kanagawa,
        ThemePreset::Material,
        ThemePreset::Matrix,
        ThemePreset::Mercury,
        ThemePreset::Monokai,
        ThemePreset::Nightowl,
        ThemePreset::Nord,
        ThemePreset::OneDark,
        ThemePreset::Opencode,
        ThemePreset::Orng,
        ThemePreset::LucentOrng,
        ThemePreset::OsakaJade,
        ThemePreset::Palenight,
        ThemePreset::Rosepine,
        ThemePreset::Solarized,
        ThemePreset::Synthwave84,
        ThemePreset::Tokyonight,
        ThemePreset::Vercel,
        ThemePreset::Vesper,
        ThemePreset::Zenburn,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThemeSelection {
    Preset(ThemePreset),
    Custom,
}

impl Default for ThemeSelection {
    fn default() -> Self {
        Self::Preset(ThemePreset::Dark)
    }
}

impl Serialize for ThemeSelection {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            ThemeSelection::Preset(preset) => preset.serialize(serializer),
            ThemeSelection::Custom => serializer.serialize_str("custom"),
        }
    }
}

impl<'de> Deserialize<'de> for ThemeSelection {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        if raw == "custom" {
            return Ok(ThemeSelection::Custom);
        }
        serde_json::from_value(serde_json::Value::String(raw))
            .map(ThemeSelection::Preset)
            .map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomPalette {
    pub background: String,
    pub surface: String,
    pub text: String,
    pub muted: String,
    pub accent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_tab_background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_header_background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_input_background: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Ru,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatTheme {
    #[default]
    Modern,
    Compact,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TabStyle {
    #[default]
    Normal,
    Compact,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TimestampFormat {
    #[default]
    #[serde(rename = "HH:MM:SS")]
    HhMmSs24,
    #[serde(rename = "HH:MM")]
    HhMm24,
    #[serde(rename = "HH:MM:SS.sss")]
    HhMmSsMillis24,
    #[serde(rename = "hh:MM A")]
    HhMm12,
    #[serde(rename = "hh:MM:SS A")]
    HhMmSs12,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UsernameDisplayMode {
    #[default]
    LocalizedAndUsername,
    Localized,
    Username,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MentionAvatarStyle {
    #[default]
    Pill,
    Inline,
    Chip,
    Off,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FeedSourceIndicator {
    #[default]
    Channel,
    Platform,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatHeaderAction {
    History,
    Activities,
    Whispers,
    Filters,
    Moderation,
    Search,
    Chatters,
    Settings,
}

impl ChatHeaderAction {
    pub const ALL: [ChatHeaderAction; 8] = [
        ChatHeaderAction::History,
        ChatHeaderAction::Activities,
        ChatHeaderAction::Whispers,
        ChatHeaderAction::Filters,
        ChatHeaderAction::Moderation,
        ChatHeaderAction::Search,
        ChatHeaderAction::Chatters,
        ChatHeaderAction::Settings,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelfPingConfig {
    pub enabled: bool,
    pub color: String,
}

impl Default for SelfPingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            color: DEFAULT_SELF_PING_COLOR.to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotkeyConfig {
    pub new_tab: String,
    pub next_tab: String,
    pub prev_tab: String,
    pub tab_selector: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            new_tab: "ctrl+t".to_string(),
            next_tab: "ctrl+tab".to_string(),
            prev_tab: "alt+arrowleft".to_string(),
            tab_selector: "ctrl+l".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayAnimation {
    #[default]
    Slide,
    Fade,
    None,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OverlayPosition {
    #[default]
    Bottom,
    Top,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayConfig {
    pub background: String,
    pub text_color: String,
    pub font_size: u16,
    pub font_family: String,
    pub max_messages: u16,
    pub message_timeout: u32,
    pub show_platform_icon: bool,
    pub show_avatar: bool,
    pub show_badges: bool,
    pub animation: OverlayAnimation,
    pub position: OverlayPosition,
    pub port: u16,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            background: "transparent".to_string(),
            text_color: "#ffffff".to_string(),
            font_size: 14,
            font_family: "inter".to_string(),
            max_messages: 20,
            message_timeout: 0,
            show_platform_icon: true,
            show_avatar: true,
            show_badges: true,
            animation: OverlayAnimation::Slide,
            position: OverlayPosition::Bottom,
            port: DEFAULT_OVERLAY_SERVER_PORT,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ModerationButtonConfig {
    #[serde(rename_all = "camelCase")]
    Ban {
        id: String,
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Timeout {
        id: String,
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        duration_seconds: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Warn {
        id: String,
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    DeleteMessage {
        id: String,
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Unban {
        id: String,
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
}

pub fn default_moderation_buttons() -> Vec<ModerationButtonConfig> {
    vec![
        ModerationButtonConfig::Ban {
            id: "ban".to_string(),
            enabled: true,
            label: None,
            reason: None,
        },
        ModerationButtonConfig::Timeout {
            id: "timeout-5m".to_string(),
            enabled: true,
            label: Some("5m".to_string()),
            duration_seconds: 300,
            reason: None,
        },
        ModerationButtonConfig::Timeout {
            id: "timeout-10m".to_string(),
            enabled: true,
            label: Some("10m".to_string()),
            duration_seconds: 600,
            reason: None,
        },
        ModerationButtonConfig::Warn {
            id: "warn".to_string(),
            enabled: true,
            label: None,
            reason: DEFAULT_WARN_REASON.to_string(),
        },
        ModerationButtonConfig::DeleteMessage {
            id: "delete".to_string(),
            enabled: true,
            label: None,
        },
    ]
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum PlatformFilter {
    #[default]
    All,
    Selected(Vec<Platform>),
}

impl Serialize for PlatformFilter {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            PlatformFilter::All => serializer.serialize_str("all"),
            PlatformFilter::Selected(platforms) => platforms.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for PlatformFilter {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            All(String),
            List(Vec<Platform>),
        }

        match Raw::deserialize(deserializer)? {
            Raw::All(s) if s == "all" => Ok(PlatformFilter::All),
            Raw::All(other) => Err(serde::de::Error::custom(format!(
                "invalid platformFilter string: {other}"
            ))),
            Raw::List(list) => Ok(PlatformFilter::Selected(list)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacySplitConfig {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    pub size: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyChatLayout {
    pub version: u8,
    pub mode: String,
    pub splits: Vec<LegacySplitConfig>,
}

impl Default for LegacyChatLayout {
    fn default() -> Self {
        Self {
            version: 1,
            mode: "combined".to_string(),
            splits: vec![LegacySplitConfig {
                id: "default".to_string(),
                kind: "combined".to_string(),
                channel_id: None,
                size: 100.0,
            }],
        }
    }
}

const fn default_true() -> bool {
    true
}

const fn default_false() -> bool {
    false
}

fn default_font_family() -> String {
    "inter".to_string()
}

fn default_chat_font_family() -> String {
    CHAT_FONT_INHERIT.to_string()
}

const fn default_font_size() -> u16 {
    14
}

const fn default_app_font_size() -> u16 {
    APP_FONT_SIZE_DEFAULT
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub theme: ThemeSelection,
    #[serde(default)]
    pub theme_mode: ThemeMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_palette: Option<CustomPalette>,
    #[serde(default)]
    pub chat_theme: ChatTheme,
    #[serde(default)]
    pub tab_style: TabStyle,
    #[serde(default = "default_false")]
    pub extend_wrapped_tabs: bool,
    #[serde(default = "default_font_family")]
    pub font_family: String,
    #[serde(default = "default_app_font_size")]
    pub app_font_size: u16,
    #[serde(default = "default_chat_font_family")]
    pub chat_font_family: String,
    #[serde(default = "default_font_size")]
    pub font_size: u16,
    #[serde(default = "default_true")]
    pub show_platform_color_stripe: bool,
    #[serde(default = "default_true")]
    pub show_platform_icon: bool,
    #[serde(default = "default_true")]
    pub show_timestamp: bool,
    #[serde(default)]
    pub timestamp_format: TimestampFormat,
    #[serde(default)]
    pub username_display_mode: UsernameDisplayMode,
    #[serde(default = "default_true")]
    pub reply_on_double_click: bool,
    #[serde(default = "default_true")]
    pub show_twitch_join_part: bool,
    #[serde(default = "default_true")]
    pub show_avatars: bool,
    #[serde(default = "default_true")]
    pub show_badges: bool,
    #[serde(default)]
    pub mention_avatar_style: MentionAvatarStyle,
    #[serde(default = "default_true")]
    pub show_mention_avatar: bool,
    #[serde(default = "default_true")]
    pub show_channel_label: bool,
    #[serde(default)]
    pub feed_source_indicator: FeedSourceIndicator,
    #[serde(default = "default_true")]
    pub show_message_borders: bool,
    #[serde(default = "default_false")]
    pub show_chat_image_previews: bool,
    #[serde(default = "default_true")]
    pub show_moderation_rail: bool,
    #[serde(default = "default_true")]
    pub show_moderation_buttons: bool,
    #[serde(default = "default_moderation_buttons")]
    pub moderation_buttons: Vec<ModerationButtonConfig>,
    #[serde(default = "default_false")]
    pub show_obs_remote_button: bool,
    #[serde(default)]
    pub chat_header_actions: Vec<ChatHeaderAction>,
    #[serde(default = "default_true")]
    pub emote_session_cache: bool,
    #[serde(default)]
    pub emote_scale: EmoteScaleSettings,
    #[serde(default)]
    pub platform_filter: PlatformFilter,
    #[serde(default)]
    pub hotkeys: HotkeyConfig,
    #[serde(default)]
    pub overlay: OverlayConfig,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default = "default_false")]
    pub start_minimized: bool,
    #[serde(default = "default_true")]
    pub twir_integration_enabled: bool,
    #[serde(default = "default_false")]
    pub twir_now_playing_enabled: bool,
    #[serde(default = "default_true")]
    pub jeetbot_integration_enabled: bool,
    #[serde(default = "default_true")]
    pub fossabot_integration_enabled: bool,
    #[serde(default = "default_true")]
    pub nightbot_integration_enabled: bool,
    #[serde(default = "default_true")]
    pub streamlabs_integration_enabled: bool,
    #[serde(default = "default_true")]
    pub stream_elements_integration_enabled: bool,
    #[serde(default = "default_true")]
    pub potat_integration_enabled: bool,
    #[serde(default = "default_true")]
    pub supibot_integration_enabled: bool,
    #[serde(default)]
    pub chat_layout: LegacyChatLayout,
    #[serde(default)]
    pub self_ping: SelfPingConfig,
}

impl AppSettings {
    pub const fn is_bot_integration_enabled(
        &self,
        source: crate::domain::BotCommandSource,
    ) -> bool {
        match source {
            crate::domain::BotCommandSource::Twir => self.twir_integration_enabled,
            crate::domain::BotCommandSource::Jeetbot => self.jeetbot_integration_enabled,
            crate::domain::BotCommandSource::Fossabot => self.fossabot_integration_enabled,
            crate::domain::BotCommandSource::Nightbot => self.nightbot_integration_enabled,
            crate::domain::BotCommandSource::Streamlabs => self.streamlabs_integration_enabled,
            crate::domain::BotCommandSource::StreamElements => {
                self.stream_elements_integration_enabled
            }
            crate::domain::BotCommandSource::Potat => self.potat_integration_enabled,
            crate::domain::BotCommandSource::Supibot => self.supibot_integration_enabled,
        }
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Language::En,
            theme: ThemeSelection::Preset(ThemePreset::Dark),
            theme_mode: ThemeMode::Dark,
            custom_palette: None,
            chat_theme: ChatTheme::Modern,
            tab_style: TabStyle::Normal,
            extend_wrapped_tabs: false,
            font_family: "inter".to_string(),
            app_font_size: APP_FONT_SIZE_DEFAULT,
            chat_font_family: CHAT_FONT_INHERIT.to_string(),
            font_size: 14,
            show_platform_color_stripe: true,
            show_platform_icon: true,
            show_timestamp: true,
            timestamp_format: TimestampFormat::HhMmSs24,
            username_display_mode: UsernameDisplayMode::LocalizedAndUsername,
            reply_on_double_click: true,
            show_twitch_join_part: true,
            show_avatars: true,
            show_badges: true,
            mention_avatar_style: MentionAvatarStyle::Pill,
            show_mention_avatar: true,
            show_channel_label: true,
            feed_source_indicator: FeedSourceIndicator::Channel,
            show_message_borders: true,
            show_chat_image_previews: false,
            show_moderation_rail: true,
            show_moderation_buttons: true,
            moderation_buttons: default_moderation_buttons(),
            show_obs_remote_button: false,
            chat_header_actions: Vec::new(),
            emote_session_cache: true,
            emote_scale: EmoteScaleSettings::default(),
            platform_filter: PlatformFilter::All,
            hotkeys: HotkeyConfig::default(),
            overlay: OverlayConfig::default(),
            auto_check_updates: true,
            close_to_tray: true,
            start_minimized: false,
            twir_integration_enabled: true,
            twir_now_playing_enabled: false,
            jeetbot_integration_enabled: true,
            fossabot_integration_enabled: true,
            nightbot_integration_enabled: true,
            streamlabs_integration_enabled: true,
            stream_elements_integration_enabled: true,
            potat_integration_enabled: true,
            supibot_integration_enabled: true,
            chat_layout: LegacyChatLayout::default(),
            self_ping: SelfPingConfig::default(),
        }
    }
}
