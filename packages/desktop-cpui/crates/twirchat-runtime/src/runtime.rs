use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex, RwLock as StdRwLock};
use std::time::{Duration, Instant};

use chrono::Utc;
use cpui::Waker;
use tokio::sync::{Semaphore, mpsc};
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::assets::{IconCache, build_font_set};
use crate::config::AppConfig;
use crate::cosmetics::{
    AvatarResolver, CoalescedWaker, CosmeticsLookupStatus, CosmeticsRegistry, EmoteProvidersClient,
    FfzRoomBadges, ImageCache, PaintCache, SevenTvClient, SevenTvEventHandle, SevenTvEventOutput,
    SevenTvUserCosmetics, TwitchAuthContext, parse_twitch_badges_bytes, spawn_seventv_event_client,
};
use crate::domain::{
    CompiledRulesEngine, FilterContext, MessageSimilarityClassifier, MessageSimilarityFlags,
    PrefixedBotCommand, RenderToken, RowClassification, TokenizeOptions, build_message_tokens,
};
use crate::domain::{format_author_name, format_timestamp};
use crate::i18n::tr;
use crate::integrations::{
    BotIntegrationsClient, BotProvider, ChannelBotPresence, ChatImagePreviewCache,
    ClipboardUploadImage, DonationChatEntry, DonationConnectorHandle, DonationCredential,
    DonationEndpoints, DonationProvider, DonationStatus, DonationSupervisorConfig,
    ImageUploadResult, ImageUploaderClient, ImageUploaderError, NotificationContext,
    NotificationDispatcher, NotificationTarget, ObsRemoteClient, ObsRemoteEvent, ObsRemoteSnapshot,
    OverlayServerHandle, PluginChannel, PluginCommandInput, PluginHost, PluginHostAction,
    PluginHostEvent, PluginManifest, PluginRegistration, PluginTransportMessage,
    REMOTE_UPDATE_INTERVAL, ResolvedChatPreview, ScannedPlugin, TranslationClient,
    TranslationRequest, TranslationResult, TwirNowPlayingTrack, TwirUploadTokens,
    build_plugin_http_client, collect_clipboard_upload_images, compare_semver,
    delete_donation_credential, detect_active_bots_from_logins, detect_raster_image,
    download_remote_plugin, extract_candidate_preview_urls, install_local_plugin_package,
    install_remote_plugin_package, load_donation_sharing, load_saved_donation_credential,
    open_external_url, play_notification_sound, read_remote_plugin_manifest, remote_manifest_url,
    remove_plugin_package, revoke_donatex_token, save_donation_credential, save_donation_sharing,
    scan_installed_plugins, spawn_oauth_donation_connector, spawn_supervised_donation_connector,
    stage_remote_plugin_update, start_overlay_server, write_plugin_enabled_marker,
};
use crate::model::ActiveMainView;
use crate::model::{
    Account, AppSettings, ChatAuthor, ChatBadge, ClosedTabEntry, ConnectionMode, EmoteCatalogEntry,
    EmoteOccurrence, EmoteProvider, EmoteSource, EmoteSpan, HighlightTarget, IgnoreAction,
    IgnoreRule, IgnoreTarget, ImageUploaderProvider, Language, LayoutNode, MessageKind,
    ModerationAction, ModerationOutcome, NormalizedChatMessage, NoticeKind, PanelContent, Platform,
    PlatformConnectionState, PlatformStatus, RoomState, SplitDirection, StreamStatus,
    TimestampFormat, TranslationProvider, UsernameDisplayMode, WatchedChannel,
    WatchedChannelsLayout, chat_message_identity, normalize_unix_timestamp_ms,
};
use crate::net::auth::{
    AuthSignInEvent, DeviceCodePrompt, KickAuth, TwitchAuth, TwitchWebSession, VkPlayAuth,
    YouTubeAuth,
};
use crate::net::auth_server::{AuthServerHandle, start_auth_server};
use crate::net::backend_ws::{
    BackendClient, BackendToDesktopMessage, ChannelStatusQuery, DonationShareChannel,
    DonationShareIdentity,
};
use crate::net::http::{now_unix_ms, now_unix_secs};
use crate::platforms::events::{
    AutoModHeldEvent, PinnedChatMessage, PlatformRuntimeEvent, TwitchWhisperEvent,
};
use crate::platforms::manager::{
    HOME_BUFFER_CAPACITY, PlatformCoordinator, SendChatOutcome, WATCHED_BUFFER_CAPACITY,
};
use crate::platforms::status_poller::DEFAULT_STATUS_POLL_INTERVAL;
use crate::platforms::twitch::{TwitchEventSubClient, TwitchHelixCredentials, TwitchSendOutcome};
use crate::store::{
    AccountStore, AllPreferences, ChannelStore, ChatFileLogger, ChatHistoryQuery, Database,
    GLOBAL_TWITCH_BADGE_SCOPE, HistoryRetention, MAX_HOME_PLUGIN_CHANNELS, MessageBatchWriter,
    MessageStore, SettingsStore, TwitchBadgeCatalogStore, UserAliasStore, UserNotesStore,
    WatchedChannelStore,
};
use crate::theme::color::{color_to_rgba_u32, readable_color_on};
use crate::theme::{ResolvedTheme, clamp_app_font_size, resolve_theme_from_settings};
use crate::updater::UpdateService;

pub const HOME_TAB_ID: &str = "home";
pub const KEY_OBS_PROFILES: &str = "obs_remote_profiles_v1";
pub const KEY_INSTALLED_PLUGINS: &str = "installed_plugins_v1";
pub const KEY_DONATION_SHARING: &str = "donation_sharing_v1";
const SECRET_TWIR_UPLOAD_TOKENS: &str = "twir_upload_tokens";
const LEGACY_SECRET_TWIR_UPLOAD_TOKENS: &str = "image-uploader:twir";
const MEMORY_TRIM_INTERVAL: Duration = Duration::from_secs(10);
const BACKGROUND_DRAIN_INTERVAL: Duration = Duration::from_secs(2);
const PINNED_POLL_INTERVAL: Duration = Duration::from_secs(15);
const NOW_PLAYING_POLL_INTERVAL: Duration = Duration::from_secs(30);
const MAX_BANNER_ID_CACHE: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedPollTarget {
    pub channel_key: String,
    pub channel_slug: String,
    pub broadcaster_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwirNowPlayingCandidate {
    pub platform: Platform,
    pub channel_slug: String,
    pub platform_channel_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowPlayingPollTarget {
    pub target_key: String,
    pub candidates: Vec<TwirNowPlayingCandidate>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BannerPollTargets {
    pub pinned_twitch: Vec<PinnedPollTarget>,
    pub now_playing: Vec<NowPlayingPollTarget>,
    pub force_refresh_seq: u64,
}
const NEGATIVE_RETRY_COOLDOWN: Duration = Duration::from_secs(60);
const MAX_RESOLVED_AVATARS: usize = 2_000;
const MAX_AUTHOR_APPEARANCES: usize = 2_000;
const MAX_AUTHOR_CHANNELS: usize = 2_000;
const MAX_MENTION_LOOKUPS: usize = 1_000;
const MAX_RECENT_DONATION_KEYS: usize = 1_000;
const MAX_READABLE_COLOR_CACHE: usize = 1_024;
const MAX_SIGNALS_PER_TICK: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsConnectionProfile {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub has_password: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamCategoryResult {
    pub id: String,
    pub name: String,
    pub box_art_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamEditorInfo {
    pub channel_id: String,
    pub is_live: bool,
    pub viewers: u64,
    pub title: String,
    pub category_id: String,
    pub category_name: String,
    pub loading: bool,
    pub saving: bool,
    pub last_saved_at: Option<Instant>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObsScreenshotKind {
    Program,
    Preview,
    Thumbnail,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DonationConnectionState {
    pub connected: bool,
    pub connecting: bool,
    pub authorizing: bool,
    pub share_with_viewers: bool,
    pub error: Option<String>,
}

const PLUGIN_EV_MESSAGE: u8 = 1 << 0;
const PLUGIN_EV_CHANNEL_STATUS: u8 = 1 << 1;
const PLUGIN_EV_CHAT_EVENT: u8 = 1 << 2;
const PLUGIN_EV_ROOM_STATE: u8 = 1 << 3;
const PLUGIN_EV_MODERATION: u8 = 1 << 4;
const PLUGIN_EV_CHAT_CLEARED: u8 = 1 << 5;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPluginRecord {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source: String,
    pub enabled: bool,
    #[serde(default)]
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_error: Option<String>,
}

impl InstalledPluginRecord {
    fn from_scanned(s: ScannedPlugin) -> Self {
        Self {
            id: s.id,
            name: s.name,
            version: s.version,
            source: s.package_dir.to_string_lossy().into_owned(),
            enabled: s.enabled,
            status: s.status,
            error: s.error,
            source_url: s.source_url,
            update_error: None,
        }
    }
}

#[derive(Debug, Clone)]
struct ActivePluginTransportConn {
    plugin_id: String,
    plugin_platform: String,
    channel_slug: String,
    connection_id: Option<u64>,
}

/// Cached formatted display strings on each `EnrichedChatRow` so steady-state frames perform
/// zero `chrono::Local` timezone conversions and zero `format!` allocations per visible row.
#[derive(Debug, Default)]
struct RowDisplayCacheInner {
    timestamp: Option<(TimestampFormat, Arc<str>, Arc<str>)>,
    author_label: Option<(u64, UsernameDisplayMode, Arc<str>)>,
}

#[derive(Debug, Default)]
pub struct RowDisplayCache {
    inner: StdMutex<RowDisplayCacheInner>,
}

impl Clone for RowDisplayCache {
    fn clone(&self) -> Self {
        let guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self {
            inner: StdMutex::new(RowDisplayCacheInner {
                timestamp: guard.timestamp.clone(),
                author_label: guard.author_label.clone(),
            }),
        }
    }
}

impl RowDisplayCache {
    pub fn with_timestamp(timestamp_ms: i64, fmt: TimestampFormat) -> Self {
        let plain: Arc<str> = format_timestamp(timestamp_ms, fmt).into();
        let compact: Arc<str> = format!("{plain} ").into();
        Self {
            inner: StdMutex::new(RowDisplayCacheInner {
                timestamp: Some((fmt, plain, compact)),
                author_label: None,
            }),
        }
    }

    pub fn timestamp(&self, timestamp_ms: i64, fmt: TimestampFormat) -> Arc<str> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((cached_fmt, plain, _)) = &guard.timestamp
            && *cached_fmt == fmt
        {
            return Arc::clone(plain);
        }
        let plain: Arc<str> = format_timestamp(timestamp_ms, fmt).into();
        let compact: Arc<str> = format!("{plain} ").into();
        guard.timestamp = Some((fmt, Arc::clone(&plain), compact));
        plain
    }

    pub fn timestamp_compact(&self, timestamp_ms: i64, fmt: TimestampFormat) -> Arc<str> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((cached_fmt, _, compact)) = &guard.timestamp
            && *cached_fmt == fmt
        {
            return Arc::clone(compact);
        }
        let plain: Arc<str> = format_timestamp(timestamp_ms, fmt).into();
        let compact: Arc<str> = format!("{plain} ").into();
        guard.timestamp = Some((fmt, plain, Arc::clone(&compact)));
        compact
    }

    pub fn author_label(
        &self,
        author: &ChatAuthor,
        alias_revision: u64,
        mode: UsernameDisplayMode,
        alias: Option<&str>,
    ) -> Arc<str> {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some((cached_rev, cached_mode, label)) = &guard.author_label
            && *cached_rev == alias_revision
            && *cached_mode == mode
        {
            return Arc::clone(label);
        }
        let label: Arc<str> = format_author_name(author, mode, alias).into();
        guard.author_label = Some((alias_revision, mode, Arc::clone(&label)));
        label
    }
}

/// Bounded `(raw_color_u32, bg_color_u32) -> cpui::Color` cache avoiding repeated hex parsing and
/// `powf(2.4)` sRGB contrast loops across every visible author and `@mention` on every frame.
#[derive(Debug, Default)]
pub struct ReadableColorCache {
    entries: HashMap<(u32, u32), cpui::Color>,
}

impl ReadableColorCache {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn readable_color_on(&mut self, hex: &str, background: cpui::Color) -> cpui::Color {
        let Some(raw_rgb) = parse_hex_rgb_u32(hex) else {
            return readable_color_on(hex, background);
        };
        let bg_u32 = color_to_rgba_u32(background);
        if let Some(&cached) = self.entries.get(&(raw_rgb, bg_u32)) {
            return cached;
        }
        let lifted = readable_color_on(hex, background);
        if self.entries.len() >= MAX_READABLE_COLOR_CACHE {
            self.entries.clear();
        }
        self.entries.insert((raw_rgb, bg_u32), lifted);
        lifted
    }

    pub fn resolve_author_color(
        &mut self,
        author: &ChatAuthor,
        theme: &ResolvedTheme,
    ) -> cpui::Color {
        match author.color.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(hex) => self.readable_color_on(hex, theme.bg),
            None => theme.text,
        }
    }
}

fn parse_hex_rgb_u32(input: &str) -> Option<u32> {
    let trimmed = input.trim();
    let hex = trimmed.strip_prefix('#').unwrap_or(trimmed).as_bytes();
    let hex_val = |b: u8| -> Option<u32> {
        match b {
            b'0'..=b'9' => Some(u32::from(b - b'0')),
            b'a'..=b'f' => Some(u32::from(b - b'a' + 10)),
            b'A'..=b'F' => Some(u32::from(b - b'A' + 10)),
            _ => None,
        }
    };
    match hex.len() {
        3 => {
            let r = hex_val(hex[0])?;
            let g = hex_val(hex[1])?;
            let b = hex_val(hex[2])?;
            Some(((r * 17) << 16) | ((g * 17) << 8) | (b * 17))
        }
        6 => {
            let r = (hex_val(hex[0])? << 4) | hex_val(hex[1])?;
            let g = (hex_val(hex[2])? << 4) | hex_val(hex[3])?;
            let b = (hex_val(hex[4])? << 4) | hex_val(hex[5])?;
            Some((r << 16) | (g << 8) | b)
        }
        _ => None,
    }
}

/// Shared snapshot describing what is currently visible on screen so background Tokio tasks can
/// skip waking the UI thread for pure background-tab messages whose tabs are already marked unread.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VisibleWakeFilter {
    pub main_view: ActiveMainView,
    pub visible_channels: HashSet<(Platform, String)>,
    pub unread_lit_tabs: HashSet<String>,
    pub channel_to_tabs: HashMap<(Platform, String), Vec<String>>,
    pub mention_keywords: Vec<String>,
    pub has_global_chat_modal: bool,
    pub has_complex_mention_rules: bool,
}

impl VisibleWakeFilter {
    pub fn is_channel_visible(&self, platform: Platform, norm_channel: &str) -> bool {
        if self.has_global_chat_modal {
            return true;
        }
        self.visible_channels
            .iter()
            .any(|(p, c)| *p == platform && c == norm_channel)
    }

    pub fn should_wake_for_chat_message(&self, msg: &NormalizedChatMessage) -> bool {
        if self.has_global_chat_modal || self.has_complex_mention_rules {
            return true;
        }
        let norm_channel = msg.platform.normalize_channel_id(&msg.channel_id);
        let key = (msg.platform, norm_channel);
        if self.visible_channels.contains(&key) {
            return true;
        }
        if let Some(tabs) = self.channel_to_tabs.get(&key) {
            // If any tab containing this channel is NOT already lit as unread, waking will flip
            // that tab's unread indicator from `0 -> 1` in the tab bar (when on Chat view).
            if self.main_view == ActiveMainView::Chat
                && tabs.iter().any(|tid| !self.unread_lit_tabs.contains(tid))
            {
                return true;
            }
        }
        if msg.kind == MessageKind::System {
            return false;
        }
        if !self.mention_keywords.is_empty() {
            let lower = msg.text.to_lowercase();
            if self
                .mention_keywords
                .iter()
                .any(|kw| !kw.is_empty() && lower.contains(kw.as_str()))
            {
                return true;
            }
            if let Some(reply) = &msg.reply {
                let parent_user = reply.parent_author.username.to_lowercase();
                let parent_disp = reply.parent_author.display_name.to_lowercase();
                if self
                    .mention_keywords
                    .iter()
                    .any(|kw| !kw.is_empty() && (kw == &parent_user || kw == &parent_disp))
                {
                    return true;
                }
            }
        }
        false
    }
}

/// A single message row ready for O(1) virtualized rendering — pre-enriched and pre-tokenized
/// ONCE at ingestion time so `ui.list` never re-tokenizes per frame.
#[derive(Debug, Clone)]
pub struct EnrichedChatRow {
    pub row_key: u64,
    pub message: NormalizedChatMessage,
    pub tokens: Vec<RenderToken>,
    pub classification: RowClassification,
    pub similarity: MessageSimilarityFlags,
    pub moderation: Option<ModerationOutcome>,
    pub translated_text: Option<String>,
    pub automod_held: Option<AutoModHeldEvent>,
    pub donation: Option<DonationChatEntry>,
    pub preview_urls: Arc<[String]>,
    pub display_cache: RowDisplayCache,
}

#[derive(Debug, Clone)]
pub struct ToastNotice {
    pub text: String,
    pub is_error: bool,
    pub expires_at: Instant,
}

pub enum RuntimeSignal {
    PlatformEvent(PlatformRuntimeEvent),
    SevenTvEvent(SevenTvEventOutput),
    AvatarResolved {
        platform: Platform,
        user_id: String,
        url: String,
    },
    UserCosmeticsLoaded {
        platform: Platform,
        user_id: String,
        cosmetics: SevenTvUserCosmetics,
    },
    UserProviderBadgesLoaded {
        platform: Platform,
        user_id: String,
        badges: Vec<ChatBadge>,
    },
    UserPersonalEmotesLoaded {
        platform: Platform,
        user_id: String,
        emotes: Vec<EmoteCatalogEntry>,
    },
    TwitchClientIdDiscovered(String),
    TwitchGlobalBadgesLoaded,
    TwitchChannelBadgesLoaded {
        channel_id: String,
        with_helix: bool,
    },
    MentionUserResolved {
        platform: Platform,
        query_login: String,
        user_id: Option<String>,
        username: Option<String>,
        display_name: Option<String>,
        avatar_url: Option<String>,
    },
    GlobalEmotesLoaded {
        provider: EmoteProvider,
        emotes: Vec<Arc<EmoteCatalogEntry>>,
    },
    UserTwitchEmotesLoaded {
        user_id: String,
        emotes: Vec<Arc<EmoteCatalogEntry>>,
    },
    TwitchChannelIdentityLoaded {
        channel_id: String,
        broadcaster_id: String,
        display_name: String,
        avatar_url: Option<String>,
    },
    ChannelEmotesLoaded {
        platform: Platform,
        channel_id: String,
        provider: EmoteProvider,
        emotes: Vec<Arc<EmoteCatalogEntry>>,
        seven_tv_user_id: Option<String>,
        emote_set_id: Option<String>,
        emote_set_name: Option<String>,
    },
    FfzRoomBadgesLoaded {
        platform: Platform,
        channel_id: String,
        room_badges: FfzRoomBadges,
    },
    BotCommandsLoaded {
        channel_key: String,
        commands: Vec<PrefixedBotCommand>,
    },
    NowPlayingLoaded {
        channel_key: String,
        track: Option<TwirNowPlayingTrack>,
    },
    PinnedMessageLoaded {
        channel_key: String,
        pinned: Option<PinnedChatMessage>,
    },
    AuthSignedIn(AuthSignInEvent),
    DeviceCodePrompt(DeviceCodePrompt),
    DeviceCodeFinished(Result<AuthSignInEvent, String>),
    SendFinished {
        pane_id: String,
        submitted: String,
        keep_input: bool,
        result: Result<SendChatOutcome, String>,
        local_echo: Option<Box<NormalizedChatMessage>>,
    },
    ImageUploaded {
        pane_id: String,
        result: Result<ImageUploadResult, String>,
    },
    ClipboardImagesPrepared {
        pane_id: String,
        images: Vec<ClipboardUploadImage>,
    },
    TwirUploaderSessionExpired,
    ChatPreviewResolved {
        url: String,
        preview: Option<ResolvedChatPreview>,
    },
    TranslationFinished {
        identity_key: String,
        result: Result<TranslationResult, String>,
    },
    Notice {
        text: String,
        is_error: bool,
    },
    AuthLinkReady {
        platform: Platform,
        url: String,
    },
    StreamInfoLoaded {
        platform: Platform,
        info: StreamEditorInfo,
    },
    StreamInfoError {
        platform: Platform,
        error: String,
    },
    CategorySearchResults {
        platform: Platform,
        query: String,
        items: Vec<StreamCategoryResult>,
    },
    StreamInfoSaved {
        platform: Platform,
        title: String,
        category_id: String,
        category_name: String,
        result: Result<(), String>,
    },
    TwitchPointsSessionUpdated(Result<Option<TwitchWebSession>, String>),
    TwitchWebSessionUpdated(Result<Option<TwitchWebSession>, String>),
    TwirUploaderAuthFinished(Result<TwirUploadTokens, String>),
    ObsConnected {
        profile_id: String,
        client: Arc<ObsRemoteClient>,
        snapshot: Box<ObsRemoteSnapshot>,
    },
    ObsConnectFailed {
        profile_id: String,
        error: String,
    },
    ObsEvent(ObsRemoteEvent),
    ObsScreenshotReady {
        kind: ObsScreenshotKind,
        scene: String,
        bitmap: cpui::Bitmap,
    },
    DonationStatusChanged(DonationStatus),
    DonationReceived(DonationChatEntry),
    SharedDonationReceived {
        channel: DonationShareChannel,
        entry: DonationChatEntry,
    },
    PluginInstallFinished {
        result: Result<InstalledPluginRecord, String>,
    },
    PluginUpdateFinished {
        id: String,
        manual: bool,
        result: Result<Option<(InstalledPluginRecord, Option<PluginRegistration>)>, String>,
    },
    PluginStarted {
        id: String,
        result: Result<PluginRegistration, String>,
    },
    PluginTransportConnected {
        watched_channel_id: String,
        plugin_id: String,
        result: Result<u64, String>,
    },
    PluginAddSystemMessage {
        channel: PluginChannel,
        text: String,
    },
    PluginSendMessage {
        channel: PluginChannel,
        text: String,
    },
    PluginCommandFinished {
        command: String,
        result: Result<(), String>,
    },
    PluginEvent(PluginHostEvent),
    SystemFontsLoaded(Vec<String>),
    StreamingProcessDetected(bool),
    AutoModStatusUpdated {
        message_id: String,
        status: String,
    },
    PaintLayerImageLoaded {
        url: String,
        bitmap: cpui::Bitmap,
    },
    ActivePollUpdated {
        channel_key: String,
        poll: Option<crate::platforms::twitch::GqlPoll>,
    },
    ActivePredictionUpdated {
        channel_key: String,
        prediction: Option<crate::platforms::twitch::GqlPrediction>,
    },
}

/// Completed send or upload callback delivered to the UI layer so pane composer state can update.
#[derive(Debug, Clone)]
pub enum UiRuntimeCallback {
    SendSucceeded {
        pane_id: String,
        submitted: String,
        keep_input: bool,
    },
    ImageUploaded {
        pane_id: String,
        image_url: String,
        deletion_url: Option<String>,
    },
    ImageUploadFailed {
        pane_id: String,
        error: String,
    },
    ClipboardImagesReady {
        pane_id: String,
        images: Vec<ClipboardUploadImage>,
    },
    DeviceCodeOpened(DeviceCodePrompt),
    DeviceCodeClosed,
}

/// Unified desktop runtime bridging all async Tokio subsystems and SQLite repositories
/// to the immediate-mode `cpui::App` main UI thread via non-blocking channels + `cpui::Waker`.
pub struct AppRuntime {
    pub config: AppConfig,
    pub tokio_rt: Arc<tokio::runtime::Runtime>,

    // Persistence stores
    pub db: Database,
    pub account_store: AccountStore,
    pub settings_store: SettingsStore,
    pub channel_store: ChannelStore,
    pub watched_store: WatchedChannelStore,
    pub alias_store: UserAliasStore,
    pub notes_store: UserNotesStore,
    pub badge_store: TwitchBadgeCatalogStore,
    pub message_store: MessageStore,
    pub batch_writer: MessageBatchWriter,
    pub file_logger: ChatFileLogger,
    last_memory_trim_at: Instant,

    // Live UI state & preferences
    pub prefs: AllPreferences,
    pub preview_app_settings: Option<AppSettings>,
    pub resolved_theme: ResolvedTheme,
    pub readable_color_cache: ReadableColorCache,
    pub chat_font_kind: Option<cpui::FontKind>,
    pub accounts: Vec<Account>,
    pub active_accounts: HashMap<Platform, Account>,
    pub saved_home_channels: HashMap<Platform, Vec<String>>,
    pub watched_channels: Vec<WatchedChannel>,
    watched_channel_index: HashMap<String, usize>,
    channel_to_tabs: HashMap<Platform, HashMap<String, Vec<String>>>,
    pub user_aliases: HashMap<Platform, HashMap<String, String>>,
    pub alias_revision: u64,
    pub tab_layouts: HashMap<String, WatchedChannelsLayout>,
    pub tab_layout_revision: u64,
    pub tab_bar_revision: u64,
    pub active_tab_id: String,
    pub tab_unread: HashMap<String, usize>,
    pub tab_mentions: HashMap<String, usize>,
    pub tab_history: Vec<String>,
    pub tab_history_pos: usize,

    // Message buffers & live channel metadata
    pub channel_messages: HashMap<String, VecDeque<Arc<EnrichedChatRow>>>,
    pub channel_revisions: HashMap<String, u64>,
    pub rules_revision: u64,
    channel_identities: HashMap<String, HashSet<String>>,
    author_channels: HashMap<(Platform, String), HashSet<String>>,
    author_channels_order: VecDeque<(Platform, String)>,
    pub room_states: HashMap<(Platform, String), RoomState>,
    pub stream_statuses: HashMap<(Platform, String), StreamStatus>,
    pub connection_states: HashMap<String, PlatformConnectionState>,
    pub automod_held: Vec<AutoModHeldEvent>,
    pub whispers: Vec<TwitchWhisperEvent>,
    pub pinned_messages: HashMap<String, PinnedChatMessage>,
    pub active_polls: HashMap<String, crate::platforms::twitch::GqlPoll>,
    pub active_predictions: HashMap<String, crate::platforms::twitch::GqlPrediction>,
    requested_paint_layer_images: HashSet<String>,
    pub now_playing: HashMap<String, TwirNowPlayingTrack>,
    pub bot_commands: HashMap<String, Vec<PrefixedBotCommand>>,
    pub recent_authors: HashMap<String, Vec<AuthorEntry>>,
    pub resolved_avatars: HashMap<(Platform, String), String>,
    resolved_avatars_order: VecDeque<(Platform, String)>,
    pub author_appearances: HashMap<(Platform, String), AuthorAppearance>,
    author_appearances_order: VecDeque<(Platform, String)>,

    // Cosmetics, rendering caches & domain engines
    pub cosmetics: CosmeticsRegistry,
    pub seventv_client: SevenTvClient,
    pub seventv_events: Option<SevenTvEventHandle>,
    pub emote_providers: EmoteProvidersClient,
    pub avatar_resolver: AvatarResolver,
    pub image_cache: ImageCache,
    pub paint_cache: PaintCache,
    pub icon_cache: IconCache,
    pub rules_engine: CompiledRulesEngine,
    pub similarity: MessageSimilarityClassifier,

    // Network & integrations
    pub coordinator: Arc<PlatformCoordinator>,
    twitch_client_id: Arc<StdRwLock<Option<String>>>,
    pub backend: Option<BackendClient>,
    pub twitch_auth: Option<TwitchAuth>,
    pub youtube_auth: Option<YouTubeAuth>,
    pub kick_auth: Option<KickAuth>,
    pub vkplay_auth: Option<VkPlayAuth>,
    pub auth_server: Option<AuthServerHandle>,
    pub overlay_server: Option<OverlayServerHandle>,
    pub obs_client: Option<Arc<ObsRemoteClient>>,
    pub obs_snapshot: Option<ObsRemoteSnapshot>,
    pub obs_profiles: Vec<ObsConnectionProfile>,
    pub obs_connected_profile_id: Option<String>,
    pub obs_connecting: bool,
    pub obs_error: Option<String>,
    pub obs_metering_active: bool,
    obs_metering_atomic: Arc<AtomicBool>,
    pub obs_meters: HashMap<String, Vec<f32>>,
    pub obs_program_frame: Option<(String, cpui::Bitmap)>,
    pub obs_preview_frame: Option<(String, cpui::Bitmap)>,
    pub obs_scene_thumbs: HashMap<String, cpui::Bitmap>,
    pub obs_last_screenshot_poll: Option<Instant>,
    pub stream_info_cache: HashMap<Platform, StreamEditorInfo>,
    pub stream_categories: HashMap<Platform, (String, Vec<StreamCategoryResult>)>,
    pub donation_states: HashMap<DonationProvider, DonationConnectionState>,
    donation_handles: HashMap<DonationProvider, DonationConnectorHandle>,
    pub donation_feed: Vec<DonationChatEntry>,
    recent_donation_keys: HashSet<String>,
    recent_donation_keys_order: VecDeque<String>,
    pub twitch_points_session: Option<TwitchWebSession>,
    pub twitch_web_session: Option<TwitchWebSession>,
    pub twir_upload_connected: bool,
    pub installed_plugins: Vec<InstalledPluginRecord>,
    pub plugin_registrations: HashMap<String, PluginRegistration>,
    pub plugin_install_in_flight: bool,
    pub plugin_updating_id: Option<String>,
    pub plugin_clear_input_nonce: u64,
    plugin_subscribed_events: u8,
    plugin_channels_snapshot: Arc<StdRwLock<Vec<PluginChannel>>>,
    active_plugin_transports: HashMap<String, ActivePluginTransportConn>,
    plugin_conn_index: HashMap<(String, u64), String>,
    pub system_fonts: Vec<String>,
    pub system_fonts_loaded: bool,
    pub pending_copy_text: Option<String>,
    pub pending_taskbar_flash: bool,
    pub streaming_process_detected: bool,
    twitch_auth_cancel_tx: Option<tokio::sync::watch::Sender<bool>>,
    banner_targets_tx: tokio::sync::watch::Sender<BannerPollTargets>,
    banner_shutdown_tx: Option<tokio::sync::watch::Sender<bool>>,
    banner_force_refresh_seq: Cell<u64>,
    pub image_uploader: ImageUploaderClient,
    pub preview_cache: ChatImagePreviewCache,
    pub translation_client: TranslationClient,
    pub bot_client: BotIntegrationsClient,
    pub notifications: Arc<NotificationDispatcher>,
    pub plugin_host: Option<Arc<PluginHost>>,
    eventsub_client: Option<Arc<TwitchEventSubClient>>,
    eventsub_account_id: Option<String>,
    eventsub_watched_channels: HashSet<String>,
    pub updater: UpdateService,
    last_updater_revision: u64,

    // Async -> UI bridge
    ui_tx: mpsc::UnboundedSender<RuntimeSignal>,
    ui_rx: mpsc::UnboundedReceiver<RuntimeSignal>,
    waker: Arc<CoalescedWaker>,
    show_twitch_join_part: Arc<AtomicBool>,
    visible_wake_filter: Arc<StdRwLock<VisibleWakeFilter>>,
    active_main_view: ActiveMainView,
    active_modal_channels: Vec<(Platform, String)>,
    active_has_global_chat_modal: bool,
    pub last_poll_visual_dirty: bool,
    requested_author_cosmetics: HashMap<Platform, HashMap<Box<str>, Option<Instant>>>,
    requested_author_avatars: HashMap<Platform, HashMap<Box<str>, Option<Instant>>>,
    requested_mention_lookups: HashMap<(Platform, String), Option<Instant>>,
    loaded_emote_channels: HashSet<(Platform, String)>,
    twitch_helix_loaded_channels: HashSet<String>,
    channel_cosmetics_sem: Arc<Semaphore>,
    last_synced_watched_ids: RefCell<Option<HashSet<String>>>,
    watched_sync_dispatch_count: Cell<u64>,

    // Ephemeral UI bridge state
    next_row_key: u64,
    pub pending_callbacks: VecDeque<UiRuntimeCallback>,
    pub toast_notice: Option<ToastNotice>,
    pub pending_device_code: Option<DeviceCodePrompt>,
    pub window_focused: bool,
    pub frame_no: u64,
    pub theme_dirty: bool,
    pub network_enabled: bool,
}

#[derive(Debug, Clone)]
pub struct AuthorEntry {
    pub platform: Platform,
    pub user_id: String,
    pub username: Option<String>,
    pub display_name: String,
    pub color: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorAppearance {
    pub user_id: Option<String>,
    pub username: Option<String>,
    pub display_name: String,
    pub color: Option<String>,
    pub avatar_url: Option<String>,
}

pub fn channel_buffer_key(platform: Platform, channel_slug: &str) -> String {
    format!(
        "{}:{}",
        platform.as_str(),
        platform.normalize_channel_id(channel_slug)
    )
}

impl AppRuntime {
    /// Initializes the complete desktop runtime.
    /// Pass `enable_network_services = false` in unit/integration tests that do not need live
    /// sockets or upstream connections.
    pub fn new(
        config: AppConfig,
        enable_network_services: bool,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        crate::alloc::init_allocator();
        crate::ensure_rustls_crypto_provider();

        let tokio_rt = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                .max_blocking_threads(4)
                .enable_all()
                .thread_name("twirchat-rt")
                .build()?,
        );

        let db = Database::open(&config.db_path)?;
        let client_secret = db.get_or_create_client_secret().ok();

        let account_store = AccountStore::new(db.clone());
        let settings_store = SettingsStore::new(db.clone());
        let channel_store = ChannelStore::new(db.clone());
        let watched_store = WatchedChannelStore::new(db.clone());
        let alias_store = UserAliasStore::new(db.clone());
        let notes_store = UserNotesStore::new(db.clone());
        let badge_store = TwitchBadgeCatalogStore::new(db.clone());
        let message_store = MessageStore::new(db.clone());

        let prefs = settings_store.load_all()?;
        let resolved_theme = resolve_theme_from_settings(&prefs.app_settings);
        let (_font_set, chat_font_kind) = build_font_set(
            &prefs.app_settings.font_family,
            &prefs.app_settings.chat_font_family,
        );

        let accounts = account_store.find_all().unwrap_or_default();
        let active_accounts: HashMap<Platform, Account> = account_store
            .find_all_active()
            .unwrap_or_default()
            .into_iter()
            .map(|a| (a.platform, a))
            .collect();
        let saved_home_channels = channel_store.find_all().unwrap_or_default();
        let mut watched_channels = watched_store.find_all().unwrap_or_default();
        if let Ok(plugin_watched) = watched_store.find_all_plugin_channels() {
            watched_channels.extend(plugin_watched);
        }
        let mut user_aliases: HashMap<Platform, HashMap<String, String>> = HashMap::new();
        for a in alias_store.find_all().unwrap_or_default() {
            user_aliases
                .entry(a.platform)
                .or_default()
                .insert(a.platform_user_id, a.alias);
        }

        let retention = HistoryRetention {
            max_messages: prefs.chat_logging.max_messages.max(100),
            max_age_days: prefs.chat_logging.max_age_days,
        };
        let batch_writer = MessageBatchWriter::with_db_path(
            message_store.clone(),
            config.db_path.clone(),
            retention,
        );
        let file_logger = ChatFileLogger::new();

        // Ensure Home layout and all persisted open tab layouts exist.
        let mut tab_layouts = HashMap::new();
        let home_layout = settings_store
            .load_tab_layout(HOME_TAB_ID)
            .unwrap_or_else(|_| {
                WatchedChannelsLayout::default_for_tab(
                    HOME_TAB_ID,
                    false,
                    Utc::now().timestamp_millis(),
                )
            });
        tab_layouts.insert(HOME_TAB_ID.to_string(), home_layout);

        let mut open_tab_ids = prefs.chat_tabs.open_ids.clone();
        if open_tab_ids.is_empty() && !prefs.tab_channel_ids.is_empty() {
            open_tab_ids = prefs.tab_channel_ids.clone();
        }
        for tab_id in &open_tab_ids {
            if tab_id == HOME_TAB_ID {
                continue;
            }
            if let Ok(layout) = settings_store.load_tab_layout(tab_id) {
                tab_layouts.insert(tab_id.clone(), layout);
            }
        }
        // Also ensure every watched channel has a layout ready when opened.
        for wc in &watched_channels {
            if !tab_layouts.contains_key(&wc.id)
                && let Ok(layout) = settings_store.load_tab_layout(&wc.id)
            {
                tab_layouts.insert(wc.id.clone(), layout);
            }
        }

        let cosmetics = CosmeticsRegistry::new(prefs.emote_preferences.clone());
        let seventv_client = SevenTvClient::new(config.endpoints.seventv_api_url.clone());
        let emote_providers = EmoteProvidersClient::new(
            config.endpoints.bttv_api_url.clone(),
            config.endpoints.ffz_api_url.clone(),
            config.endpoints.twitch_helix_url.clone(),
            config.endpoints.backend_url.clone(),
            client_secret.clone(),
            Some(badge_store.clone()),
        );
        let avatar_resolver = AvatarResolver::new(
            config.endpoints.backend_url.clone(),
            config.endpoints.twitch_helix_url.clone(),
            config.endpoints.kick_api_url.clone(),
            client_secret,
        );
        let image_cache = ImageCache::new(config.image_cache_dir.clone());
        let paint_cache = PaintCache::default();
        let icon_cache = IconCache::default();

        let rules_engine = CompiledRulesEngine::compile(&prefs.chat_rules, &accounts)
            .or_else(|_| CompiledRulesEngine::compile(&Default::default(), &accounts))?;
        let similarity =
            MessageSimilarityClassifier::new(prefs.message_similarity.clone(), &accounts);

        let show_twitch_join_part =
            Arc::new(AtomicBool::new(prefs.app_settings.show_twitch_join_part));
        let backend = BackendClient::new(&config, &db).ok();
        let coordinator = {
            let _guard = tokio_rt.enter();
            Arc::new(
                PlatformCoordinator::new(config.clone(), db.clone(), backend.clone())?
                    .with_show_twitch_join_part(Arc::clone(&show_twitch_join_part))
                    .with_preload_history(prefs.chat_logging.twitch_history_enabled),
            )
        };
        let twitch_client_id = coordinator.twitch_client_id_lock();

        let twitch_auth = coordinator.twitch_auth().or_else(|| {
            TwitchAuth::with_shared_client_id(&config, db.clone(), Arc::clone(&twitch_client_id))
                .ok()
        });
        let youtube_auth = coordinator
            .youtube_auth()
            .or_else(|| YouTubeAuth::new(&config, db.clone()).ok());
        let kick_auth = coordinator.kick_auth().or_else(|| {
            backend
                .as_ref()
                .and_then(|b| KickAuth::new(&config, db.clone(), b.clone()).ok())
        });
        let vkplay_auth = VkPlayAuth::new(&config, db.clone()).ok();

        let (ui_tx, ui_rx) = mpsc::unbounded_channel();
        let waker = Arc::new(CoalescedWaker::new());
        let mut image_cache = image_cache;
        image_cache.set_coalesced_waker((*waker).clone());

        let image_uploader = ImageUploaderClient::new();
        let translation_client = TranslationClient::new();
        let bot_client = BotIntegrationsClient::new();
        let notifications = Arc::new(NotificationDispatcher::new());

        let mut obs_profiles: Vec<ObsConnectionProfile> = settings_store
            .load_json_or_default(KEY_OBS_PROFILES)
            .unwrap_or_default();
        if obs_profiles.is_empty()
            && let Ok(Some(legacy_raw)) = db.get_encrypted_secret("obs-remote-connections")
        {
            #[derive(serde::Deserialize)]
            struct LegacyObsProfile {
                id: String,
                name: String,
                url: String,
                secret: Option<String>,
            }
            if let Ok(legacy_list) = serde_json::from_str::<Vec<LegacyObsProfile>>(&legacy_raw)
                && !legacy_list.is_empty()
            {
                for item in legacy_list {
                    let has_password = item.secret.as_deref().is_some_and(|s| !s.trim().is_empty());
                    if let Some(secret) = item.secret.as_deref().filter(|s| !s.trim().is_empty()) {
                        let key = Self::obs_password_secret_name(&item.id);
                        let _ = db.set_encrypted_secret(&key, secret);
                    }
                    obs_profiles.push(ObsConnectionProfile {
                        id: item.id,
                        name: item.name,
                        url: item.url,
                        has_password,
                    });
                }
                let _ = settings_store.save_json(KEY_OBS_PROFILES, &obs_profiles);
            }
        }
        let saved_plugins: Vec<InstalledPluginRecord> = settings_store
            .load_json_or_default(KEY_INSTALLED_PLUGINS)
            .unwrap_or_default();
        let mut installed_plugins: Vec<InstalledPluginRecord> =
            scan_installed_plugins(&config.plugins_dir)
                .into_iter()
                .map(InstalledPluginRecord::from_scanned)
                .collect();
        let scanned_ids: HashSet<String> = installed_plugins.iter().map(|p| p.id.clone()).collect();
        for mut legacy in saved_plugins {
            if scanned_ids.contains(&legacy.id) {
                continue;
            }
            let src_path = std::path::PathBuf::from(&legacy.source);
            if src_path.join("manifest.json").is_file() {
                if legacy.status == "running" || legacy.status == "starting" {
                    legacy.status = "disabled".to_string();
                }
                installed_plugins.push(legacy);
            }
        }
        installed_plugins.sort_by(|a, b| a.id.cmp(&b.id));
        let mut donation_states = HashMap::new();
        for provider in DonationProvider::ALL {
            donation_states.insert(
                provider,
                DonationConnectionState {
                    share_with_viewers: load_donation_sharing(&db, provider),
                    ..Default::default()
                },
            );
        }
        let active_twitch_uid = active_accounts
            .get(&Platform::Twitch)
            .map(|a| a.platform_user_id.as_str());
        let twitch_points_session = twitch_auth.as_ref().and_then(|a| {
            a.load_points_session_for_user(active_twitch_uid)
                .ok()
                .flatten()
        });
        let twitch_web_session = twitch_auth.as_ref().and_then(|a| {
            a.load_web_session_for_user(active_twitch_uid)
                .ok()
                .flatten()
        });
        let twir_upload_connected = db
            .get_encrypted_secret(SECRET_TWIR_UPLOAD_TOKENS)
            .ok()
            .flatten()
            .or_else(|| {
                db.get_encrypted_secret(LEGACY_SECRET_TWIR_UPLOAD_TOKENS)
                    .ok()
                    .flatten()
            })
            .is_some();

        let plugin_channels_snapshot = Arc::new(StdRwLock::new(Self::build_plugin_channel_list(
            &active_accounts,
            &watched_channels,
        )));
        let (plugin_ev_tx, mut plugin_ev_rx) = mpsc::unbounded_channel();
        let channels_for_host = Arc::clone(&plugin_channels_snapshot);
        let tx_host_action = ui_tx.clone();
        let waker_host_action = Arc::clone(&waker);
        let plugin_host = Arc::new(PluginHost::new(
            plugin_ev_tx,
            Arc::new(move |_plugin_id, action| match action {
                PluginHostAction::GetChannels => {
                    let list = channels_for_host
                        .read()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    Ok(Some(list))
                }
                PluginHostAction::AddSystemMessage { channel, text } => {
                    Self::emit_signal_from_task(
                        &tx_host_action,
                        &waker_host_action,
                        RuntimeSignal::PluginAddSystemMessage { channel, text },
                    );
                    Ok(None)
                }
                PluginHostAction::SendMessage { channel, text } => {
                    Self::emit_signal_from_task(
                        &tx_host_action,
                        &waker_host_action,
                        RuntimeSignal::PluginSendMessage { channel, text },
                    );
                    Ok(None)
                }
            }),
        ));
        let tx_plug = ui_tx.clone();
        let waker_plug = Arc::clone(&waker);
        tokio_rt.spawn(async move {
            while let Some(ev) = plugin_ev_rx.recv().await {
                Self::emit_signal_from_task(&tx_plug, &waker_plug, RuntimeSignal::PluginEvent(ev));
            }
        });

        let updater = UpdateService::global();
        if enable_network_services {
            updater.configure_with_db(
                config.profile_dir.clone(),
                db.clone(),
                None,
                prefs.app_settings.auto_check_updates,
            );
            let flush_batch = batch_writer.flusher();
            let flush_logs = file_logger.flusher();
            updater.set_shutdown_hook(move || {
                flush_batch();
                flush_logs();
            });
        }
        let last_updater_revision = updater.revision();

        let (banner_targets_tx, _) = tokio::sync::watch::channel(BannerPollTargets::default());
        let mut runtime = Self {
            config,
            tokio_rt,
            db,
            account_store,
            settings_store,
            channel_store,
            watched_store,
            alias_store,
            notes_store,
            badge_store,
            message_store,
            batch_writer,
            file_logger,
            last_memory_trim_at: Instant::now(),
            prefs,
            preview_app_settings: None,
            resolved_theme,
            readable_color_cache: ReadableColorCache::default(),
            chat_font_kind,
            accounts,
            active_accounts,
            saved_home_channels,
            watched_channels,
            watched_channel_index: HashMap::new(),
            channel_to_tabs: HashMap::new(),
            user_aliases,
            alias_revision: 1,
            tab_layouts,
            tab_layout_revision: 1,
            tab_bar_revision: 1,
            active_tab_id: HOME_TAB_ID.to_string(),
            tab_unread: HashMap::new(),
            tab_mentions: HashMap::new(),
            tab_history: vec![HOME_TAB_ID.to_string()],
            tab_history_pos: 0,
            channel_messages: HashMap::new(),
            channel_revisions: HashMap::new(),
            rules_revision: 1,
            channel_identities: HashMap::new(),
            author_channels: HashMap::new(),
            author_channels_order: VecDeque::new(),
            room_states: HashMap::new(),
            stream_statuses: HashMap::new(),
            connection_states: HashMap::new(),
            automod_held: Vec::new(),
            whispers: Vec::new(),
            pinned_messages: HashMap::new(),
            active_polls: HashMap::new(),
            active_predictions: HashMap::new(),
            requested_paint_layer_images: HashSet::new(),
            now_playing: HashMap::new(),
            bot_commands: HashMap::new(),
            recent_authors: HashMap::new(),
            resolved_avatars: HashMap::new(),
            resolved_avatars_order: VecDeque::new(),
            author_appearances: HashMap::new(),
            author_appearances_order: VecDeque::new(),
            cosmetics,
            seventv_client,
            seventv_events: None,
            emote_providers,
            avatar_resolver,
            image_cache,
            paint_cache,
            icon_cache,
            rules_engine,
            similarity,
            coordinator,
            twitch_client_id,
            backend,
            twitch_auth,
            youtube_auth,
            kick_auth,
            vkplay_auth,
            auth_server: None,
            overlay_server: None,
            obs_client: None,
            obs_snapshot: None,
            obs_profiles,
            obs_connected_profile_id: None,
            obs_connecting: false,
            obs_error: None,
            obs_metering_active: false,
            obs_metering_atomic: Arc::new(AtomicBool::new(false)),
            obs_meters: HashMap::new(),
            obs_program_frame: None,
            obs_preview_frame: None,
            obs_scene_thumbs: HashMap::new(),
            obs_last_screenshot_poll: None,
            stream_info_cache: HashMap::new(),
            stream_categories: HashMap::new(),
            donation_states,
            donation_handles: HashMap::new(),
            donation_feed: Vec::new(),
            recent_donation_keys: HashSet::new(),
            recent_donation_keys_order: VecDeque::new(),
            twitch_points_session,
            twitch_web_session,
            twir_upload_connected,
            installed_plugins,
            plugin_registrations: HashMap::new(),
            plugin_install_in_flight: false,
            plugin_updating_id: None,
            plugin_clear_input_nonce: 0,
            plugin_subscribed_events: 0,
            plugin_channels_snapshot,
            active_plugin_transports: HashMap::new(),
            plugin_conn_index: HashMap::new(),
            system_fonts: Vec::new(),
            system_fonts_loaded: false,
            pending_copy_text: None,
            pending_taskbar_flash: false,
            streaming_process_detected: false,
            twitch_auth_cancel_tx: None,
            banner_targets_tx,
            banner_shutdown_tx: None,
            banner_force_refresh_seq: Cell::new(0),
            image_uploader,
            preview_cache: ChatImagePreviewCache::new(),
            translation_client,
            bot_client,
            notifications,
            plugin_host: Some(plugin_host),
            eventsub_client: None,
            eventsub_account_id: None,
            eventsub_watched_channels: HashSet::new(),
            updater,
            last_updater_revision,
            ui_tx,
            ui_rx,
            waker,
            show_twitch_join_part,
            visible_wake_filter: Arc::new(StdRwLock::new(VisibleWakeFilter::default())),
            active_main_view: ActiveMainView::Chat,
            active_modal_channels: Vec::new(),
            active_has_global_chat_modal: false,
            last_poll_visual_dirty: false,
            requested_author_cosmetics: HashMap::new(),
            requested_author_avatars: HashMap::new(),
            requested_mention_lookups: HashMap::new(),
            loaded_emote_channels: HashSet::new(),
            twitch_helix_loaded_channels: HashSet::new(),
            channel_cosmetics_sem: Arc::new(Semaphore::new(4)),
            last_synced_watched_ids: RefCell::new(None),
            watched_sync_dispatch_count: Cell::new(0),
            next_row_key: 1,
            pending_callbacks: VecDeque::new(),
            toast_notice: None,
            pending_device_code: None,
            window_focused: true,
            frame_no: 0,
            theme_dirty: false,
            network_enabled: enable_network_services,
        };

        // Ensure open_ids includes watched channels if migrated from legacy tab_channel_ids.
        if runtime.prefs.chat_tabs.open_ids.is_empty() && !open_tab_ids.is_empty() {
            runtime.prefs.chat_tabs.open_ids = open_tab_ids;
        }
        runtime.rebuild_tab_channel_index();

        // Seed resolved avatars & author appearances from stored accounts.
        runtime.seed_avatars_from_accounts();

        // Synchronously hydrate cached Twitch global & open channel badges from SQLite BEFORE
        // loading persisted messages or starting live adapters so frame 1 badges have artwork.
        runtime.hydrate_twitch_badges_from_store();

        // Load persisted SQLite messages into channel buffers immediately so chat has content on frame 1.
        runtime.load_persisted_messages_on_startup();

        if enable_network_services {
            runtime.start_background_services();
        }

        Ok(runtime)
    }

    pub fn effective_app_settings(&self) -> &AppSettings {
        self.preview_app_settings
            .as_ref()
            .unwrap_or(&self.prefs.app_settings)
    }

    pub fn sync_show_twitch_join_part_flag(&self) {
        self.show_twitch_join_part.store(
            self.effective_app_settings().show_twitch_join_part,
            Ordering::Relaxed,
        );
    }

    pub fn user_alias(&self, platform: Platform, user_id: &str) -> Option<&str> {
        self.user_aliases
            .get(&platform)
            .and_then(|map| map.get(user_id))
            .map(String::as_str)
    }

    pub fn visible_wake_filter(&self) -> Arc<StdRwLock<VisibleWakeFilter>> {
        Arc::clone(&self.visible_wake_filter)
    }

    pub fn enqueue_signal(&self, signal: RuntimeSignal) {
        let _ = self.ui_tx.send(signal);
    }

    pub fn set_obs_metering_active(&mut self, active: bool) {
        if self.obs_metering_active == active {
            return;
        }
        self.obs_metering_active = active;
        self.obs_metering_atomic.store(active, Ordering::Relaxed);
        if let Some(client) = &self.obs_client {
            let _ = client.set_metering(active);
        }
        if !active {
            self.obs_meters.clear();
        }
    }

    pub fn sync_visible_wake_context(
        &mut self,
        main_view: ActiveMainView,
        modal_channels: Vec<(Platform, String)>,
        has_global_chat_modal: bool,
    ) {
        if self.active_main_view == main_view
            && self.active_modal_channels == modal_channels
            && self.active_has_global_chat_modal == has_global_chat_modal
        {
            return;
        }
        self.active_main_view = main_view;
        self.active_modal_channels = modal_channels;
        self.active_has_global_chat_modal = has_global_chat_modal;
        self.refresh_visible_wake_filter();
    }

    pub fn rebuild_tab_channel_index(&mut self) {
        self.watched_channel_index.clear();
        for (idx, wc) in self.watched_channels.iter().enumerate() {
            self.watched_channel_index.insert(wc.id.clone(), idx);
        }

        self.channel_to_tabs.clear();
        let open_tabs = self.all_open_tab_ids();
        let home_channels = self.collect_home_channel_keys();
        for tab_id in &open_tabs {
            if tab_id == HOME_TAB_ID {
                for &(platform, ref norm) in &home_channels {
                    let list = self
                        .channel_to_tabs
                        .entry(platform)
                        .or_default()
                        .entry(norm.clone())
                        .or_default();
                    if !list.iter().any(|t| t == tab_id) {
                        list.push(tab_id.clone());
                    }
                }
                if let Some(layout) = self.tab_layouts.get(tab_id) {
                    for wid in layout.active_watched_channel_ids() {
                        if let Some(wc) = self.watched_channel_by_id(&wid) {
                            let norm = wc.platform.normalize_channel_id(&wc.buffer_channel_id());
                            let list = self
                                .channel_to_tabs
                                .entry(wc.platform)
                                .or_default()
                                .entry(norm)
                                .or_default();
                            if !list.iter().any(|t| t == tab_id) {
                                list.push(tab_id.clone());
                            }
                        }
                    }
                }
                continue;
            }

            let watched_ids: Vec<String> = self
                .tab_layouts
                .get(tab_id)
                .map(|l| l.active_watched_channel_ids())
                .unwrap_or_else(|| vec![tab_id.clone()]);
            for wid in watched_ids {
                if let Some(wc) = self.watched_channel_by_id(&wid) {
                    let norm = wc.platform.normalize_channel_id(&wc.buffer_channel_id());
                    let list = self
                        .channel_to_tabs
                        .entry(wc.platform)
                        .or_default()
                        .entry(norm)
                        .or_default();
                    if !list.iter().any(|t| t == tab_id) {
                        list.push(tab_id.clone());
                    }
                }
            }
        }

        self.tab_layout_revision = self.tab_layout_revision.wrapping_add(1);
        self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
        self.refresh_visible_wake_filter();
    }

    fn collect_home_channel_keys(&self) -> Vec<(Platform, String)> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for (&platform, slugs) in &self.saved_home_channels {
            for slug in slugs {
                let norm = platform.normalize_channel_id(slug);
                if !norm.is_empty() && seen.insert((platform, norm.clone())) {
                    out.push((platform, norm));
                }
            }
        }
        for (&platform, acc) in &self.active_accounts {
            let norm = platform.normalize_channel_id(&acc.username);
            if !norm.is_empty() && seen.insert((platform, norm.clone())) {
                out.push((platform, norm));
            }
        }
        for wid in &self.prefs.home_plugin_channels {
            if let Some(wc) = self.watched_channel_by_id(wid)
                && wc.is_plugin_transport()
            {
                let norm = wc.buffer_channel_id().into_owned();
                if !norm.is_empty() && seen.insert((Platform::Plugin, norm.clone())) {
                    out.push((Platform::Plugin, norm));
                }
            }
        }
        out
    }

    fn refresh_visible_wake_filter(&self) {
        let mut visible_channels = HashSet::new();
        if self.active_main_view == ActiveMainView::Chat {
            let active_tab = self.active_tab_id.as_str();
            if let Some(layout) = self.tab_layouts.get(active_tab) {
                for panel in layout.collect_panels() {
                    match panel.content {
                        PanelContent::Main => {
                            for key in self.collect_home_channel_keys() {
                                visible_channels.insert(key);
                            }
                        }
                        PanelContent::Watched { channel_id, .. } => {
                            if let Some(wc) = self.watched_channel_by_id(channel_id) {
                                let norm =
                                    wc.platform.normalize_channel_id(&wc.buffer_channel_id());
                                visible_channels.insert((wc.platform, norm));
                            }
                        }
                        PanelContent::Feed { sources } => {
                            for src in sources {
                                if let Some(wc) = self.watched_channel_by_id(&src.channel_id) {
                                    let norm =
                                        wc.platform.normalize_channel_id(&wc.buffer_channel_id());
                                    visible_channels.insert((wc.platform, norm));
                                }
                            }
                        }
                        PanelContent::Empty => {}
                    }
                }
            } else if active_tab == HOME_TAB_ID {
                for key in self.collect_home_channel_keys() {
                    visible_channels.insert(key);
                }
            } else if let Some(wc) = self.watched_channel_by_id(active_tab) {
                let norm = wc.platform.normalize_channel_id(&wc.buffer_channel_id());
                visible_channels.insert((wc.platform, norm));
            }
        }
        for (platform, ch) in &self.active_modal_channels {
            let norm = platform.normalize_channel_id(ch);
            if !norm.is_empty() {
                visible_channels.insert((*platform, norm));
            }
        }

        let unread_lit_tabs: HashSet<String> = self
            .tab_unread
            .iter()
            .filter(|(_, count)| **count > 0)
            .map(|(tid, _)| tid.clone())
            .collect();

        let mut flat_channel_to_tabs: HashMap<(Platform, String), Vec<String>> = HashMap::new();
        for (&platform, per_chan) in &self.channel_to_tabs {
            for (norm_ch, tabs) in per_chan {
                flat_channel_to_tabs.insert((platform, norm_ch.clone()), tabs.clone());
            }
        }

        let mut mention_keywords: Vec<String> = Vec::new();
        let mut push_kw = |raw: &str| {
            let kw = raw.trim().to_lowercase();
            if !kw.is_empty() && !mention_keywords.contains(&kw) {
                mention_keywords.push(kw);
            }
        };
        for acc in &self.accounts {
            push_kw(&acc.username);
            push_kw(&acc.display_name);
        }
        let mut has_complex_mention_rules = false;
        for rule in &self.prefs.chat_rules.highlights {
            if !rule.enabled || !(rule.mentions || rule.sound || rule.flash) {
                continue;
            }
            if rule.regex || rule.target != HighlightTarget::Message {
                has_complex_mention_rules = true;
            } else {
                push_kw(&rule.pattern);
            }
        }

        if let Ok(mut guard) = self.visible_wake_filter.write() {
            guard.main_view = self.active_main_view;
            guard.visible_channels = visible_channels;
            guard.unread_lit_tabs = unread_lit_tabs;
            guard.channel_to_tabs = flat_channel_to_tabs;
            guard.mention_keywords = mention_keywords;
            guard.has_global_chat_modal = self.active_has_global_chat_modal;
            guard.has_complex_mention_rules = has_complex_mention_rules;
        }
        self.sync_banner_poller_targets();
    }

    fn is_buffer_key_visible(&self, buffer_key: &str) -> bool {
        if buffer_key == HOME_TAB_ID {
            return self.active_has_global_chat_modal
                || (self.active_main_view == ActiveMainView::Chat
                    && self.tab_layouts.get(&self.active_tab_id).is_some_and(|l| {
                        l.collect_panels()
                            .iter()
                            .any(|p| matches!(p.content, PanelContent::Main))
                    }));
        }
        if let Some((plat_str, norm_ch)) = buffer_key.split_once(':')
            && let Ok(platform) = plat_str.parse::<Platform>()
        {
            return self.is_channel_currently_visible(platform, norm_ch);
        }
        false
    }

    fn is_channel_currently_visible(&self, platform: Platform, norm_channel: &str) -> bool {
        self.visible_wake_filter
            .read()
            .ok()
            .is_none_or(|f| f.is_channel_visible(platform, norm_channel))
    }

    pub fn current_twitch_client_id(&self) -> Option<String> {
        self.twitch_client_id
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }

    /// Returns the exact channel slug that `Мои каналы` (`HOME_TAB_ID`) connects to and sends to
    /// for `platform`: the active authenticated account's own channel first, falling back to
    /// `saved_home_channels` only when no active account exists for that platform.
    pub fn home_target_channel_for_platform(&self, platform: Platform) -> Option<String> {
        self.active_accounts
            .get(&platform)
            .filter(|a| !a.username.trim().is_empty())
            .map(|a| a.username.clone())
            .or_else(|| {
                self.saved_home_channels
                    .get(&platform)
                    .and_then(|v| v.first().cloned())
            })
    }

    /// Ordered, deduplicated Home (`My channels`) channels matching GPUIX `displayedChannels`:
    /// active authenticated account's own channel per platform first, falling back to
    /// `saved_home_channels` when no active account exists for that platform.
    /// Returns `(platform, display_name, normalized_login)`.
    pub fn home_header_channels(&self) -> Vec<(Platform, String, String)> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for platform in Platform::ALL {
            if let Some(acc) = self
                .active_accounts
                .get(&platform)
                .filter(|a| !a.username.trim().is_empty())
            {
                let norm = platform.normalize_channel_id(&acc.username);
                let display = if !acc.display_name.trim().is_empty() {
                    acc.display_name.trim().to_string()
                } else {
                    acc.username.trim().to_string()
                };
                if !norm.is_empty() && seen.insert((platform, norm.clone())) {
                    out.push((platform, display, norm));
                }
            } else if let Some(slug) = self
                .saved_home_channels
                .get(&platform)
                .and_then(|slugs| slugs.first())
                .filter(|s| !s.trim().is_empty())
            {
                let norm = platform.normalize_channel_id(slug);
                if !norm.is_empty() && seen.insert((platform, norm.clone())) {
                    out.push((platform, slug.trim().to_string(), norm));
                }
            }
        }
        for wc in self.home_plugin_channels() {
            let norm = wc.buffer_channel_id().into_owned();
            if norm.is_empty() || !seen.insert((Platform::Plugin, norm.clone())) {
                continue;
            }
            let base = if wc.display_name.trim().is_empty() {
                wc.channel_slug.trim()
            } else {
                wc.display_name.trim()
            };
            let display = match wc.transport_name.as_deref().map(str::trim) {
                Some(tname) if !tname.is_empty() => format!("{base} ({tname})"),
                _ => base.to_string(),
            };
            out.push((Platform::Plugin, display, norm));
        }
        out
    }

    /// Resolves the active Twitch channel `(normalized_slug, optional_broadcaster_id)` for Home
    /// (`My channels`), matching GPUIX `ChatView.tsx`.
    pub fn home_twitch_channel(&self) -> Option<(String, Option<String>)> {
        if let Some(acc) = self
            .active_accounts
            .get(&Platform::Twitch)
            .filter(|a| !a.username.trim().is_empty())
        {
            let norm = Platform::Twitch.normalize_channel_id(&acc.username);
            let bid = (!acc.platform_user_id.trim().is_empty())
                .then(|| acc.platform_user_id.trim().to_string());
            return Some((norm, bid));
        }
        self.saved_home_channels
            .get(&Platform::Twitch)
            .and_then(|v| v.first())
            .filter(|s| !s.trim().is_empty())
            .map(|slug| (Platform::Twitch.normalize_channel_id(slug), None))
    }

    /// Computes the pinned-message and Twir Now-Playing polling targets for the currently visible
    /// panes in the active tab.
    pub fn collect_banner_poll_targets(&self) -> BannerPollTargets {
        let mut pinned_twitch = Vec::new();
        let mut seen_pinned = HashSet::new();
        let mut now_playing = Vec::new();
        let mut seen_np = HashSet::new();

        if self.active_main_view != ActiveMainView::Chat {
            return BannerPollTargets {
                pinned_twitch,
                now_playing,
                force_refresh_seq: self.banner_force_refresh_seq.get(),
            };
        }

        let np_enabled = self.prefs.app_settings.twir_now_playing_enabled;
        let panels: Vec<PanelContent> =
            if let Some(layout) = self.tab_layouts.get(&self.active_tab_id) {
                layout
                    .collect_panels()
                    .into_iter()
                    .map(|p| p.content.clone())
                    .collect()
            } else if self.active_tab_id == HOME_TAB_ID {
                vec![PanelContent::Main]
            } else if self.watched_channel_by_id(&self.active_tab_id).is_some() {
                vec![PanelContent::Watched {
                    channel_id: self.active_tab_id.clone(),
                    account_id: None,
                }]
            } else {
                Vec::new()
            };

        for content in panels {
            match content {
                PanelContent::Main => {
                    if let Some((slug, bid)) = self.home_twitch_channel() {
                        let key = channel_buffer_key(Platform::Twitch, &slug);
                        if seen_pinned.insert(key.clone()) {
                            pinned_twitch.push(PinnedPollTarget {
                                channel_key: key,
                                channel_slug: slug,
                                broadcaster_id: bid,
                            });
                        }
                    }
                    if np_enabled && seen_np.insert(HOME_TAB_ID.to_string()) {
                        let candidates = self.collect_home_twir_candidates();
                        if !candidates.is_empty() {
                            now_playing.push(NowPlayingPollTarget {
                                target_key: HOME_TAB_ID.to_string(),
                                candidates,
                            });
                        }
                    }
                }
                PanelContent::Watched { channel_id, .. } => {
                    let Some(wc) = self.watched_channel_by_id(&channel_id) else {
                        continue;
                    };
                    let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
                    if norm.is_empty() {
                        continue;
                    }
                    let buf_key = channel_buffer_key(wc.platform, &norm);
                    let known_bid = self
                        .active_accounts
                        .get(&wc.platform)
                        .filter(|a| {
                            wc.platform.normalize_channel_id(&a.username) == norm
                                && !a.platform_user_id.trim().is_empty()
                        })
                        .map(|a| a.platform_user_id.trim().to_string());

                    if wc.platform == Platform::Twitch && seen_pinned.insert(buf_key.clone()) {
                        pinned_twitch.push(PinnedPollTarget {
                            channel_key: buf_key.clone(),
                            channel_slug: norm.clone(),
                            broadcaster_id: known_bid.clone(),
                        });
                    }
                    if np_enabled
                        && wc.platform != Platform::VkPlay
                        && seen_np.insert(buf_key.clone())
                    {
                        now_playing.push(NowPlayingPollTarget {
                            target_key: buf_key,
                            candidates: vec![TwirNowPlayingCandidate {
                                platform: wc.platform,
                                channel_slug: norm,
                                platform_channel_id: known_bid,
                            }],
                        });
                    }
                }
                PanelContent::Feed { .. } | PanelContent::Empty => {}
            }
        }

        BannerPollTargets {
            pinned_twitch,
            now_playing,
            force_refresh_seq: self.banner_force_refresh_seq.get(),
        }
    }

    fn collect_home_twir_candidates(&self) -> Vec<TwirNowPlayingCandidate> {
        let mut candidates = Vec::new();
        let mut seen_platforms = HashSet::new();
        // Match GPUIX `resolveTwirTargets`: Twitch prioritized first, then other non-VKPlay platforms.
        let ordered_platforms = [Platform::Twitch, Platform::Kick, Platform::YouTube];
        for platform in ordered_platforms {
            if let Some(acc) = self.active_accounts.get(&platform)
                && (!acc.platform_user_id.trim().is_empty() || !acc.username.trim().is_empty())
            {
                seen_platforms.insert(platform);
                candidates.push(TwirNowPlayingCandidate {
                    platform,
                    channel_slug: platform.normalize_channel_id(&acc.username),
                    platform_channel_id: (!acc.platform_user_id.trim().is_empty())
                        .then(|| acc.platform_user_id.trim().to_string()),
                });
            }
        }
        for platform in ordered_platforms {
            if seen_platforms.contains(&platform) {
                continue;
            }
            if let Some(slug) = self
                .saved_home_channels
                .get(&platform)
                .and_then(|v| v.first())
                .filter(|s| !s.trim().is_empty())
            {
                candidates.push(TwirNowPlayingCandidate {
                    platform,
                    channel_slug: platform.normalize_channel_id(slug),
                    platform_channel_id: None,
                });
            }
        }
        candidates
    }

    fn sync_banner_poller_targets(&self) {
        let next = self.collect_banner_poll_targets();
        let _ = self.banner_targets_tx.send_if_modified(|current| {
            if *current == next {
                false
            } else {
                *current = next;
                true
            }
        });
    }

    /// Forces an immediate refresh of visible pinned chat messages (e.g. after Pin/Unpin action).
    pub fn refresh_pinned_messages_now(&self) {
        self.banner_force_refresh_seq
            .set(self.banner_force_refresh_seq.get().wrapping_add(1));
        self.sync_banner_poller_targets();
    }

    /// Updates `StatusPoller` targets from active accounts, saved home channels, and watched
    /// channels, and triggers an immediate poll when networking is enabled.
    pub fn sync_status_targets(&self) {
        if !self.network_enabled {
            return;
        }
        let coord = Arc::clone(&self.coordinator);
        let targets = self.collect_status_targets();
        self.tokio_rt.spawn(async move {
            coord.set_status_targets(targets.clone()).await;
            if !targets.is_empty() {
                coord.poll_statuses_now(&targets).await;
            }
        });
    }

    fn seed_avatars_from_accounts(&mut self) {
        let accounts = self.accounts.clone();
        for acc in accounts {
            if let Some(url) = acc.avatar_url.as_deref().filter(|s| !s.trim().is_empty())
                && !acc.platform_user_id.is_empty()
            {
                self.remember_resolved_avatar(acc.platform, &acc.platform_user_id, url);
            }
            self.record_author_appearance(
                acc.platform,
                (!acc.platform_user_id.is_empty()).then_some(acc.platform_user_id.as_str()),
                (!acc.username.is_empty()).then_some(acc.username.as_str()),
                &acc.display_name,
                None,
                acc.avatar_url.as_deref(),
            );
        }
    }

    fn hydrate_twitch_badges_from_store(&self) {
        if let Ok(Some((raw, _))) = self.badge_store.read_raw(GLOBAL_TWITCH_BADGE_SCOPE)
            && let Ok(map) = parse_twitch_badges_bytes(raw.as_bytes())
            && !map.is_empty()
        {
            self.coordinator.badges().set_global_badges(map);
        }

        let mut seen = HashSet::new();
        for wid in self.open_watched_channel_ids() {
            if let Some(wc) = self.watched_channel_by_id(&wid)
                && wc.platform == Platform::Twitch
            {
                let norm = Platform::Twitch.normalize_channel_id(&wc.channel_slug);
                if !norm.is_empty() && seen.insert(norm.clone()) {
                    let scope = format!("channel:{norm}");
                    if let Ok(Some((raw, _))) = self.badge_store.read_raw(&scope)
                        && let Ok(map) = parse_twitch_badges_bytes(raw.as_bytes())
                        && !map.is_empty()
                    {
                        self.coordinator.badges().set_channel_badges(&norm, map);
                    }
                }
            }
        }
        if let Some(slugs) = self.saved_home_channels.get(&Platform::Twitch) {
            for slug in slugs {
                let norm = Platform::Twitch.normalize_channel_id(slug);
                if !norm.is_empty() && seen.insert(norm.clone()) {
                    let scope = format!("channel:{norm}");
                    if let Ok(Some((raw, _))) = self.badge_store.read_raw(&scope)
                        && let Ok(map) = parse_twitch_badges_bytes(raw.as_bytes())
                        && !map.is_empty()
                    {
                        self.coordinator.badges().set_channel_badges(&norm, map);
                    }
                }
            }
        }
        if let Some(acc) = self.active_accounts.get(&Platform::Twitch) {
            let norm = Platform::Twitch.normalize_channel_id(&acc.username);
            if !norm.is_empty() && seen.insert(norm.clone()) {
                let scope = format!("channel:{norm}");
                if let Ok(Some((raw, _))) = self.badge_store.read_raw(&scope)
                    && let Ok(map) = parse_twitch_badges_bytes(raw.as_bytes())
                    && !map.is_empty()
                {
                    self.coordinator.badges().set_channel_badges(&norm, map);
                }
            }
        }
    }

    fn maybe_discover_twitch_client_id(&self) {
        if !self.network_enabled || self.current_twitch_client_id().is_some() {
            return;
        }
        let Some(auth) = self.twitch_auth.clone() else {
            return;
        };
        let mut candidate_token: Option<String> = None;
        if let Some(acc) = self.active_accounts.get(&Platform::Twitch)
            && let Ok(Some(tok)) = self.account_store.get_tokens(&acc.id)
            && !tok.access_token.trim().is_empty()
        {
            candidate_token = Some(tok.access_token);
        }
        if candidate_token.is_none() {
            for acc in &self.accounts {
                if acc.platform == Platform::Twitch
                    && let Ok(Some(tok)) = self.account_store.get_tokens(&acc.id)
                    && !tok.access_token.trim().is_empty()
                {
                    candidate_token = Some(tok.access_token);
                    break;
                }
            }
        }
        let Some(access_token) = candidate_token else {
            return;
        };
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            if let Ok(validation) = auth.validate_token(&access_token).await
                && !validation.client_id.trim().is_empty()
            {
                Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::TwitchClientIdDiscovered(validation.client_id),
                );
            }
        });
    }

    pub fn set_waker(&self, waker: Waker) {
        self.updater.set_waker(waker.clone());
        self.waker.set(waker);
    }

    pub fn set_updater(&mut self, updater: UpdateService) {
        if let Some(waker) = self.clone_waker() {
            updater.set_waker(waker);
        }
        self.last_updater_revision = updater.revision();
        self.updater = updater;
    }

    fn sync_updater_auto_check(&self) {
        if self.network_enabled {
            self.updater
                .set_auto_check_enabled(self.prefs.app_settings.auto_check_updates);
        }
    }

    pub fn clone_waker(&self) -> Option<Waker> {
        self.waker.clone_waker()
    }

    fn wake_ui(&self) {
        self.waker.wake();
    }

    fn emit_signal_from_task(
        tx: &mpsc::UnboundedSender<RuntimeSignal>,
        waker: &Arc<CoalescedWaker>,
        signal: RuntimeSignal,
    ) {
        let _ = tx.send(signal);
        waker.wake();
    }

    pub fn buffer_revision(&self, buffer_key: &str) -> u64 {
        self.channel_revisions.get(buffer_key).copied().unwrap_or(0)
    }

    fn bump_buffer_revision(&mut self, buffer_key: &str) {
        let rev = self
            .channel_revisions
            .entry(buffer_key.to_string())
            .or_insert(0);
        *rev = rev.wrapping_add(1);
    }

    fn open_watched_channel_ids(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut ordered = Vec::new();
        let mut collect_tab = |tab_id: &str| {
            if let Some(layout) = self.tab_layouts.get(tab_id) {
                for wid in layout.active_watched_channel_ids() {
                    if seen.insert(wid.clone()) {
                        ordered.push(wid);
                    }
                }
            } else if tab_id != HOME_TAB_ID
                && self.watched_channels.iter().any(|w| w.id == tab_id)
                && seen.insert(tab_id.to_string())
            {
                ordered.push(tab_id.to_string());
            }
        };

        // Prioritize the currently active tab's channels first!
        collect_tab(&self.active_tab_id);
        for tab_id in self.all_open_tab_ids() {
            if tab_id != self.active_tab_id {
                collect_tab(&tab_id);
            }
        }
        if self
            .tab_layouts
            .get(HOME_TAB_ID)
            .is_none_or(WatchedChannelsLayout::contains_main_panel)
        {
            for wid in &self.prefs.home_plugin_channels {
                if self
                    .watched_channel_by_id(wid)
                    .is_some_and(WatchedChannel::is_plugin_transport)
                    && seen.insert(wid.clone())
                {
                    ordered.push(wid.clone());
                }
            }
        }
        ordered
    }

    fn lazy_load_persisted_for_tab(&mut self, tab_id: &str) {
        let mut wids = Vec::new();
        if let Some(layout) = self.tab_layouts.get(tab_id) {
            wids.extend(layout.active_watched_channel_ids());
        } else if tab_id != HOME_TAB_ID {
            wids.push(tab_id.to_string());
        }
        for wid in wids {
            let Some(wc) = self.watched_channel_by_id(&wid).cloned() else {
                continue;
            };
            let buf_channel = wc.buffer_channel_id();
            let buf_key = channel_buffer_key(wc.platform, &buf_channel);
            if !self.channel_messages.contains_key(&buf_key) && !wc.is_plugin_transport() {
                let query = ChatHistoryQuery {
                    platform: Some(wc.platform),
                    channel_id: Some(buf_channel.into_owned()),
                    limit: Some(WATCHED_BUFFER_CAPACITY),
                    ..ChatHistoryQuery::default()
                };
                if let Ok(page) = self.message_store.search(&query, false) {
                    for msg in page.messages {
                        self.ingest_message(msg, false);
                    }
                }
            }
            if self.network_enabled && !wc.is_plugin_transport() {
                self.load_channel_cosmetics(wc.platform, &wc.channel_slug);
            }
        }
    }

    fn load_persisted_messages_on_startup(&mut self) {
        // 1. Load persisted messages ONLY for watched channels referenced by currently open tabs
        //    (skip closed saved watched_channels to avoid hidden-tab startup storm).
        let open_wids = self.open_watched_channel_ids();
        let watched_to_load: Vec<WatchedChannel> = open_wids
            .iter()
            .filter_map(|id| self.watched_channel_by_id(id).cloned())
            .collect();
        for wc in &watched_to_load {
            let query = ChatHistoryQuery {
                platform: Some(wc.platform),
                channel_id: Some(wc.buffer_channel_id().into_owned()),
                limit: Some(WATCHED_BUFFER_CAPACITY),
                ..ChatHistoryQuery::default()
            };
            if let Ok(page) = self.message_store.search(&query, false) {
                for msg in page.messages {
                    self.ingest_message(msg, false);
                }
            }
        }

        // 2. Load persisted Home messages ONLY for saved home channels and active account channels
        //    so closed watched channels are never loaded or materialized on startup.
        let mut home_targets: Vec<(Platform, String)> = Vec::new();
        let mut seen_home: HashSet<(Platform, String)> = HashSet::new();
        for (&platform, slugs) in &self.saved_home_channels {
            for slug in slugs {
                let norm = platform.normalize_channel_id(slug);
                if !norm.is_empty() && seen_home.insert((platform, norm.clone())) {
                    home_targets.push((platform, norm));
                }
            }
        }
        for (&platform, acc) in &self.active_accounts {
            let norm = platform.normalize_channel_id(&acc.username);
            if !norm.is_empty() && seen_home.insert((platform, norm.clone())) {
                home_targets.push((platform, norm));
            }
        }
        if !home_targets.is_empty() {
            let per_channel_limit = (HOME_BUFFER_CAPACITY.min(200) / home_targets.len()).max(25);
            for (platform, channel_id) in home_targets {
                let home_query = ChatHistoryQuery {
                    platform: Some(platform),
                    channel_id: Some(channel_id),
                    limit: Some(per_channel_limit),
                    ..ChatHistoryQuery::default()
                };
                if let Ok(page) = self.message_store.search(&home_query, false) {
                    for msg in page.messages {
                        self.ingest_message(msg, false);
                    }
                }
            }
        }

        let _ = self.db.shrink_memory();
    }

    fn start_background_services(&mut self) {
        self.maybe_discover_twitch_client_id();

        let handle = self.tokio_rt.handle().clone();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);

        // 0. Start TwirChat backend WebSocket client (for YouTube anonymous relay, 7TV, donations)
        //    and forward incoming `shared_donation` relay messages to the UI thread.
        if let Some(backend) = self.backend.clone() {
            let mut backend_rx = backend.subscribe_messages();
            let tx_backend = tx.clone();
            let waker_backend = Arc::clone(&waker);
            handle.spawn(async move {
                loop {
                    match backend_rx.recv().await {
                        Ok(BackendToDesktopMessage::SharedDonation { channel, donation }) => {
                            if let Some(entry) = DonationChatEntry::from_wire_value(&donation) {
                                Self::emit_signal_from_task(
                                    &tx_backend,
                                    &waker_backend,
                                    RuntimeSignal::SharedDonationReceived { channel, entry },
                                );
                            }
                        }
                        Ok(_) => {}
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                            debug!(skipped, "backend WS receiver lagged");
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
            });
            handle.spawn(async move {
                backend.start_ws().await;
            });
        }

        // 1. Bridge PlatformCoordinator broadcast events -> UI channel + Waker, suppressing
        //    immediate UI wakeups for pure background-tab messages whose tabs are already unread.
        let mut platform_rx = self.coordinator.subscribe_events();
        let tx_plat = tx.clone();
        let waker_plat = Arc::clone(&waker);
        let wake_filter_plat = Arc::clone(&self.visible_wake_filter);
        handle.spawn(async move {
            let mut deferred_drain_deadline: Option<tokio::time::Instant> = None;
            loop {
                let drain_sleep = async {
                    match deferred_drain_deadline {
                        Some(deadline) => tokio::time::sleep_until(deadline).await,
                        None => std::future::pending::<()>().await,
                    }
                };
                tokio::select! {
                    _ = drain_sleep => {
                        deferred_drain_deadline = None;
                        waker_plat.wake();
                    }
                    recv = platform_rx.recv() => {
                        match recv {
                            Ok(ev) => {
                                let should_wake = match &ev {
                                    PlatformRuntimeEvent::ChatMessage(msg)
                                    | PlatformRuntimeEvent::Notice(msg) => wake_filter_plat
                                        .read()
                                        .ok()
                                        .is_none_or(|f| f.should_wake_for_chat_message(msg)),
                                    _ => true,
                                };
                                let _ = tx_plat.send(RuntimeSignal::PlatformEvent(ev));
                                if should_wake {
                                    deferred_drain_deadline = None;
                                    waker_plat.wake();
                                } else if deferred_drain_deadline.is_none() {
                                    deferred_drain_deadline =
                                        Some(tokio::time::Instant::now() + BACKGROUND_DRAIN_INTERVAL);
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                                debug!(skipped, "platform event receiver lagged");
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                }
            }
        });

        // 2. Start 7TV EventAPI v3 client + bridge events (skip no-op Connected/Disconnected wakes).
        let (stv_tx, mut stv_rx) = mpsc::unbounded_channel();
        let stv_handle = {
            let _guard = handle.enter();
            spawn_seventv_event_client(
                self.config.endpoints.seventv_events_ws_url.clone(),
                self.seventv_client.clone(),
                stv_tx,
            )
        };
        self.seventv_events = Some(stv_handle);
        let tx_stv = tx.clone();
        let waker_stv = Arc::clone(&waker);
        handle.spawn(async move {
            while let Some(ev) = stv_rx.recv().await {
                match ev {
                    SevenTvEventOutput::Connected { .. } | SevenTvEventOutput::Disconnected => {}
                    SevenTvEventOutput::CatalogUpdated { .. } => {
                        let _ = tx_stv.send(RuntimeSignal::SevenTvEvent(ev));
                    }
                    SevenTvEventOutput::Notice(_) => {
                        Self::emit_signal_from_task(
                            &tx_stv,
                            &waker_stv,
                            RuntimeSignal::SevenTvEvent(ev),
                        );
                    }
                }
            }
        });

        // 3. Start local OAuth callback server (gracefully warn if port busy).
        //    Start whenever any callback-based provider is available (do not gate on Kick/backend).
        if self.youtube_auth.is_some() || self.kick_auth.is_some() || self.vkplay_auth.is_some() {
            let port = self.config.auth_server_port;
            match self.tokio_rt.block_on(start_auth_server(
                port,
                self.youtube_auth.clone(),
                self.kick_auth.clone(),
                self.vkplay_auth.clone(),
            )) {
                Ok(server_handle) => {
                    let mut sign_in_rx = server_handle.subscribe_sign_ins();
                    let tx_auth = tx.clone();
                    let waker_auth = Arc::clone(&waker);
                    handle.spawn(async move {
                        while let Ok(ev) = sign_in_rx.recv().await {
                            Self::emit_signal_from_task(
                                &tx_auth,
                                &waker_auth,
                                RuntimeSignal::AuthSignedIn(ev),
                            );
                        }
                    });
                    self.auth_server = Some(server_handle);
                }
                Err(err) => {
                    warn!(port, error = %err, "OAuth loopback server unavailable");
                }
            }
        }

        // 4. Start local OBS Browser Overlay HTTP+WS server (gracefully warn if port busy).
        let overlay_port =
            if self.prefs.app_settings.overlay.port == crate::config::DEFAULT_OVERLAY_SERVER_PORT {
                self.config.overlay_server_port
            } else {
                self.prefs.app_settings.overlay.port
            };
        match self.tokio_rt.block_on(start_overlay_server(overlay_port)) {
            Ok(overlay_handle) => {
                info!(port = overlay_handle.port(), "OBS overlay server listening");
                self.overlay_server = Some(overlay_handle);
            }
            Err(err) => {
                warn!(port = overlay_port, error = %err, "OBS overlay server unavailable");
            }
        }

        // 4b. Background streaming process detector for StreamerMode::Auto (10s interval).
        {
            let tx_sm = tx.clone();
            let waker_sm = Arc::clone(&waker);
            handle.spawn(async move {
                let mut last_running = false;
                while !tx_sm.is_closed() {
                    let running = crate::integrations::detect_streaming_process_running().await;
                    if running != last_running {
                        last_running = running;
                        Self::emit_signal_from_task(
                            &tx_sm,
                            &waker_sm,
                            RuntimeSignal::StreamingProcessDetected(running),
                        );
                    }
                    tokio::time::sleep(Duration::from_secs(10)).await;
                }
            });
        }

        // 5. Start status poller & feed targets.
        self.sync_twitch_eventsub();
        let coord = Arc::clone(&self.coordinator);
        let status_targets = self.collect_status_targets();
        handle.spawn(async move {
            coord.set_status_targets(status_targets.clone()).await;
            coord
                .start_status_poller(DEFAULT_STATUS_POLL_INTERVAL)
                .await;
            if !status_targets.is_empty() {
                coord.poll_statuses_now(&status_targets).await;
            }
        });

        // 5b. Start visible-pane Pinned Message (15s) & Twir Now Playing (30s) poller.
        self.sync_banner_poller_targets();
        let (banner_shutdown_tx, banner_shutdown_rx) = tokio::sync::watch::channel(false);
        self.banner_shutdown_tx = Some(banner_shutdown_tx);
        let banner_targets_rx = self.banner_targets_tx.subscribe();
        let gql_client = self.twitch_gql_client().ok();
        let helix_banner = self.coordinator.helix().clone();
        let accounts_banner = self.account_store.clone();
        let twitch_cid_banner = Arc::clone(&self.twitch_client_id);
        let avatar_banner = self.avatar_resolver.clone();
        let coord_banner = Arc::clone(&self.coordinator);
        let bot_banner = self.bot_client.clone();
        let tx_banner = tx.clone();
        let waker_banner = Arc::clone(&waker);
        handle.spawn(async move {
            run_banner_poller_loop(
                gql_client,
                helix_banner,
                accounts_banner,
                twitch_cid_banner,
                avatar_banner,
                coord_banner,
                bot_banner,
                banner_targets_rx,
                banner_shutdown_rx,
                tx_banner,
                waker_banner,
            )
            .await;
        });

        // 6. Connect Home channels: active account's own channel first, falling back to
        //    `saved_home_channels` ONLY when no active account exists for that platform.
        let mut home_connect_plan: Vec<(Platform, String, Option<String>)> = Vec::new();
        for platform in Platform::ALL {
            if let Some(acc) = self
                .active_accounts
                .get(&platform)
                .filter(|a| !a.username.trim().is_empty())
            {
                let twitch_sender_id = (platform == Platform::Twitch).then(|| acc.id.clone());
                home_connect_plan.push((platform, acc.username.clone(), twitch_sender_id));
            } else if let Some(slug) = self
                .saved_home_channels
                .get(&platform)
                .and_then(|slugs| slugs.first())
                .filter(|s| !s.trim().is_empty())
            {
                home_connect_plan.push((platform, slug.clone(), None));
            }
        }
        let coord_home = Arc::clone(&self.coordinator);
        handle.spawn(async move {
            for (platform, slug, twitch_sender_id) in home_connect_plan {
                let _ = coord_home.connect_home_channel(platform, &slug).await;
                if let Some(acc_id) = twitch_sender_id {
                    let _ = coord_home
                        .retain_twitch_sender_channel(&acc_id, &slug)
                        .await;
                }
            }
        });

        self.sync_active_watched_connections();
        self.restore_saved_donation_providers();
        self.sync_donation_share_identities();

        // 7. Fetch ALL global emote & badge catalogs STRICTLY ONCE for the entire process.
        let stv_client = self.seventv_client.clone();
        let providers = self.emote_providers.clone();
        let badges = self.coordinator.badges().clone();
        let twitch_auth_global = self.twitch_auth_context();
        let active_twitch_uid_global = self
            .active_accounts
            .get(&Platform::Twitch)
            .map(|a| a.platform_user_id.clone())
            .filter(|s| !s.is_empty());
        let tx_em = tx.clone();
        let waker_em = Arc::clone(&waker);
        handle.spawn(async move {
            let (stv_res, bttv_res, ffz_res, twitch_badges_res) = tokio::join!(
                stv_client.fetch_global_emotes(),
                providers.fetch_bttv_global(),
                providers.fetch_ffz_global(),
                providers.fetch_twitch_global_badges(twitch_auth_global.as_ref()),
            );
            if let Ok(emotes) = stv_res {
                Self::emit_signal_from_task(
                    &tx_em,
                    &waker_em,
                    RuntimeSignal::GlobalEmotesLoaded {
                        provider: EmoteProvider::SevenTv,
                        emotes: (*emotes).clone(),
                    },
                );
            }
            if let Ok(emotes) = bttv_res {
                Self::emit_signal_from_task(
                    &tx_em,
                    &waker_em,
                    RuntimeSignal::GlobalEmotesLoaded {
                        provider: EmoteProvider::Bttv,
                        emotes: emotes.iter().cloned().map(Arc::new).collect(),
                    },
                );
            }
            if let Ok(emotes) = ffz_res {
                Self::emit_signal_from_task(
                    &tx_em,
                    &waker_em,
                    RuntimeSignal::GlobalEmotesLoaded {
                        provider: EmoteProvider::Ffz,
                        emotes: emotes.iter().cloned().map(Arc::new).collect(),
                    },
                );
            }
            if let Ok(global_badges) = twitch_badges_res
                && !global_badges.is_empty()
            {
                badges.set_global_badges((*global_badges).clone());
                Self::emit_signal_from_task(
                    &tx_em,
                    &waker_em,
                    RuntimeSignal::TwitchGlobalBadgesLoaded,
                );
            }
            if let Some(auth) = twitch_auth_global.as_ref() {
                if let Ok(global_twitch_emotes) = providers.fetch_twitch_global_emotes(auth).await
                    && !global_twitch_emotes.is_empty()
                {
                    Self::emit_signal_from_task(
                        &tx_em,
                        &waker_em,
                        RuntimeSignal::GlobalEmotesLoaded {
                            provider: EmoteProvider::Twitch,
                            emotes: global_twitch_emotes.iter().cloned().map(Arc::new).collect(),
                        },
                    );
                }
                if let Some(uid) = active_twitch_uid_global.as_deref()
                    && let Ok(user_twitch_emotes) =
                        providers.fetch_twitch_user_emotes(auth, uid, false).await
                    && !user_twitch_emotes.is_empty()
                {
                    Self::emit_signal_from_task(
                        &tx_em,
                        &waker_em,
                        RuntimeSignal::UserTwitchEmotesLoaded {
                            user_id: uid.to_string(),
                            emotes: user_twitch_emotes.iter().cloned().map(Arc::new).collect(),
                        },
                    );
                }
            }
        });

        // 8. Prefetch channel cosmetics ONLY for open watched tabs + connected Home channels,
        //    prioritizing the currently active tab first (throttled to max 4 concurrent loads).
        let mut channels_to_load: Vec<(Platform, String)> = Vec::new();
        let mut queued_channels: HashSet<(Platform, String)> = HashSet::new();

        for wid in self.open_watched_channel_ids() {
            if let Some(wc) = self.watched_channel_by_id(&wid) {
                let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
                if queued_channels.insert((wc.platform, norm)) {
                    channels_to_load.push((wc.platform, wc.channel_slug.clone()));
                }
            }
        }
        for (&platform, slugs) in &self.saved_home_channels {
            if let Some(slug) = slugs.first() {
                let norm = platform.normalize_channel_id(slug);
                if queued_channels.insert((platform, norm)) {
                    channels_to_load.push((platform, slug.clone()));
                }
            }
        }
        for (&platform, acc) in &self.active_accounts {
            if !acc.username.is_empty() {
                let norm = platform.normalize_channel_id(&acc.username);
                if queued_channels.insert((platform, norm)) {
                    channels_to_load.push((platform, acc.username.clone()));
                }
            }
        }
        for (platform, slug) in channels_to_load {
            self.load_channel_cosmetics(platform, &slug);
        }

        // 9. Auto-start enabled plugins and schedule remote plugin update checks.
        let enabled_plugin_ids: Vec<String> = self
            .installed_plugins
            .iter()
            .filter(|p| p.enabled && p.status != "incompatible" && p.status != "error")
            .map(|p| p.id.clone())
            .collect();
        for id in enabled_plugin_ids {
            self.start_installed_plugin(&id);
        }

        let remote_plugins: Vec<(String, String, String, bool)> = self
            .installed_plugins
            .iter()
            .filter_map(|p| {
                p.source_url
                    .clone()
                    .map(|url| (p.id.clone(), p.version.clone(), url, p.enabled))
            })
            .collect();
        if !remote_plugins.is_empty()
            && let Some(host) = self.plugin_host.clone()
        {
            let plugins_dir = self.config.plugins_dir.clone();
            let tx_upd = self.ui_tx.clone();
            let waker_upd = Arc::clone(&self.waker);
            handle.spawn(async move {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let mut current = remote_plugins;
                loop {
                    for entry in &mut current {
                        let (id, version, source_url, enabled) = entry.clone();
                        let res = Self::run_remote_plugin_update_check(
                            plugins_dir.clone(),
                            Arc::clone(&host),
                            id.clone(),
                            version,
                            source_url,
                            enabled,
                        )
                        .await;
                        if let Ok(Some((ref rec, _))) = res {
                            entry.1 = rec.version.clone();
                        }
                        Self::emit_signal_from_task(
                            &tx_upd,
                            &waker_upd,
                            RuntimeSignal::PluginUpdateFinished {
                                id,
                                manual: false,
                                result: res,
                            },
                        );
                    }
                    tokio::time::sleep(REMOTE_UPDATE_INTERVAL).await;
                }
            });
        }
    }

    pub fn collect_status_targets(&self) -> Vec<ChannelStatusQuery> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        // 1. Active authenticated accounts (Home channels) first, including platform_user_id.
        for platform in [Platform::Twitch, Platform::Kick] {
            if let Some(acc) = self
                .active_accounts
                .get(&platform)
                .filter(|a| !a.username.trim().is_empty())
            {
                let norm = platform.normalize_channel_slug(&acc.username);
                if !norm.is_empty() && seen.insert((platform, norm.clone())) {
                    out.push(ChannelStatusQuery {
                        platform,
                        channel_login: norm,
                        channel_id: (!acc.platform_user_id.trim().is_empty())
                            .then(|| acc.platform_user_id.trim().to_string()),
                    });
                }
            }
        }
        // 2. Saved home channels (fallback when not authenticated on that platform).
        for (platform, slugs) in &self.saved_home_channels {
            for slug in slugs {
                let norm = platform.normalize_channel_slug(slug);
                if !norm.is_empty() && seen.insert((*platform, norm.clone())) {
                    out.push(ChannelStatusQuery {
                        platform: *platform,
                        channel_login: norm,
                        channel_id: None,
                    });
                }
            }
        }
        // 3. Watched channels.
        for wc in &self.watched_channels {
            let norm = wc.platform.normalize_channel_slug(&wc.channel_slug);
            if !norm.is_empty() && seen.insert((wc.platform, norm.clone())) {
                out.push(ChannelStatusQuery {
                    platform: wc.platform,
                    channel_login: norm,
                    channel_id: None,
                });
            }
        }
        out
    }

    /// Drains pending background events and image completions without blocking the UI thread.
    /// Returns `true` (`visual_dirty`) only when draining signals/timers actually changed
    /// something visible on screen.
    pub fn poll(&mut self) -> bool {
        self.waker.clear_queued();
        self.image_cache.set_frame_no(self.frame_no);
        self.paint_cache.set_frame_no(self.frame_no);
        let mut visual_dirty = self.image_cache.poll_completed() > 0;

        for _ in 0..MAX_SIGNALS_PER_TICK {
            match self.ui_rx.try_recv() {
                Ok(signal) => {
                    if self.handle_signal(signal) {
                        visual_dirty = true;
                    }
                }
                Err(_) => break,
            }
        }

        // Expire ephemeral toast notice if elapsed.
        if let Some(toast) = &self.toast_notice
            && Instant::now() >= toast.expires_at
        {
            self.toast_notice = None;
            visual_dirty = true;
        }

        let updater_rev = self.updater.revision();
        if updater_rev != self.last_updater_revision {
            self.last_updater_revision = updater_rev;
            visual_dirty = true;
        }

        // Periodic off-screen working-set trim & OS page release.
        if self.last_memory_trim_at.elapsed() >= MEMORY_TRIM_INTERVAL {
            self.last_memory_trim_at = Instant::now();
            let (img_bytes, avatar_bytes) = self.image_cache.memory_bytes();
            if img_bytes > 14 * 1024 * 1024
                || avatar_bytes > 4 * 1024 * 1024
                || self.paint_cache.memory_bytes() > 2 * 1024 * 1024
            {
                self.trim_offscreen_caches();
            }
        }

        self.last_poll_visual_dirty = visual_dirty;
        visual_dirty
    }

    /// Trims stale off-screen image/avatar/paint caches, shrinking SQLite page cache and
    /// releasing unused allocator segments ONLY when `trim_offscreen` actually freed `> 0` bytes.
    pub fn trim_offscreen_caches(&mut self) {
        self.image_cache.set_frame_no(self.frame_no);
        self.paint_cache.set_frame_no(self.frame_no);
        let freed_images = self
            .image_cache
            .trim_offscreen(120, 12 * 1024 * 1024, 3 * 1024 * 1024);
        let freed_paints = self
            .paint_cache
            .trim_offscreen(self.frame_no, 120, 2 * 1024 * 1024);
        if freed_images.saturating_add(freed_paints) > 0 {
            let _ = self.db.shrink_memory();
            crate::alloc::release_unused_memory_to_os();
        }
    }

    pub fn flush_persistence(&mut self) {
        let _ = self.batch_writer.flush_now();
        let _ = self.file_logger.flush();
    }

    fn handle_signal(&mut self, signal: RuntimeSignal) -> bool {
        match signal {
            RuntimeSignal::PlatformEvent(ev) => self.handle_platform_event(ev),
            RuntimeSignal::SevenTvEvent(ev) => self.handle_seventv_event(ev),
            RuntimeSignal::AvatarResolved {
                platform,
                user_id,
                url,
            } => {
                if !url.is_empty() {
                    self.remember_resolved_avatar(platform, &user_id, &url);
                    self.requested_author_avatars
                        .entry(platform)
                        .or_default()
                        .insert(user_id.as_str().into(), None);

                    let mut any_visible_changed = false;
                    // Fast author backfill: only touch buffers where this author has appeared!
                    if let Some(buf_keys) = self
                        .author_channels
                        .get(&(platform, user_id.clone()))
                        .cloned()
                    {
                        for buf_key in buf_keys {
                            let mut changed = false;
                            if let Some(deque) = self.channel_messages.get_mut(&buf_key) {
                                for row in deque.iter_mut() {
                                    if row.message.platform == platform
                                        && row.message.author.id == user_id
                                        && row.message.author.avatar_url.is_none()
                                    {
                                        Arc::make_mut(row).message.author.avatar_url =
                                            Some(url.clone());
                                        changed = true;
                                    }
                                }
                            }
                            if changed {
                                self.bump_buffer_revision(&buf_key);
                                if self.is_buffer_key_visible(&buf_key) {
                                    any_visible_changed = true;
                                }
                            }
                        }
                    }

                    // Update matching entries in `recent_authors` and `author_appearances`.
                    for list in self.recent_authors.values_mut() {
                        for entry in list.iter_mut() {
                            if entry.platform == platform && entry.user_id == user_id {
                                entry.avatar_url = Some(url.clone());
                            }
                        }
                    }
                    for ((p, _), appearance) in self.author_appearances.iter_mut() {
                        if *p == platform && appearance.user_id.as_deref() == Some(user_id.as_str())
                        {
                            appearance.avatar_url = Some(url.clone());
                        }
                    }
                    any_visible_changed
                } else {
                    self.requested_author_avatars
                        .entry(platform)
                        .or_default()
                        .insert(user_id.as_str().into(), Some(Instant::now()));
                    false
                }
            }
            RuntimeSignal::UserCosmeticsLoaded {
                platform,
                user_id,
                cosmetics,
            } => {
                let retry_state = if cosmetics.lookup_status == CosmeticsLookupStatus::Unavailable {
                    Some(Instant::now())
                } else {
                    None
                };
                self.requested_author_cosmetics
                    .entry(platform)
                    .or_default()
                    .insert(user_id.as_str().into(), retry_state);
                let has_paint = cosmetics.paint.is_some();
                if let Some(paint) = &cosmetics.paint {
                    for layer in &paint.layers {
                        if let crate::cosmetics::CosmeticPaintLayer::Image {
                            image_url: url, ..
                        } = layer
                            && !url.is_empty()
                            && self.requested_paint_layer_images.insert(url.clone())
                        {
                            let fetch_url = url.clone();
                            let tx = self.ui_tx.clone();
                            let waker = Arc::clone(&self.waker);
                            self.tokio_rt.spawn(async move {
                                let http = crate::net::http::shared_http_client();
                                if let Ok(resp) = http.get(&fetch_url).send().await
                                    && resp.status().is_success()
                                    && let Ok(bytes) = resp.bytes().await
                                    && bytes.len() <= 2 * 1024 * 1024
                                {
                                    let decoded = tokio::task::spawn_blocking(move || {
                                        let img = image::load_from_memory(&bytes).ok()?;
                                        let resized = if img.width() > 256 || img.height() > 256 {
                                            img.resize(
                                                256,
                                                256,
                                                image::imageops::FilterType::Triangle,
                                            )
                                        } else {
                                            img
                                        };
                                        let rgba = resized.to_rgba8();
                                        let (w, h) = rgba.dimensions();
                                        cpui::Bitmap::from_rgba(w, h, rgba.into_raw())
                                    })
                                    .await
                                    .ok()
                                    .flatten();
                                    if let Some(bitmap) = decoded {
                                        Self::emit_signal_from_task(
                                            &tx,
                                            &waker,
                                            RuntimeSignal::PaintLayerImageLoaded {
                                                url: fetch_url,
                                                bitmap,
                                            },
                                        );
                                    }
                                }
                            });
                        }
                    }
                }
                let active_badges = cosmetics.badges.clone();
                self.cosmetics
                    .set_user_cosmetics(platform, &user_id, cosmetics);
                if active_badges.is_empty() && !has_paint {
                    return false;
                }
                let mut any_visible_changed = false;
                if let Some(buf_keys) = self
                    .author_channels
                    .get(&(platform, user_id.clone()))
                    .cloned()
                {
                    for buf_key in buf_keys {
                        let mut changed = false;
                        if self.prefs.emote_preferences.badges
                            && !active_badges.is_empty()
                            && let Some(deque) = self.channel_messages.get_mut(&buf_key)
                        {
                            for row in deque.iter_mut() {
                                if row.message.platform == platform
                                    && row.message.author.id == user_id
                                {
                                    let needs_any = active_badges.iter().any(|badge| {
                                        !row.message.author.badges.iter().any(|b| b.id == badge.id)
                                    });
                                    if needs_any {
                                        let row_mut = Arc::make_mut(row);
                                        for badge in &active_badges {
                                            if !row_mut
                                                .message
                                                .author
                                                .badges
                                                .iter()
                                                .any(|b| b.id == badge.id)
                                            {
                                                row_mut.message.author.badges.push(badge.clone());
                                            }
                                        }
                                        changed = true;
                                    }
                                }
                            }
                        }
                        if changed {
                            self.bump_buffer_revision(&buf_key);
                        }
                        if (changed || (has_paint && self.prefs.emote_preferences.paints))
                            && self.is_buffer_key_visible(&buf_key)
                        {
                            any_visible_changed = true;
                        }
                    }
                }
                any_visible_changed
            }
            RuntimeSignal::UserProviderBadgesLoaded {
                platform,
                user_id,
                badges,
            } => {
                let incoming = badges.clone();
                self.cosmetics
                    .set_user_provider_badges(platform, &user_id, badges);
                let mut any_visible_changed = false;
                if self.prefs.emote_preferences.badges
                    && !incoming.is_empty()
                    && let Some(buf_keys) = self
                        .author_channels
                        .get(&(platform, user_id.clone()))
                        .cloned()
                {
                    for buf_key in buf_keys {
                        let mut changed = false;
                        if let Some(deque) = self.channel_messages.get_mut(&buf_key) {
                            for row in deque.iter_mut() {
                                if row.message.platform == platform
                                    && row.message.author.id == user_id
                                {
                                    let needs_any = incoming.iter().any(|badge| {
                                        !row.message.author.badges.iter().any(|b| b.id == badge.id)
                                    });
                                    if needs_any {
                                        let row_mut = Arc::make_mut(row);
                                        for badge in &incoming {
                                            if !row_mut
                                                .message
                                                .author
                                                .badges
                                                .iter()
                                                .any(|b| b.id == badge.id)
                                            {
                                                row_mut.message.author.badges.push(badge.clone());
                                            }
                                        }
                                        changed = true;
                                    }
                                }
                            }
                        }
                        if changed {
                            self.bump_buffer_revision(&buf_key);
                            if self.is_buffer_key_visible(&buf_key) {
                                any_visible_changed = true;
                            }
                        }
                    }
                }
                any_visible_changed
            }
            RuntimeSignal::UserPersonalEmotesLoaded {
                platform,
                user_id,
                emotes,
            } => {
                self.cosmetics
                    .set_personal_emotes(platform, &user_id, emotes);
                false
            }
            RuntimeSignal::TwitchClientIdDiscovered(client_id) => {
                self.coordinator.set_twitch_client_id(client_id);

                // Clear failed entries so avatars, cosmetics & mentions retry immediately with Helix.
                for map in self.requested_author_avatars.values_mut() {
                    map.retain(|_, failed_at| failed_at.is_none());
                }
                for map in self.requested_author_cosmetics.values_mut() {
                    map.retain(|_, failed_at| failed_at.is_none());
                }
                self.requested_mention_lookups
                    .retain(|_, failed_at| failed_at.is_none());

                if self.network_enabled {
                    let providers = self.emote_providers.clone();
                    let badges = self.coordinator.badges().clone();
                    let avatar_resolver = self.avatar_resolver.clone();
                    let coord = Arc::clone(&self.coordinator);
                    let targets = self.collect_status_targets();
                    let twitch_auth = self.twitch_auth_context();
                    let active_twitch_uid = self
                        .active_accounts
                        .get(&Platform::Twitch)
                        .map(|a| a.platform_user_id.clone())
                        .filter(|s| !s.is_empty());
                    let tx = self.ui_tx.clone();
                    let waker = Arc::clone(&self.waker);

                    self.tokio_rt.spawn(async move {
                        avatar_resolver.clear_negative_cache().await;
                        if let Ok(global_badges) = providers
                            .fetch_twitch_global_badges(twitch_auth.as_ref())
                            .await
                            && !global_badges.is_empty()
                        {
                            badges.set_global_badges((*global_badges).clone());
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::TwitchGlobalBadgesLoaded,
                            );
                        }
                        if let Some(auth) = twitch_auth.as_ref() {
                            if let Ok(global_twitch_emotes) =
                                providers.fetch_twitch_global_emotes(auth).await
                                && !global_twitch_emotes.is_empty()
                            {
                                Self::emit_signal_from_task(
                                    &tx,
                                    &waker,
                                    RuntimeSignal::GlobalEmotesLoaded {
                                        provider: EmoteProvider::Twitch,
                                        emotes: global_twitch_emotes
                                            .iter()
                                            .cloned()
                                            .map(Arc::new)
                                            .collect(),
                                    },
                                );
                            }
                            if let Some(uid) = active_twitch_uid.as_deref()
                                && let Ok(user_twitch_emotes) =
                                    providers.fetch_twitch_user_emotes(auth, uid, false).await
                                && !user_twitch_emotes.is_empty()
                            {
                                Self::emit_signal_from_task(
                                    &tx,
                                    &waker,
                                    RuntimeSignal::UserTwitchEmotesLoaded {
                                        user_id: uid.to_string(),
                                        emotes: user_twitch_emotes
                                            .iter()
                                            .cloned()
                                            .map(Arc::new)
                                            .collect(),
                                    },
                                );
                            }
                        }
                        if !targets.is_empty() {
                            coord.poll_statuses_now(&targets).await;
                        }
                    });

                    // Reload open Twitch channels that had not yet loaded Helix channel badges/emotes.
                    let mut to_reload = Vec::new();
                    let mut seen = HashSet::new();
                    for wid in self.open_watched_channel_ids() {
                        if let Some(wc) = self.watched_channel_by_id(&wid)
                            && wc.platform == Platform::Twitch
                        {
                            let norm = Platform::Twitch.normalize_channel_id(&wc.channel_slug);
                            if !norm.is_empty()
                                && !self.twitch_helix_loaded_channels.contains(&norm)
                                && seen.insert(norm.clone())
                            {
                                to_reload.push(norm);
                            }
                        }
                    }
                    if let Some(slugs) = self.saved_home_channels.get(&Platform::Twitch) {
                        for slug in slugs {
                            let norm = Platform::Twitch.normalize_channel_id(slug);
                            if !norm.is_empty()
                                && !self.twitch_helix_loaded_channels.contains(&norm)
                                && seen.insert(norm.clone())
                            {
                                to_reload.push(norm);
                            }
                        }
                    }
                    if let Some(acc) = self.active_accounts.get(&Platform::Twitch) {
                        let norm = Platform::Twitch.normalize_channel_id(&acc.username);
                        if !norm.is_empty()
                            && !self.twitch_helix_loaded_channels.contains(&norm)
                            && seen.insert(norm.clone())
                        {
                            to_reload.push(norm);
                        }
                    }
                    for slug in to_reload {
                        self.reload_channel_emotes(Platform::Twitch, &slug);
                    }
                }
                false
            }
            RuntimeSignal::TwitchGlobalBadgesLoaded => self.backfill_twitch_badges(None) > 0,
            RuntimeSignal::TwitchChannelBadgesLoaded {
                channel_id,
                with_helix,
            } => {
                if with_helix {
                    self.twitch_helix_loaded_channels
                        .insert(Platform::Twitch.normalize_channel_id(&channel_id));
                }
                self.backfill_twitch_badges(Some(&channel_id)) > 0
            }
            RuntimeSignal::MentionUserResolved {
                platform,
                query_login,
                user_id,
                username,
                display_name,
                avatar_url,
            } => {
                let norm_query = query_login
                    .trim()
                    .trim_start_matches('@')
                    .to_ascii_lowercase();
                let resolved_any = user_id.is_some()
                    || avatar_url.as_deref().is_some_and(|s| !s.trim().is_empty());
                if resolved_any {
                    self.requested_mention_lookups
                        .insert((platform, norm_query.clone()), None);
                    if let (Some(uid), Some(url)) = (
                        user_id.as_deref().filter(|s| !s.is_empty()),
                        avatar_url.as_deref().filter(|s| !s.trim().is_empty()),
                    ) {
                        self.remember_resolved_avatar(platform, uid, url);
                    }
                    let effective_username = username.as_deref().unwrap_or(&norm_query);
                    let effective_display = display_name.as_deref().unwrap_or(effective_username);
                    self.record_author_appearance(
                        platform,
                        user_id.as_deref(),
                        Some(effective_username),
                        effective_display,
                        None,
                        avatar_url.as_deref(),
                    );
                    let platform_prefix = format!("{}:", platform.as_str());
                    let home_has_platform = self
                        .collect_home_channel_keys()
                        .iter()
                        .any(|(p, _)| *p == platform);
                    let buf_keys: Vec<String> = self
                        .channel_messages
                        .keys()
                        .filter(|k| {
                            k.starts_with(&platform_prefix)
                                || (home_has_platform && k.as_str() == HOME_TAB_ID)
                        })
                        .cloned()
                        .collect();
                    let mut any_visible = false;
                    for buf_key in buf_keys {
                        self.bump_buffer_revision(&buf_key);
                        if self.is_buffer_key_visible(&buf_key) {
                            any_visible = true;
                        }
                    }
                    any_visible
                } else {
                    self.requested_mention_lookups
                        .insert((platform, norm_query), Some(Instant::now()));
                    false
                }
            }
            RuntimeSignal::GlobalEmotesLoaded { provider, emotes } => {
                self.cosmetics.set_global_emotes_shared(provider, emotes);
                false
            }
            RuntimeSignal::UserTwitchEmotesLoaded { user_id, emotes } => {
                for e in &emotes {
                    if let (Some(oid), Some(url)) = (e.owner_id(), e.owner_avatar_url()) {
                        self.remember_resolved_avatar(Platform::Twitch, oid, url);
                    }
                }
                self.cosmetics
                    .set_user_twitch_emotes_shared(&user_id, emotes);
                false
            }
            RuntimeSignal::TwitchChannelIdentityLoaded {
                channel_id,
                broadcaster_id,
                display_name,
                avatar_url,
            } => {
                self.cosmetics.set_channel_identity(
                    Platform::Twitch,
                    &channel_id,
                    Some(broadcaster_id),
                    Some(display_name),
                    avatar_url,
                );
                false
            }
            RuntimeSignal::ChannelEmotesLoaded {
                platform,
                channel_id,
                provider,
                emotes,
                seven_tv_user_id,
                emote_set_id,
                emote_set_name,
            } => {
                self.cosmetics.set_channel_emotes_shared(
                    platform,
                    &channel_id,
                    provider,
                    emotes.clone(),
                );
                if provider == EmoteProvider::SevenTv
                    && let (Some(stv_events), Some(set_id)) = (&self.seventv_events, emote_set_id)
                {
                    stv_events.track_channel_shared(
                        platform,
                        &channel_id,
                        seven_tv_user_id,
                        set_id,
                        emote_set_name.unwrap_or_else(|| channel_id.clone()),
                        emotes,
                    );
                }
                false
            }
            RuntimeSignal::FfzRoomBadgesLoaded {
                platform,
                channel_id,
                room_badges,
            } => {
                self.cosmetics
                    .set_ffz_room_badges(platform, &channel_id, room_badges);
                false
            }
            RuntimeSignal::BotCommandsLoaded {
                channel_key,
                commands,
            } => {
                self.bot_commands.insert(channel_key, commands);
                false
            }
            RuntimeSignal::NowPlayingLoaded { channel_key, track } => {
                let visible = self.is_buffer_key_visible(&channel_key);
                if let Some(t) = track {
                    let changed = self.now_playing.get(&channel_key) != Some(&t);
                    self.now_playing.insert(channel_key, t);
                    changed && visible
                } else {
                    self.now_playing.remove(&channel_key).is_some() && visible
                }
            }
            RuntimeSignal::PinnedMessageLoaded {
                channel_key,
                pinned,
            } => {
                let visible = self.is_buffer_key_visible(&channel_key);
                if let Some(pin) = pinned {
                    let changed = self.pinned_messages.get(&channel_key) != Some(&pin);
                    self.pinned_messages.insert(channel_key, pin);
                    changed && visible
                } else {
                    self.pinned_messages.remove(&channel_key).is_some() && visible
                }
            }
            RuntimeSignal::AuthSignedIn(ev) => {
                self.reload_accounts();
                self.pending_device_code = None;
                self.pending_callbacks
                    .push_back(UiRuntimeCallback::DeviceCodeClosed);
                let _ = self.channel_store.save(ev.platform, &ev.channel_slug);
                self.saved_home_channels = self.channel_store.find_all().unwrap_or_default();
                self.rebuild_tab_channel_index();
                if self.network_enabled {
                    let coord = Arc::clone(&self.coordinator);
                    let platform = ev.platform;
                    let slug = ev.channel_slug.clone();
                    let account_id = ev.account_id.clone();
                    self.tokio_rt.spawn(async move {
                        if platform == Platform::Twitch {
                            coord.invalidate_twitch_sender(&account_id).await;
                            let _ = coord.retain_twitch_sender_channel(&account_id, &slug).await;
                        }
                        let _ = coord.connect_home_channel(platform, &slug).await;
                    });
                }
                let lang = self.effective_app_settings().language;
                self.push_toast(
                    format!(
                        "{} {} ({})",
                        tr(lang, "Signed in to", "Выполнен вход в"),
                        ev.platform.display_name(),
                        ev.display_name
                    ),
                    false,
                );
                true
            }
            RuntimeSignal::DeviceCodePrompt(prompt) => {
                self.pending_device_code = Some(prompt.clone());
                self.pending_callbacks
                    .push_back(UiRuntimeCallback::DeviceCodeOpened(prompt));
                true
            }
            RuntimeSignal::DeviceCodeFinished(res) => match res {
                Ok(ev) => self.handle_signal(RuntimeSignal::AuthSignedIn(ev)),
                Err(err) => {
                    self.pending_device_code = None;
                    self.pending_callbacks
                        .push_back(UiRuntimeCallback::DeviceCodeClosed);
                    let lang = self.effective_app_settings().language;
                    self.push_toast(
                        format!(
                            "{}: {err}",
                            tr(lang, "Twitch sign-in failed", "Ошибка входа в Twitch")
                        ),
                        true,
                    );
                    true
                }
            },
            RuntimeSignal::SendFinished {
                pane_id,
                submitted,
                keep_input,
                result,
                local_echo,
            } => {
                let lang = self.effective_app_settings().language;
                match result {
                    Ok(SendChatOutcome::TwitchSent(TwitchSendOutcome::Sent { .. })) => {
                        if let Some(echo) = local_echo {
                            self.ingest_message(*echo, true);
                        }
                        self.pending_callbacks
                            .push_back(UiRuntimeCallback::SendSucceeded {
                                pane_id,
                                submitted,
                                keep_input,
                            });
                    }
                    Ok(SendChatOutcome::TwitchSent(TwitchSendOutcome::Held)) => {
                        self.push_toast(
                            tr(
                                lang,
                                "Message held by AutoMod for review",
                                "Сообщение задержано AutoMod на проверку",
                            )
                            .to_string(),
                            false,
                        );
                        self.pending_callbacks
                            .push_back(UiRuntimeCallback::SendSucceeded {
                                pane_id,
                                submitted,
                                keep_input,
                            });
                    }
                    Ok(SendChatOutcome::TwitchSent(TwitchSendOutcome::Rejected {
                        reason, ..
                    })) => {
                        self.push_toast(reason, true);
                    }
                    Ok(SendChatOutcome::TwitchSent(TwitchSendOutcome::Disconnected)) => {
                        self.push_toast(
                            tr(
                                lang,
                                "Disconnected from Twitch chat before the message was sent",
                                "Соединение с чатом Twitch прервано до отправки сообщения",
                            )
                            .to_string(),
                            true,
                        );
                    }
                    Ok(SendChatOutcome::TwitchCommandHandled(feedback)) => {
                        if !feedback.is_empty() {
                            self.push_toast(feedback, false);
                        }
                        self.pending_callbacks
                            .push_back(UiRuntimeCallback::SendSucceeded {
                                pane_id,
                                submitted,
                                keep_input,
                            });
                    }
                    Ok(_) => {
                        self.pending_callbacks
                            .push_back(UiRuntimeCallback::SendSucceeded {
                                pane_id,
                                submitted,
                                keep_input,
                            });
                    }
                    Err(err) => {
                        self.push_toast(err, true);
                    }
                }
                true
            }
            RuntimeSignal::ImageUploaded { pane_id, result } => {
                let lang = self.effective_app_settings().language;
                match result {
                    Ok(upload) => {
                        self.pending_callbacks
                            .push_back(UiRuntimeCallback::ImageUploaded {
                                pane_id,
                                image_url: upload.image_url,
                                deletion_url: upload.deletion_url,
                            });
                        self.push_toast(
                            tr(
                                lang,
                                "Image uploaded and link inserted",
                                "Изображение загружено, ссылка вставлена",
                            )
                            .to_string(),
                            false,
                        );
                    }
                    Err(err) => {
                        self.pending_callbacks
                            .push_back(UiRuntimeCallback::ImageUploadFailed {
                                pane_id,
                                error: err.clone(),
                            });
                        self.push_toast(
                            format!(
                                "{}: {err}",
                                tr(lang, "Image upload failed", "Ошибка загрузки изображения")
                            ),
                            true,
                        );
                    }
                }
                true
            }
            RuntimeSignal::ClipboardImagesPrepared { pane_id, images } => {
                if !images.is_empty() {
                    self.pending_callbacks
                        .push_back(UiRuntimeCallback::ClipboardImagesReady { pane_id, images });
                    true
                } else {
                    false
                }
            }
            RuntimeSignal::TwirUploaderSessionExpired => {
                let _ = self.db.delete_encrypted_secret(SECRET_TWIR_UPLOAD_TOKENS);
                let _ = self
                    .db
                    .delete_encrypted_secret(LEGACY_SECRET_TWIR_UPLOAD_TOKENS);
                self.twir_upload_connected = false;
                true
            }
            RuntimeSignal::ChatPreviewResolved { url, preview } => {
                let has_preview = preview.is_some();
                self.preview_cache.insert_result(url, preview);
                has_preview
            }
            RuntimeSignal::TranslationFinished {
                identity_key,
                result,
            } => match result {
                Ok(tr) => {
                    let mut touched = Vec::new();
                    for (buf_key, deque) in &mut self.channel_messages {
                        let mut changed = false;
                        for row in deque.iter_mut() {
                            if row.message.identity_key() == identity_key {
                                Arc::make_mut(row).translated_text = Some(tr.text.clone());
                                changed = true;
                            }
                        }
                        if changed {
                            touched.push(buf_key.clone());
                        }
                    }
                    let mut any_visible = false;
                    for k in touched {
                        self.bump_buffer_revision(&k);
                        if self.is_buffer_key_visible(&k) {
                            any_visible = true;
                        }
                    }
                    any_visible
                }
                Err(err) => {
                    let lang = self.effective_app_settings().language;
                    self.push_toast(
                        format!(
                            "{}: {err}",
                            tr(lang, "Translation failed", "Ошибка перевода")
                        ),
                        true,
                    );
                    true
                }
            },
            RuntimeSignal::Notice { text, is_error } => {
                self.push_toast(text, is_error);
                true
            }
            RuntimeSignal::AuthLinkReady { platform, url } => {
                let lang = self.effective_app_settings().language;
                self.pending_copy_text = Some(url);
                self.push_toast(
                    format!(
                        "{} {}",
                        tr(
                            lang,
                            "Copied sign-in link for",
                            "Ссылка для входа скопирована:"
                        ),
                        platform.display_name()
                    ),
                    false,
                );
                true
            }
            RuntimeSignal::StreamInfoLoaded { platform, info } => {
                self.stream_info_cache.insert(platform, info);
                self.active_main_view == ActiveMainView::Platforms
            }
            RuntimeSignal::StreamInfoError { platform, error } => {
                let entry = self.stream_info_cache.entry(platform).or_default();
                entry.loading = false;
                entry.saving = false;
                entry.error = Some(error);
                self.active_main_view == ActiveMainView::Platforms
            }
            RuntimeSignal::CategorySearchResults {
                platform,
                query,
                items,
            } => {
                self.stream_categories.insert(platform, (query, items));
                self.active_main_view == ActiveMainView::Platforms
            }
            RuntimeSignal::StreamInfoSaved {
                platform,
                title,
                category_id,
                category_name,
                result,
            } => {
                let lang = self.effective_app_settings().language;
                let entry = self.stream_info_cache.entry(platform).or_default();
                entry.saving = false;
                match result {
                    Ok(()) => {
                        entry.title = title;
                        entry.category_id = category_id;
                        entry.category_name = category_name;
                        entry.error = None;
                        entry.last_saved_at = Some(Instant::now());
                        self.push_toast(
                            format!(
                                "{} ({})",
                                tr(lang, "Updated stream info", "Информация о стриме обновлена"),
                                platform.display_name()
                            ),
                            false,
                        );
                    }
                    Err(err) => {
                        entry.error = Some(err.clone());
                        self.push_toast(
                            format!(
                                "{}: {err}",
                                tr(lang, "Failed to update stream", "Не удалось обновить стрим")
                            ),
                            true,
                        );
                    }
                }
                true
            }
            RuntimeSignal::TwitchPointsSessionUpdated(res) => {
                let lang = self.effective_app_settings().language;
                self.pending_device_code = None;
                self.pending_callbacks
                    .push_back(UiRuntimeCallback::DeviceCodeClosed);
                match res {
                    Ok(session) => {
                        let connected = session.is_some();
                        self.twitch_points_session = session;
                        self.push_toast(
                            if connected {
                                tr(
                                    lang,
                                    "Connected Twitch Channel Points session",
                                    "Сессия баллов канала Twitch подключена",
                                )
                                .to_string()
                            } else {
                                tr(
                                    lang,
                                    "Disconnected Twitch Channel Points session",
                                    "Сессия баллов канала Twitch отключена",
                                )
                                .to_string()
                            },
                            false,
                        );
                    }
                    Err(err) => {
                        self.push_toast(
                            format!(
                                "{}: {err}",
                                tr(
                                    lang,
                                    "Channel Points session error",
                                    "Ошибка сессии баллов канала"
                                )
                            ),
                            true,
                        );
                    }
                }
                true
            }
            RuntimeSignal::TwitchWebSessionUpdated(res) => {
                let lang = self.effective_app_settings().language;
                match res {
                    Ok(session) => {
                        let msg = match &session {
                            Some(s) => format!(
                                "{} ({})",
                                tr(
                                    lang,
                                    "Connected Twitch web session",
                                    "Веб-сессия Twitch подключена"
                                ),
                                s.username
                            ),
                            None => tr(
                                lang,
                                "Disconnected Twitch web session",
                                "Веб-сессия Twitch отключена",
                            )
                            .to_string(),
                        };
                        self.twitch_web_session = session;
                        self.push_toast(msg, false);
                    }
                    Err(err) => {
                        self.push_toast(
                            format!(
                                "{}: {err}",
                                tr(lang, "Twitch web session error", "Ошибка веб-сессии Twitch")
                            ),
                            true,
                        );
                    }
                }
                true
            }
            RuntimeSignal::TwirUploaderAuthFinished(res) => {
                let lang = self.effective_app_settings().language;
                match res {
                    Ok(tokens) => {
                        if let Ok(raw) = serde_json::to_string(&tokens) {
                            let _ = self
                                .db
                                .set_encrypted_secret(SECRET_TWIR_UPLOAD_TOKENS, &raw);
                        }
                        self.twir_upload_connected = true;
                        self.prefs.image_uploader =
                            crate::integrations::twir_image_uploader_settings(
                                true,
                                self.prefs.image_uploader.confirm,
                            );
                        let _ = self
                            .settings_store
                            .save_image_uploader(&self.prefs.image_uploader);
                        self.push_toast(
                            tr(
                                lang,
                                "Connected Twir image uploader",
                                "Загрузчик изображений Twir подключён",
                            )
                            .to_string(),
                            false,
                        );
                    }
                    Err(err) => {
                        self.push_toast(
                            format!(
                                "{}: {err}",
                                tr(
                                    lang,
                                    "Twir uploader sign-in failed",
                                    "Ошибка входа в загрузчик Twir"
                                )
                            ),
                            true,
                        );
                    }
                }
                true
            }
            RuntimeSignal::ObsConnected {
                profile_id,
                client,
                snapshot,
            } => {
                if client.is_metering_enabled() != self.obs_metering_active {
                    let _ = client.set_metering(self.obs_metering_active);
                }
                self.obs_connecting = false;
                self.obs_error = None;
                self.obs_client = Some(client);
                self.obs_snapshot = Some(*snapshot);
                self.obs_connected_profile_id = Some(profile_id);
                self.obs_last_screenshot_poll = None;
                self.active_main_view == ActiveMainView::ObsRemote
            }
            RuntimeSignal::ObsConnectFailed {
                profile_id: _,
                error,
            } => {
                let lang = self.effective_app_settings().language;
                self.obs_connecting = false;
                self.obs_error = Some(error.clone());
                self.push_toast(
                    format!(
                        "{}: {error}",
                        tr(lang, "OBS connection failed", "Ошибка подключения к OBS")
                    ),
                    true,
                );
                true
            }
            RuntimeSignal::ObsEvent(ev) => match ev {
                ObsRemoteEvent::Snapshot(snap) => {
                    self.obs_snapshot = Some(*snap);
                    self.active_main_view == ActiveMainView::ObsRemote
                }
                ObsRemoteEvent::VolumeMeters(meters) => {
                    if !self.obs_metering_active {
                        return false;
                    }
                    self.obs_meters = meters;
                    self.active_main_view == ActiveMainView::ObsRemote
                }
                ObsRemoteEvent::Disconnected(err) => {
                    self.obs_client = None;
                    self.obs_connected_profile_id = None;
                    self.obs_connecting = false;
                    self.obs_meters.clear();
                    if let Some(snap) = &mut self.obs_snapshot {
                        snap.connected = false;
                        snap.error = err.clone();
                    }
                    if let Some(e) = err {
                        self.obs_error = Some(e);
                    }
                    self.active_main_view == ActiveMainView::ObsRemote
                }
            },
            RuntimeSignal::ObsScreenshotReady {
                kind,
                scene,
                bitmap,
            } => {
                match kind {
                    ObsScreenshotKind::Program => {
                        self.obs_program_frame = Some((scene, bitmap));
                    }
                    ObsScreenshotKind::Preview => {
                        self.obs_preview_frame = Some((scene, bitmap));
                    }
                    ObsScreenshotKind::Thumbnail => {
                        self.obs_scene_thumbs.insert(scene, bitmap);
                    }
                }
                self.active_main_view == ActiveMainView::ObsRemote
            }
            RuntimeSignal::DonationStatusChanged(status) => {
                let lang = self.effective_app_settings().language;
                let mut sync_identities = false;
                match status {
                    DonationStatus::Authorizing(provider) => {
                        let st = self.donation_states.entry(provider).or_default();
                        st.connected = false;
                        st.connecting = false;
                        st.authorizing = true;
                        st.error = None;
                    }
                    DonationStatus::Connecting(provider) => {
                        let st = self.donation_states.entry(provider).or_default();
                        st.connected = false;
                        st.connecting = true;
                        st.authorizing = false;
                        st.error = None;
                    }
                    DonationStatus::Connected(provider) => {
                        let was_connected = self
                            .donation_states
                            .get(&provider)
                            .is_some_and(|s| s.connected);
                        let st = self.donation_states.entry(provider).or_default();
                        st.connected = true;
                        st.connecting = false;
                        st.authorizing = false;
                        st.error = None;
                        sync_identities = true;
                        if !was_connected {
                            self.push_toast(
                                format!(
                                    "{} {}",
                                    tr(lang, "Connected to", "Подключено к"),
                                    provider.label()
                                ),
                                false,
                            );
                        }
                    }
                    DonationStatus::Reconnecting { provider, error } => {
                        let st = self.donation_states.entry(provider).or_default();
                        st.connected = false;
                        st.connecting = true;
                        st.authorizing = false;
                        st.error = Some(error);
                        sync_identities = true;
                    }
                    DonationStatus::Disconnected { provider, error } => {
                        let st = self.donation_states.entry(provider).or_default();
                        st.connected = false;
                        st.connecting = false;
                        st.authorizing = false;
                        st.error = error.clone();
                        self.donation_handles.remove(&provider);
                        sync_identities = true;
                        if let Some(err) = error {
                            self.push_toast(
                                format!(
                                    "{} {}: {err}",
                                    provider.label(),
                                    tr(lang, "disconnected", "отключён")
                                ),
                                true,
                            );
                        }
                    }
                    DonationStatus::CredentialRejected(provider) => {
                        let st = self.donation_states.entry(provider).or_default();
                        st.connected = false;
                        st.connecting = false;
                        st.authorizing = false;
                        st.error = Some(
                            tr(lang, "Credentials rejected", "Учётные данные отклонены")
                                .to_string(),
                        );
                        self.donation_handles.remove(&provider);
                        sync_identities = true;
                        self.push_toast(
                            format!(
                                "{}: {}",
                                provider.label(),
                                tr(lang, "credentials rejected", "учётные данные отклонены")
                            ),
                            true,
                        );
                    }
                }
                if sync_identities {
                    self.sync_donation_share_identities();
                }
                true
            }
            RuntimeSignal::DonationReceived(entry) => {
                self.donation_feed.push(entry.clone());
                if self.donation_feed.len() > 200 {
                    let excess = self.donation_feed.len() - 200;
                    self.donation_feed.drain(0..excess);
                }
                let inserted = self.ingest_donation(HOME_TAB_ID, entry.clone());
                if entry.provider.is_shareable()
                    && self
                        .donation_states
                        .get(&entry.provider)
                        .is_some_and(|st| st.share_with_viewers)
                    && let Some(backend) = self.backend.clone()
                    && let Ok(payload) = serde_json::to_value(&entry)
                {
                    self.tokio_rt.spawn(async move {
                        let _ = backend.share_donation(payload).await;
                    });
                }
                inserted && self.is_buffer_key_visible(HOME_TAB_ID)
            }
            RuntimeSignal::SharedDonationReceived { channel, entry } => {
                let target_buf = channel_buffer_key(channel.platform, &channel.channel);
                let home_dup_key = format!(
                    "{HOME_TAB_ID}\ndonation:{}:{}",
                    entry.provider.slug(),
                    entry.id
                );
                if !(self.is_home_channel(channel.platform, &channel.channel)
                    && self.recent_donation_keys.contains(&home_dup_key))
                {
                    self.ingest_donation(&target_buf, entry)
                        && self.is_buffer_key_visible(&target_buf)
                } else {
                    false
                }
            }
            RuntimeSignal::PluginInstallFinished { result } => {
                self.plugin_install_in_flight = false;
                let lang = self.effective_app_settings().language;
                match result {
                    Ok(record) => {
                        let name = record.name.clone();
                        let version = record.version.clone();
                        if let Some(existing) = self
                            .installed_plugins
                            .iter_mut()
                            .find(|p| p.id == record.id)
                        {
                            *existing = record;
                        } else {
                            self.installed_plugins.push(record);
                            self.installed_plugins.sort_by(|a, b| a.id.cmp(&b.id));
                        }
                        let _ = self
                            .settings_store
                            .save_json(KEY_INSTALLED_PLUGINS, &self.installed_plugins);
                        self.plugin_clear_input_nonce =
                            self.plugin_clear_input_nonce.wrapping_add(1);
                        self.push_toast(
                            format!(
                                "{} {} v{}. {}",
                                tr(lang, "Installed plugin", "Установлен плагин"),
                                name,
                                version,
                                tr(
                                    lang,
                                    "Click Enable to start it.",
                                    "Нажмите «Включить», чтобы запустить его.",
                                ),
                            ),
                            false,
                        );
                    }
                    Err(err) => {
                        self.push_toast(format!("Plugin install failed: {err}"), true);
                    }
                }
                true
            }
            RuntimeSignal::PluginUpdateFinished { id, manual, result } => {
                if self.plugin_updating_id.as_deref() == Some(id.as_str()) {
                    self.plugin_updating_id = None;
                }
                let lang = self.effective_app_settings().language;
                match result {
                    Ok(Some((updated, maybe_reg))) => {
                        let name = updated.name.clone();
                        let version = updated.version.clone();
                        if let Some(rec) = self.installed_plugins.iter_mut().find(|p| p.id == id) {
                            *rec = updated;
                        }
                        if let Some(reg) = maybe_reg {
                            self.plugin_registrations.insert(id.clone(), reg);
                            self.recompute_plugin_subscribed_events();
                            self.sync_active_plugin_transport_connections_now();
                        }
                        let _ = self
                            .settings_store
                            .save_json(KEY_INSTALLED_PLUGINS, &self.installed_plugins);
                        self.push_toast(
                            format!(
                                "{} {} v{}",
                                tr(lang, "Updated plugin", "Обновлён плагин"),
                                name,
                                version,
                            ),
                            false,
                        );
                    }
                    Ok(None) => {
                        if let Some(rec) = self.installed_plugins.iter_mut().find(|p| p.id == id) {
                            rec.update_error = None;
                        }
                        if manual {
                            let name = self
                                .installed_plugins
                                .iter()
                                .find(|p| p.id == id)
                                .map(|p| p.name.clone())
                                .unwrap_or(id);
                            self.push_toast(
                                format!(
                                    "{}: {}",
                                    name,
                                    tr(lang, "already up to date", "установлена последняя версия",),
                                ),
                                false,
                            );
                        }
                    }
                    Err(err) => {
                        if let Some(rec) = self.installed_plugins.iter_mut().find(|p| p.id == id) {
                            rec.update_error = Some(err.clone());
                        }
                        if manual {
                            self.push_toast(format!("Plugin update failed: {err}"), true);
                        }
                    }
                }
                self.active_main_view == ActiveMainView::Settings
            }
            RuntimeSignal::PluginStarted { id, result } => {
                if let Some(rec) = self.installed_plugins.iter_mut().find(|p| p.id == id) {
                    match result {
                        Ok(registration) => {
                            rec.status = "running".to_string();
                            rec.error = None;
                            self.plugin_registrations.insert(id.clone(), registration);
                            self.recompute_plugin_subscribed_events();
                            self.sync_active_plugin_transport_connections_now();
                        }
                        Err(err) => {
                            rec.status = "error".to_string();
                            rec.error = Some(err);
                            self.plugin_registrations.remove(&id);
                            self.recompute_plugin_subscribed_events();
                        }
                    }
                }
                let _ = self
                    .settings_store
                    .save_json(KEY_INSTALLED_PLUGINS, &self.installed_plugins);
                true
            }
            RuntimeSignal::PluginTransportConnected {
                watched_channel_id,
                plugin_id,
                result,
            } => {
                match result {
                    Ok(conn_id) => {
                        if let Some(entry) =
                            self.active_plugin_transports.get_mut(&watched_channel_id)
                        {
                            entry.connection_id = Some(conn_id);
                            self.plugin_conn_index
                                .insert((plugin_id, conn_id), watched_channel_id.clone());
                        } else if let Some(host) = self.plugin_host.clone() {
                            self.tokio_rt.spawn(async move {
                                let _ = host.disconnect_transport(&plugin_id, conn_id).await;
                            });
                        }
                    }
                    Err(err) => {
                        self.active_plugin_transports.remove(&watched_channel_id);
                        self.connection_states.insert(
                            watched_channel_id,
                            PlatformConnectionState {
                                platform: Platform::Plugin,
                                status: PlatformStatus::Error,
                                error: Some(err),
                                mode: ConnectionMode::Anonymous,
                                channel_login: None,
                                channel_id: None,
                            },
                        );
                    }
                }
                true
            }
            RuntimeSignal::PluginAddSystemMessage { channel, text } => {
                self.ingest_plugin_system_message(&channel, &text)
            }
            RuntimeSignal::PluginSendMessage { channel, text } => {
                self.dispatch_plugin_host_send(&channel, &text);
                false
            }
            RuntimeSignal::PluginCommandFinished { command, result } => {
                if let Err(err) = result {
                    self.push_toast(format!("/{command}: {err}"), true);
                }
                true
            }
            RuntimeSignal::PluginEvent(ev) => match ev {
                PluginHostEvent::Fatal { plugin_id, error } => {
                    if let Some(rec) = self
                        .installed_plugins
                        .iter_mut()
                        .find(|p| p.id == plugin_id)
                    {
                        rec.status = "error".to_string();
                        rec.error = Some(error);
                    }
                    self.teardown_plugin_runtime_state(&plugin_id);
                    true
                }
                PluginHostEvent::Exited { plugin_id } => {
                    if let Some(rec) = self
                        .installed_plugins
                        .iter_mut()
                        .find(|p| p.id == plugin_id)
                        && rec.status == "running"
                    {
                        rec.status = if rec.enabled { "stopped" } else { "disabled" }.to_string();
                    }
                    self.teardown_plugin_runtime_state(&plugin_id);
                    true
                }
                PluginHostEvent::TransportMessage {
                    plugin_id,
                    connection_id,
                    message,
                } => self.ingest_plugin_transport_message(&plugin_id, connection_id, message),
                PluginHostEvent::TransportStatus {
                    plugin_id,
                    connection_id,
                    status,
                } => self.apply_plugin_transport_status(&plugin_id, connection_id, status),
            },
            RuntimeSignal::SystemFontsLoaded(fonts) => {
                self.system_fonts = fonts;
                self.system_fonts_loaded = true;
                true
            }
            RuntimeSignal::StreamingProcessDetected(running) => {
                if self.streaming_process_detected != running {
                    self.streaming_process_detected = running;
                    true
                } else {
                    false
                }
            }
            RuntimeSignal::AutoModStatusUpdated { message_id, status } => {
                self.update_automod_status(&message_id, &status)
            }
            RuntimeSignal::PaintLayerImageLoaded { url, bitmap } => {
                self.paint_cache.register_layer_image(url, bitmap);
                self.paint_cache.clear();
                true
            }
            RuntimeSignal::ActivePollUpdated { channel_key, poll } => match poll {
                Some(p) => {
                    let changed = self
                        .active_polls
                        .get(&channel_key)
                        .is_none_or(|prev| prev.id != p.id || prev.status != p.status);
                    self.active_polls.insert(channel_key, p);
                    changed
                }
                None => self.active_polls.remove(&channel_key).is_some(),
            },
            RuntimeSignal::ActivePredictionUpdated {
                channel_key,
                prediction,
            } => match prediction {
                Some(p) => {
                    let changed = self
                        .active_predictions
                        .get(&channel_key)
                        .is_none_or(|prev| prev.id != p.id || prev.status != p.status);
                    self.active_predictions.insert(channel_key, p);
                    changed
                }
                None => self.active_predictions.remove(&channel_key).is_some(),
            },
        }
    }

    fn handle_platform_event(&mut self, event: PlatformRuntimeEvent) -> bool {
        match event {
            PlatformRuntimeEvent::ChatMessage(msg) | PlatformRuntimeEvent::Notice(msg) => {
                self.ingest_message_inner(*msg, true)
            }
            PlatformRuntimeEvent::ChatBatch(batch) => {
                let mut any_visible = false;
                for msg in batch {
                    if self.ingest_message_inner(msg, false) {
                        any_visible = true;
                    }
                }
                any_visible
            }
            PlatformRuntimeEvent::ChatEvent(ev) => {
                if let Some(overlay) = &self.overlay_server {
                    overlay.push_event(*ev);
                }
                false
            }
            PlatformRuntimeEvent::RoomState {
                platform,
                channel_id,
                state,
            } => {
                let norm = platform.normalize_channel_id(&channel_id);
                let visible = self.is_channel_currently_visible(platform, &norm);
                let changed = self.room_states.get(&(platform, norm.clone())) != Some(&state);
                if changed {
                    self.room_states.insert((platform, norm), state);
                }
                changed && visible
            }
            PlatformRuntimeEvent::Moderation(outcome) => {
                let norm = outcome.platform.normalize_channel_id(&outcome.channel_id);
                let visible = self.is_channel_currently_visible(outcome.platform, &norm);
                self.apply_moderation_outcome(outcome);
                visible
            }
            PlatformRuntimeEvent::ConnectionState {
                owner_id, state, ..
            } => {
                let changed = self.connection_states.get(&owner_id) != Some(&state);
                if changed {
                    self.connection_states.insert(owner_id, state);
                }
                changed
            }
            PlatformRuntimeEvent::StreamStatuses(statuses) => {
                let mut any_changed = false;
                for status in statuses {
                    let norm = status.platform.normalize_channel_id(&status.channel_id);
                    let key = (status.platform, norm);
                    if self.stream_statuses.get(&key) != Some(&status) {
                        self.stream_statuses.insert(key, status);
                        any_changed = true;
                    }
                }
                if any_changed {
                    self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
                }
                any_changed
            }
            PlatformRuntimeEvent::DeviceCode(prompt) => {
                self.pending_device_code = Some(prompt.clone());
                self.pending_callbacks
                    .push_back(UiRuntimeCallback::DeviceCodeOpened(prompt));
                true
            }
            PlatformRuntimeEvent::AutoModHeld(held) => {
                let norm = Platform::Twitch.normalize_channel_id(&held.channel_slug);
                let visible = self.is_channel_currently_visible(Platform::Twitch, &norm);
                self.ingest_automod_held(*held);
                visible
            }
            PlatformRuntimeEvent::Whisper(whisper) => {
                self.whispers.push(*whisper);
                if self.whispers.len() > 200 {
                    let excess = self.whispers.len() - 200;
                    self.whispers.drain(0..excess);
                }
                true
            }
            PlatformRuntimeEvent::PinnedMessage {
                platform,
                channel_id,
                pinned,
            } => {
                let norm = platform.normalize_channel_id(&channel_id);
                let visible = self.is_channel_currently_visible(platform, &norm);
                let buf_key = channel_buffer_key(platform, &norm);
                if let Some(pin) = pinned {
                    let changed = self.pinned_messages.get(&buf_key) != Some(&pin);
                    self.pinned_messages.insert(buf_key, pin);
                    changed && visible
                } else {
                    self.pinned_messages.remove(&buf_key).is_some() && visible
                }
            }
        }
    }

    fn handle_seventv_event(&mut self, event: SevenTvEventOutput) -> bool {
        match event {
            SevenTvEventOutput::CatalogUpdated {
                platform,
                channel_id,
                emotes,
            } => {
                self.cosmetics.set_channel_emotes_shared(
                    platform,
                    &channel_id,
                    EmoteProvider::SevenTv,
                    emotes,
                );
                false
            }
            SevenTvEventOutput::Notice(notice) => {
                let msg = notice.to_chat_message(
                    format!("7tv-{}", Uuid::new_v4()),
                    Utc::now().timestamp_millis(),
                );
                self.ingest_message_inner(msg, false)
            }
            SevenTvEventOutput::Connected { .. } | SevenTvEventOutput::Disconnected => false,
        }
    }

    /// Full ingestion pipeline: Cosmetics enrichment -> RulesEngine -> Similarity (R9K) ->
    /// Pre-tokenization ONCE -> Bounded channel & Home buffers -> Unread/Mentions -> Persistence/Overlay/Notifications.
    pub fn ingest_message(&mut self, raw: NormalizedChatMessage, is_live: bool) {
        let _ = self.ingest_message_inner(raw, is_live);
    }

    fn ingest_message_inner(&mut self, mut raw: NormalizedChatMessage, is_live: bool) -> bool {
        raw.channel_id = raw.platform.normalize_channel_id(&raw.channel_id);
        raw.timestamp_ms = normalize_unix_timestamp_ms(raw.timestamp_ms);

        // Seed or hydrate author avatar URLs across SQLite history and live IRC traffic.
        let incoming_avatar = raw
            .author
            .avatar_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if let Some(url) = incoming_avatar {
            raw.author.avatar_url = Some(url.clone());
            if !raw.author.id.is_empty() {
                self.remember_resolved_avatar(raw.platform, &raw.author.id, &url);
            }
        } else {
            raw.author.avatar_url = None;
            let cached_avatar = (!raw.author.id.is_empty())
                .then(|| {
                    self.resolved_avatars
                        .get(&(raw.platform, raw.author.id.clone()))
                        .cloned()
                })
                .flatten()
                .or_else(|| {
                    raw.author
                        .username
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .and_then(|u| {
                            self.author_appearances
                                .get(&(raw.platform, u.to_ascii_lowercase()))
                                .and_then(|a| a.avatar_url.clone())
                        })
                })
                .or_else(|| {
                    (!raw.author.display_name.is_empty())
                        .then(|| {
                            self.author_appearances
                                .get(&(raw.platform, raw.author.display_name.to_ascii_lowercase()))
                                .and_then(|a| a.avatar_url.clone())
                        })
                        .flatten()
                });
            if let Some(url) = cached_avatar {
                raw.author.avatar_url = Some(url);
            }
        }

        if raw.kind != MessageKind::System && !raw.author.display_name.is_empty() {
            self.record_author_appearance(
                raw.platform,
                (!raw.author.id.is_empty()).then_some(raw.author.id.as_str()),
                raw.author.username.as_deref(),
                &raw.author.display_name,
                raw.author.color.as_deref(),
                raw.author.avatar_url.as_deref(),
            );
        }

        // Hydrate any unresolved Twitch badges (e.g. from persisted SQLite messages) from the
        // coordinator's hydrated TwitchBadgeCatalog before enrichment.
        if raw.platform == Platform::Twitch {
            let badges_catalog = self.coordinator.badges();
            for badge in &mut raw.author.badges {
                if badge.image_url.is_none() {
                    let resolved =
                        badges_catalog.resolve(&raw.channel_id, &badge.id, &badge.badge_type);
                    if resolved.image_url.is_some() {
                        badge.image_url = resolved.image_url;
                        badge.text = resolved.text;
                        badge.description = resolved.description;
                    }
                }
            }
        }

        // 1. Cosmetics enrichment (provider emotes, personal emotes, badges, FFZ overrides).
        let enriched = self.cosmetics.enrich_message(&raw);

        // 2. Rules classification (self-ping, highlights, ignores, text replacements).
        let channel_live = self
            .stream_statuses
            .get(&(enriched.platform, enriched.channel_id.clone()))
            .map(|s| s.is_live);
        let filter_ctx = FilterContext {
            channel_name: Some(enriched.channel_id.clone()),
            channel_live,
            channel_watching: Some(self.watched_channels.iter().any(|w| {
                w.platform == enriched.platform
                    && w.platform.normalize_channel_id(&w.channel_slug) == enriched.channel_id
            })),
            ..FilterContext::default()
        };
        let classification = self.rules_engine.classify(&enriched, &filter_ctx);

        let (classified_msg, row_classification) = classification.into_parts();

        // 3. R9K similarity classification.
        let similarity = self.similarity.classify_incoming(&classified_msg);
        if similarity.similar && self.prefs.message_similarity.hide_similar {
            return false;
        }

        // 4. Pre-tokenize ONCE at ingestion time (never re-tokenized per frame).
        let tok_opts = TokenizeOptions {
            zero_width: self.prefs.emote_preferences.zero_width,
            modifiers: self.prefs.emote_preferences.modifiers,
        };
        let tokens = build_message_tokens(&classified_msg, tok_opts);
        let preview_urls: Arc<[String]> = if classified_msg.text.contains("http") {
            extract_candidate_preview_urls(&classified_msg.text).into()
        } else {
            Arc::from([])
        };
        let ts_fmt = self.effective_app_settings().timestamp_format;
        let display_cache = RowDisplayCache::with_timestamp(classified_msg.timestamp_ms, ts_fmt);

        let mention_flag = row_classification.mention;
        let sound_flag = row_classification.sound;
        let flash_flag = row_classification.flash;

        // Share ONE Arc<EnrichedChatRow> across channel buffer & Home (1x in RAM, never 3x!).
        let row = Arc::new(EnrichedChatRow {
            row_key: self.alloc_row_key(),
            message: classified_msg,
            tokens,
            classification: row_classification,
            similarity,
            moderation: None,
            translated_text: None,
            automod_held: None,
            donation: None,
            preview_urls,
            display_cache,
        });

        let chan_key = channel_buffer_key(row.message.platform, &row.message.channel_id);
        let inserted_channel =
            self.push_row_to_buffer(&chan_key, Arc::clone(&row), WATCHED_BUFFER_CAPACITY);

        // Also mirror into Home buffer if this is a saved home channel or active account's channel.
        let is_home_channel = self.is_home_channel(row.message.platform, &row.message.channel_id);
        let inserted_home = if is_home_channel {
            self.push_row_to_buffer(HOME_TAB_ID, Arc::clone(&row), HOME_BUFFER_CAPACITY)
        } else {
            false
        };

        if !inserted_channel && !inserted_home {
            return false;
        }

        // Record recent author for `@mention` autocomplete and avatar lookup.
        if row.message.kind != MessageKind::System && !row.message.author.display_name.is_empty() {
            self.record_recent_author(&chan_key, &row.message);
            if is_home_channel {
                self.record_recent_author(HOME_TAB_ID, &row.message);
            }
        }

        let mut tab_bar_visually_changed = false;
        if is_live {
            // Update tab unread / mention counters for non-active tabs.
            tab_bar_visually_changed = self.update_tab_counters(&row);

            // Persist to SQLite batch writer & file logger.
            self.batch_writer.enqueue(row.message.clone());
            self.file_logger.enqueue_with_default_dir(
                &row.message,
                &self.prefs.chat_logging,
                Some(&self.config.chat_logs_dir),
            );

            // Broadcast Home channel messages to OBS browser overlay.
            if is_home_channel && let Some(overlay) = &self.overlay_server {
                overlay.push_message(row.message.clone());
            }

            // Forward live non-local-system messages to subscribed plugins (zero-cost when inactive).
            if (self.plugin_subscribed_events & PLUGIN_EV_MESSAGE) != 0
                && row.message.kind != MessageKind::System
                && let Some(host) = self.plugin_host.clone()
            {
                let payload = serde_json::json!({
                    "channel": {
                        "platform": row.message.platform.as_str(),
                        "id": row.message.channel_id,
                        "name": row.message.channel_id,
                    },
                    "id": row.message.id,
                    "author": {
                        "id": row.message.author.id,
                        "name": row.message.author.display_name,
                        "username": row.message.author.username,
                        "color": row.message.author.color,
                    },
                    "text": row.message.text,
                    "timestamp": row.message.timestamp_ms,
                    "type": match row.message.kind {
                        MessageKind::Action => "action",
                        MessageKind::System => "system",
                        MessageKind::Message => "message",
                    },
                });
                self.tokio_rt.spawn(async move {
                    host.emit_event("message", payload).await;
                });
            }

            // Auto-translate incoming live messages when enabled globally or per channel.
            if row.message.kind != MessageKind::System && !row.message.text.trim().is_empty() {
                let is_self_author =
                    self.active_accounts
                        .get(&row.message.platform)
                        .is_some_and(|acc| {
                            (!acc.platform_user_id.is_empty()
                                && acc.platform_user_id == row.message.author.id)
                                || row
                                    .message
                                    .author
                                    .username
                                    .as_deref()
                                    .is_some_and(|u| u.eq_ignore_ascii_case(&acc.username))
                        });
                let resolved_tr = crate::integrations::resolve_channel_translation(
                    &self.prefs.translation,
                    row.message.platform,
                    &row.message.channel_id,
                );
                if !is_self_author && resolved_tr.auto_incoming && self.network_enabled {
                    self.translate_message(&row.message);
                }
            }

            // Trigger OS taskbar attention flash if a highlight rule requests it while unfocused.
            if flash_flag && similarity.trigger_highlights && !self.window_focused {
                self.pending_taskbar_flash = true;
            }

            // Dispatch desktop/sound notification if highlight/mention triggered.
            if (mention_flag || sound_flag) && similarity.trigger_highlights && self.network_enabled
            {
                let dispatcher = Arc::clone(&self.notifications);
                let prefs = self.prefs.notifications.clone();
                let streamer = self.prefs.streamer_mode.clone();
                let window_focused = self.window_focused;
                let msg = row.message.clone();
                let author_label = if msg.author.display_name.trim().is_empty() {
                    msg.author.username.as_deref().unwrap_or("Unknown")
                } else {
                    msg.author.display_name.as_str()
                };
                let title = format!("{author_label} in #{}", msg.channel_id);
                let body = msg.text.clone();
                let play_sound = sound_flag && prefs.sound_enabled;
                let streamer_active = self.is_streamer_mode_active();
                let avatar_resolver = self.avatar_resolver.clone();
                let twitch_auth = self.twitch_auth_context();
                let ui_tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                self.tokio_rt.spawn(async move {
                    let author_name = msg
                        .author
                        .username
                        .as_deref()
                        .unwrap_or(&msg.author.display_name);
                    let check_ctx = NotificationContext {
                        platform: msg.platform,
                        channel_id: &msg.channel_id,
                        message_id: (!msg.id.is_empty()).then_some(msg.id.as_str()),
                        author_name,
                        author_badges: &msg.author.badges,
                        title: &title,
                        body: &body,
                        icon_path: None,
                        icon_image: None,
                        window_focused,
                        streamer_mode_active: streamer_active,
                        is_mention: mention_flag,
                        play_sound,
                    };
                    if !dispatcher.try_claim_dispatch(&check_ctx, &prefs, &streamer) {
                        return;
                    }

                    // Play audio alert immediately without waiting on avatar resolution/download.
                    let sound_fut = async {
                        if prefs.sound_enabled && play_sound {
                            let sound_path =
                                prefs.sound_path.as_deref().filter(|s| !s.trim().is_empty());
                            let _ = play_notification_sound(sound_path).await;
                        }
                    };

                    let desktop_fut = async {
                        if !prefs.desktop_enabled {
                            return;
                        }
                        let mut avatar_url = msg
                            .author
                            .avatar_url
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string);
                        if avatar_url.is_none() {
                            let lookup_id = match msg.platform {
                                Platform::Twitch => (!msg.author.id.trim().is_empty())
                                    .then(|| msg.author.id.clone())
                                    .or_else(|| msg.author.username.clone()),
                                Platform::Kick => msg.author.username.clone().or_else(|| {
                                    (!msg.author.display_name.is_empty())
                                        .then(|| msg.author.display_name.clone())
                                }),
                                _ => None,
                            };
                            if let Some(lookup_id) = lookup_id
                                && let Ok(Some(resolved)) = tokio::time::timeout(
                                    Duration::from_millis(1_500),
                                    avatar_resolver.resolve(
                                        msg.platform,
                                        &lookup_id,
                                        twitch_auth.as_ref(),
                                    ),
                                )
                                .await
                            {
                                if !msg.author.id.trim().is_empty() {
                                    Self::emit_signal_from_task(
                                        &ui_tx,
                                        &waker,
                                        RuntimeSignal::AvatarResolved {
                                            platform: msg.platform,
                                            user_id: msg.author.id.clone(),
                                            url: resolved.clone(),
                                        },
                                    );
                                }
                                avatar_url = Some(resolved);
                            }
                        }

                        let icon_image = match avatar_url.as_deref() {
                            Some(url) => dispatcher.fetch_notification_avatar(url).await,
                            None => None,
                        };

                        let target = NotificationTarget {
                            platform: msg.platform,
                            channel_id: msg.platform.normalize_channel_id(&msg.channel_id),
                            message_id: (!msg.id.is_empty()).then(|| msg.id.clone()),
                        };
                        let _ = dispatcher
                            .send_desktop_notification(
                                &title,
                                &body,
                                None,
                                icon_image.as_ref(),
                                Some(target),
                            )
                            .await;
                    };

                    tokio::join!(sound_fut, desktop_fut);
                });
            }
        }

        let channel_visible = (inserted_channel
            && self.is_channel_currently_visible(row.message.platform, &row.message.channel_id))
            || (inserted_home && self.is_buffer_key_visible(HOME_TAB_ID));
        channel_visible
            || (tab_bar_visually_changed && self.active_main_view == ActiveMainView::Chat)
    }

    fn sync_twitch_eventsub(&mut self) {
        if !self.network_enabled {
            return;
        }
        let Some(creds) = self.twitch_helix_credentials() else {
            self.eventsub_client = None;
            self.eventsub_account_id = None;
            self.eventsub_watched_channels.clear();
            return;
        };
        let active_uid = creds.user_id.clone();
        if self.eventsub_account_id.as_deref() != Some(active_uid.as_str()) {
            let (ev_tx, mut ev_rx) = mpsc::channel::<PlatformRuntimeEvent>(256);
            let tx = self.ui_tx.clone();
            let waker = Arc::clone(&self.waker);
            self.tokio_rt.spawn(async move {
                while let Some(ev) = ev_rx.recv().await {
                    Self::emit_signal_from_task(&tx, &waker, RuntimeSignal::PlatformEvent(ev));
                }
            });
            let client = {
                let _guard = self.tokio_rt.enter();
                Arc::new(TwitchEventSubClient::spawn(
                    self.config.endpoints.twitch_eventsub_ws_url.clone(),
                    self.coordinator.helix().clone(),
                    creds,
                    ev_tx,
                ))
            };
            self.eventsub_client = Some(client);
            self.eventsub_account_id = Some(active_uid);
            self.eventsub_watched_channels.clear();
        }

        let Some(client) = self.eventsub_client.clone() else {
            return;
        };
        let mut to_watch: Vec<(String, Option<String>)> = Vec::new();
        if let Some((slug, bid)) = self.home_twitch_channel()
            && self.eventsub_watched_channels.insert(slug.clone())
        {
            to_watch.push((slug, bid));
        }
        for wc in &self.watched_channels {
            if wc.platform == Platform::Twitch {
                let slug = Platform::Twitch.normalize_channel_id(&wc.channel_slug);
                if self.eventsub_watched_channels.insert(slug.clone()) {
                    to_watch.push((slug, None));
                }
            }
        }
        if !to_watch.is_empty()
            && let Some(creds) = self.twitch_helix_credentials()
        {
            let helix = self.coordinator.helix().clone();
            self.tokio_rt.spawn(async move {
                let missing_logins: Vec<String> = to_watch
                    .iter()
                    .filter(|(_, bid)| bid.as_deref().is_none_or(str::is_empty))
                    .map(|(slug, _)| slug.clone())
                    .collect();
                let mut resolved_ids: HashMap<String, String> = HashMap::new();
                if !missing_logins.is_empty()
                    && let Ok(users) = helix.get_users_by_login(&creds, &missing_logins).await
                {
                    for u in users {
                        resolved_ids.insert(u.login.to_ascii_lowercase(), u.id);
                    }
                }
                for (slug, bid_opt) in to_watch {
                    let bid = bid_opt
                        .filter(|id| !id.is_empty())
                        .or_else(|| resolved_ids.get(&slug.to_ascii_lowercase()).cloned());
                    if let Some(broadcaster_id) = bid {
                        client.watch_channel(&slug, &broadcaster_id).await;
                    }
                }
            });
        }
    }

    fn update_automod_status(&mut self, message_id: &str, status: &str) -> bool {
        let mut changed = false;
        for item in &mut self.automod_held {
            if item.message_id == message_id {
                item.status = status.to_string();
                changed = true;
            }
        }
        let target_id = format!("automod-{message_id}");
        let mut touched = Vec::new();
        for (buf_key, deque) in &mut self.channel_messages {
            let mut buf_changed = false;
            for row in deque.iter_mut() {
                if row.message.id == target_id
                    && let Some(held) = &row.automod_held
                    && held.status != status
                {
                    let mut_row = Arc::make_mut(row);
                    if let Some(h) = mut_row.automod_held.as_mut() {
                        h.status = status.to_string();
                    }
                    buf_changed = true;
                }
            }
            if buf_changed {
                touched.push(buf_key.clone());
                changed = true;
            }
        }
        for key in touched {
            self.bump_buffer_revision(&key);
        }
        changed
    }

    fn ingest_automod_held(&mut self, held: AutoModHeldEvent) {
        if let Some(existing) = self
            .automod_held
            .iter_mut()
            .find(|e| e.message_id == held.message_id)
        {
            existing.status = held.status.clone();
            if !held.text.is_empty() {
                existing.text = held.text.clone();
            }
            if !held.category.is_empty() {
                existing.category = held.category.clone();
            }
            self.update_automod_status(&held.message_id, &held.status);
            return;
        }
        self.automod_held.push(held.clone());
        if self.automod_held.len() > 100 {
            let excess = self.automod_held.len() - 100;
            self.automod_held.drain(0..excess);
        }

        let synthetic = NormalizedChatMessage {
            id: format!("automod-{}", held.message_id),
            local_twitch_echo_id: None,
            platform: Platform::Twitch,
            channel_id: Platform::Twitch.normalize_channel_id(&held.channel_slug),
            author: crate::model::ChatAuthor {
                id: held.user_id.clone(),
                username: Some(held.user_login.clone()),
                display_name: held.user_display_name.clone(),
                color: None,
                avatar_url: None,
                badges: Vec::new(),
            },
            text: held.text.clone(),
            emotes: Vec::new(),
            timestamp_ms: held.timestamp_ms,
            kind: MessageKind::System,
            metadata: None,
            reply: None,
            delivery: None,
        };
        let classification = RowClassification {
            hidden: false,
            placeholder: false,
            highlighted: true,
            mention: false,
            color: Some("#f59e0b".to_string()),
            sound: false,
            flash: false,
            matched_rules: Vec::new(),
        };
        let tokens = build_message_tokens(&synthetic, TokenizeOptions::default());
        let ts_fmt = self.effective_app_settings().timestamp_format;
        let display_cache = RowDisplayCache::with_timestamp(synthetic.timestamp_ms, ts_fmt);
        let chan_key = channel_buffer_key(Platform::Twitch, &synthetic.channel_id);
        let row = Arc::new(EnrichedChatRow {
            row_key: self.alloc_row_key(),
            message: synthetic,
            tokens,
            classification,
            similarity: MessageSimilarityFlags {
                similar: false,
                gray: false,
                trigger_highlights: false,
            },
            moderation: None,
            translated_text: None,
            automod_held: Some(held),
            donation: None,
            preview_urls: Arc::from([]),
            display_cache,
        });
        self.push_row_to_buffer(&chan_key, row, WATCHED_BUFFER_CAPACITY);
    }

    /// Ingests a direct or shared donation into `target_buffer` (`HOME_TAB_ID` or a watched
    /// channel buffer key), deduplicating up to `MAX_RECENT_DONATION_KEYS` recent donations.
    pub fn ingest_donation(&mut self, target_buffer: &str, entry: DonationChatEntry) -> bool {
        let dedup_key = format!(
            "{target_buffer}\ndonation:{}:{}",
            entry.provider.slug(),
            entry.id
        );
        if self.recent_donation_keys.contains(&dedup_key) {
            return false;
        }
        while self.recent_donation_keys.len() >= MAX_RECENT_DONATION_KEYS {
            let Some(oldest) = self.recent_donation_keys_order.pop_front() else {
                break;
            };
            self.recent_donation_keys.remove(&oldest);
        }
        self.recent_donation_keys.insert(dedup_key.clone());
        self.recent_donation_keys_order.push_back(dedup_key);

        let (platform, channel_id) = match target_buffer.split_once(':') {
            Some(("kick", slug)) => (Platform::Kick, slug.to_string()),
            Some(("twitch", slug)) => (Platform::Twitch, slug.to_string()),
            Some(("youtube", slug)) => (Platform::YouTube, slug.to_string()),
            Some(("vkplay", slug)) => (Platform::VkPlay, slug.to_string()),
            _ => (Platform::Twitch, entry.provider.slug().to_string()),
        };

        let amount_part = entry.amount_display();
        let trimmed_msg = entry.message.trim();
        let synthetic_text = if trimmed_msg.is_empty() {
            format!("Donated {amount_part}")
        } else {
            format!("Donated {amount_part} · {trimmed_msg}")
        };

        let synthetic = NormalizedChatMessage {
            id: format!("donation:{}:{}", entry.provider.slug(), entry.id),
            local_twitch_echo_id: None,
            platform,
            channel_id,
            author: crate::model::ChatAuthor {
                id: entry.username.clone(),
                username: Some(entry.username.clone()),
                display_name: entry.username.clone(),
                color: None,
                avatar_url: None,
                badges: Vec::new(),
            },
            text: synthetic_text,
            emotes: Vec::new(),
            timestamp_ms: entry.timestamp_ms,
            kind: MessageKind::System,
            metadata: None,
            reply: None,
            delivery: None,
        };

        let tokens = build_message_tokens(&synthetic, TokenizeOptions::default());
        let ts_fmt = self.effective_app_settings().timestamp_format;
        let display_cache = RowDisplayCache::with_timestamp(synthetic.timestamp_ms, ts_fmt);
        let row = Arc::new(EnrichedChatRow {
            row_key: self.alloc_row_key(),
            message: synthetic,
            tokens,
            classification: RowClassification::default(),
            similarity: MessageSimilarityFlags {
                similar: false,
                gray: false,
                trigger_highlights: false,
            },
            moderation: None,
            translated_text: None,
            automod_held: None,
            donation: Some(entry),
            preview_urls: Arc::from([]),
            display_cache,
        });

        let cap = if target_buffer == HOME_TAB_ID {
            HOME_BUFFER_CAPACITY
        } else {
            WATCHED_BUFFER_CAPACITY
        };
        self.push_row_to_buffer(target_buffer, row, cap)
    }

    fn apply_moderation_outcome(&mut self, outcome: ModerationOutcome) {
        let norm_channel = outcome.platform.normalize_channel_id(&outcome.channel_id);
        let chan_key = channel_buffer_key(outcome.platform, &norm_channel);
        let mut touched = Vec::new();
        for key in [chan_key.as_str(), HOME_TAB_ID] {
            let mut changed = false;
            if let Some(deque) = self.channel_messages.get_mut(key) {
                for row in deque.iter_mut() {
                    if row.message.platform != outcome.platform
                        || row.message.channel_id != norm_channel
                    {
                        continue;
                    }
                    let matches = match outcome.action {
                        ModerationAction::DeleteMessage => outcome
                            .message_id
                            .as_deref()
                            .is_some_and(|mid| mid == row.message.id),
                        ModerationAction::Timeout | ModerationAction::Ban => outcome
                            .target_user_id
                            .as_deref()
                            .is_some_and(|uid| uid == row.message.author.id),
                    };
                    if matches {
                        Arc::make_mut(row).moderation = Some(outcome.clone());
                        changed = true;
                    }
                }
            }
            if changed {
                touched.push(key.to_string());
            }
        }
        for key in touched {
            self.bump_buffer_revision(&key);
        }
        if let Some(overlay) = &self.overlay_server
            && self.is_home_channel(outcome.platform, &norm_channel)
        {
            match outcome.action {
                ModerationAction::DeleteMessage => {
                    if let Some(mid) = &outcome.message_id {
                        overlay.delete_message(mid);
                    }
                }
                ModerationAction::Timeout | ModerationAction::Ban => {
                    overlay.clear_user(outcome.target_user_id.as_deref().unwrap_or(""), "");
                }
            }
        }
    }

    /// Backfills `image_url`, `text`, and `description` from `self.coordinator.badges()` onto
    /// already-ingested Twitch rows whose badges lacked artwork at ingestion time.
    pub fn backfill_twitch_badges(&mut self, channel_filter: Option<&str>) -> usize {
        let badges_catalog = self.coordinator.badges().clone();
        let target_keys: Vec<String> = match channel_filter {
            Some(ch) => {
                let norm = Platform::Twitch.normalize_channel_id(ch);
                vec![
                    channel_buffer_key(Platform::Twitch, &norm),
                    HOME_TAB_ID.to_string(),
                ]
            }
            None => self.channel_messages.keys().cloned().collect(),
        };
        let norm_filter = channel_filter.map(|ch| Platform::Twitch.normalize_channel_id(ch));

        let mut updated_rows = 0usize;
        let mut touched_buffers = Vec::new();
        for buf_key in target_keys {
            let mut buffer_changed = false;
            if let Some(deque) = self.channel_messages.get_mut(&buf_key) {
                for row in deque.iter_mut() {
                    if row.message.platform != Platform::Twitch {
                        continue;
                    }
                    if let Some(ref f) = norm_filter
                        && row.message.channel_id != *f
                    {
                        continue;
                    }
                    let needs_backfill = row.message.author.badges.iter().any(|badge| {
                        badge.image_url.is_none()
                            && badges_catalog
                                .resolve(&row.message.channel_id, &badge.id, &badge.badge_type)
                                .image_url
                                .is_some()
                    });
                    if needs_backfill {
                        let ch_id = row.message.channel_id.clone();
                        let row_mut = Arc::make_mut(row);
                        for badge in &mut row_mut.message.author.badges {
                            if badge.image_url.is_none() {
                                let resolved =
                                    badges_catalog.resolve(&ch_id, &badge.id, &badge.badge_type);
                                if resolved.image_url.is_some() {
                                    badge.image_url = resolved.image_url;
                                    badge.text = resolved.text;
                                    badge.description = resolved.description;
                                }
                            }
                        }
                        buffer_changed = true;
                        updated_rows += 1;
                    }
                }
            }
            if buffer_changed {
                touched_buffers.push(buf_key);
            }
        }
        for key in touched_buffers {
            self.bump_buffer_revision(&key);
        }
        updated_rows
    }

    fn remember_resolved_avatar(&mut self, platform: Platform, user_id: &str, url: &str) {
        if user_id.is_empty() || url.trim().is_empty() {
            return;
        }
        let key = (platform, user_id.to_string());
        if let Some(existing) = self.resolved_avatars.get_mut(&key) {
            *existing = url.to_string();
            return;
        }
        while self.resolved_avatars.len() >= MAX_RESOLVED_AVATARS {
            let Some(oldest) = self.resolved_avatars_order.pop_front() else {
                break;
            };
            self.resolved_avatars.remove(&oldest);
        }
        self.resolved_avatars_order.push_back(key.clone());
        self.resolved_avatars.insert(key, url.to_string());
    }

    fn record_author_appearance(
        &mut self,
        platform: Platform,
        user_id: Option<&str>,
        username: Option<&str>,
        display_name: &str,
        color: Option<&str>,
        avatar_url: Option<&str>,
    ) {
        let clean_uid = user_id.filter(|s| !s.is_empty()).map(str::to_string);
        let clean_username = username.filter(|s| !s.is_empty()).map(str::to_string);
        let clean_color = color.filter(|s| !s.is_empty()).map(str::to_string);
        let clean_avatar = avatar_url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let mut keys = Vec::with_capacity(2);
        if let Some(ref uname) = clean_username {
            keys.push((platform, uname.to_ascii_lowercase()));
        }
        if !display_name.is_empty() {
            let disp_key = (platform, display_name.to_ascii_lowercase());
            if !keys.contains(&disp_key) {
                keys.push(disp_key);
            }
        }

        for key in keys {
            if let Some(existing) = self.author_appearances.get_mut(&key) {
                if clean_uid.is_some() {
                    existing.user_id = clean_uid.clone();
                }
                if clean_username.is_some() {
                    existing.username = clean_username.clone();
                }
                if !display_name.is_empty() {
                    existing.display_name = display_name.to_string();
                }
                if clean_color.is_some() {
                    existing.color = clean_color.clone();
                }
                if clean_avatar.is_some() {
                    existing.avatar_url = clean_avatar.clone();
                }
                continue;
            }
            while self.author_appearances.len() >= MAX_AUTHOR_APPEARANCES {
                let Some(oldest) = self.author_appearances_order.pop_front() else {
                    break;
                };
                self.author_appearances.remove(&oldest);
            }
            self.author_appearances_order.push_back(key.clone());
            self.author_appearances.insert(
                key,
                AuthorAppearance {
                    user_id: clean_uid.clone(),
                    username: clean_username.clone(),
                    display_name: display_name.to_string(),
                    color: clean_color.clone(),
                    avatar_url: clean_avatar.clone(),
                },
            );
        }
    }

    /// O(1) lookup of an `@mention` user's cached appearance (`color`, `avatar_url`, `display_name`).
    /// When `allow_network` is `true` and avatar/appearance is missing, schedules a bounded,
    /// deduplicated async lookup (60s negative retry, max 1,000 tracked) via Helix -> Backend -> IVR
    /// (Twitch) or Kick v2 channel API.
    pub fn lookup_or_request_mention_appearance(
        &mut self,
        platform: Platform,
        username: &str,
        allow_network: bool,
    ) -> Option<AuthorAppearance> {
        let norm = username.trim().trim_start_matches('@').to_ascii_lowercase();
        if norm.is_empty() {
            return None;
        }
        let mut found = self
            .author_appearances
            .get(&(platform, norm.clone()))
            .cloned();
        if let Some(ref mut appearance) = found
            && appearance.avatar_url.is_none()
            && let Some(ref uid) = appearance.user_id
            && let Some(url) = self.resolved_avatars.get(&(platform, uid.clone()))
        {
            appearance.avatar_url = Some(url.clone());
        }

        let needs_network =
            found.is_none() || found.as_ref().is_some_and(|a| a.avatar_url.is_none());
        if allow_network
            && needs_network
            && self.network_enabled
            && matches!(platform, Platform::Twitch | Platform::Kick)
        {
            let key = (platform, norm.clone());
            let should_request = match self.requested_mention_lookups.get(&key) {
                None => true,
                Some(None) => false,
                Some(Some(failed_at)) => failed_at.elapsed() >= NEGATIVE_RETRY_COOLDOWN,
            };
            if should_request {
                if self.requested_mention_lookups.len() >= MAX_MENTION_LOOKUPS {
                    self.requested_mention_lookups.clear();
                }
                self.requested_mention_lookups.insert(key, None);

                let resolver = self.avatar_resolver.clone();
                let twitch_auth = self
                    .twitch_auth_context()
                    .map(|a| (a.access_token, a.client_id));
                let query_login = norm;
                let tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                self.tokio_rt.spawn(async move {
                    match platform {
                        Platform::Twitch => {
                            let profile = resolver
                                .resolve_twitch_user_profile(
                                    &query_login,
                                    false,
                                    twitch_auth.as_ref(),
                                )
                                .await;
                            let (user_id, username, display_name, avatar_url) = match profile {
                                Some(p) => (
                                    Some(p.id),
                                    Some(p.login),
                                    Some(p.display_name),
                                    p.avatar_url,
                                ),
                                None => (None, None, None, None),
                            };
                            let resolved_any = user_id.is_some()
                                || avatar_url.as_deref().is_some_and(|s| !s.trim().is_empty());
                            let signal = RuntimeSignal::MentionUserResolved {
                                platform,
                                query_login,
                                user_id,
                                username,
                                display_name,
                                avatar_url,
                            };
                            if resolved_any {
                                Self::emit_signal_from_task(&tx, &waker, signal);
                            } else {
                                let _ = tx.send(signal);
                            }
                        }
                        Platform::Kick => {
                            let avatar_url =
                                resolver.resolve(Platform::Kick, &query_login, None).await;
                            let resolved_any =
                                avatar_url.as_deref().is_some_and(|s| !s.trim().is_empty());
                            let username = avatar_url.as_ref().map(|_| query_login.clone());
                            let signal = RuntimeSignal::MentionUserResolved {
                                platform,
                                query_login,
                                user_id: None,
                                username: username.clone(),
                                display_name: username,
                                avatar_url,
                            };
                            if resolved_any {
                                Self::emit_signal_from_task(&tx, &waker, signal);
                            } else {
                                let _ = tx.send(signal);
                            }
                        }
                        _ => {}
                    }
                });
            }
        }

        found
    }

    fn push_row_to_buffer(
        &mut self,
        buffer_key: &str,
        row: Arc<EnrichedChatRow>,
        capacity: usize,
    ) -> bool {
        let identity = chat_message_identity(
            row.message.platform,
            &row.message.channel_id,
            &row.message.id,
        );
        let identities = self
            .channel_identities
            .entry(buffer_key.to_string())
            .or_default();

        // If a real Twitch PRIVMSG arrives matching an existing local echo (either by exact
        // Twitch `id` or a synthetic `local-echo-...` row within 5s), upgrade that row in-place
        // so there are never duplicate rows and native IRC tags/emotes are preserved.
        let is_real_twitch_msg = row.message.platform == Platform::Twitch
            && row.message.local_twitch_echo_id.is_none()
            && !row.message.id.starts_with("local-echo-");
        let is_synthetic_local_echo =
            row.message.platform == Platform::Twitch && row.message.id.starts_with("local-echo-");

        if is_real_twitch_msg && let Some(deque) = self.channel_messages.get_mut(buffer_key) {
            if identities.contains(&identity) {
                if let Some(pos) = deque.iter().rposition(|r| {
                    r.message.platform == Platform::Twitch
                        && r.message.channel_id == row.message.channel_id
                        && r.message.id == row.message.id
                        && r.message.local_twitch_echo_id.is_some()
                }) {
                    let preserved_key = deque[pos].row_key;
                    let mut upgraded = (*row).clone();
                    upgraded.row_key = preserved_key;
                    replace_row_chronologically(deque, pos, Arc::new(upgraded));
                    self.bump_buffer_revision(buffer_key);
                    return true;
                }
                return false;
            }

            if let Some(pos) = deque.iter().rposition(|r| {
                r.message.platform == Platform::Twitch
                    && r.message.id.starts_with("local-echo-")
                    && matches_twitch_local_echo(&r.message, &row.message)
            }) {
                let old_echo = &deque[pos];
                let old_identity = chat_message_identity(
                    old_echo.message.platform,
                    &old_echo.message.channel_id,
                    &old_echo.message.id,
                );
                let preserved_key = old_echo.row_key;
                identities.remove(&old_identity);
                identities.insert(identity);
                let mut upgraded = (*row).clone();
                upgraded.row_key = preserved_key;
                replace_row_chronologically(deque, pos, Arc::new(upgraded));
                self.bump_buffer_revision(buffer_key);
                return true;
            }
        }

        // Conversely, if a synthetic `local-echo-...` arrives after its matching real Twitch
        // PRIVMSG (live race or SQLite reload under clock skew), drop the duplicate echo.
        if is_synthetic_local_echo
            && let Some(deque) = self.channel_messages.get(buffer_key)
            && deque.iter().rev().any(|r| {
                r.message.platform == Platform::Twitch
                    && r.message.local_twitch_echo_id.is_none()
                    && !r.message.id.starts_with("local-echo-")
                    && matches_twitch_local_echo(&r.message, &row.message)
            })
        {
            return false;
        }

        if identities.contains(&identity) {
            return false;
        }
        let deque = self
            .channel_messages
            .entry(buffer_key.to_string())
            .or_insert_with(|| VecDeque::with_capacity(capacity));

        // When a bounded buffer is already full, ignore incoming historical messages strictly
        // older than the oldest retained row instead of evicting newer messages.
        if deque.len() >= capacity
            && deque
                .front()
                .is_some_and(|oldest| row.message.timestamp_ms < oldest.message.timestamp_ms)
        {
            return false;
        }

        identities.insert(identity);
        let mut evicted_authors: Vec<(Platform, String)> = Vec::new();
        while deque.len() >= capacity {
            if let Some(evicted) = deque.pop_front() {
                let evicted_key = chat_message_identity(
                    evicted.message.platform,
                    &evicted.message.channel_id,
                    &evicted.message.id,
                );
                identities.remove(&evicted_key);
                if !evicted.message.author.id.is_empty() {
                    evicted_authors
                        .push((evicted.message.platform, evicted.message.author.id.clone()));
                }
            }
        }
        let new_author = (!row.message.author.id.is_empty())
            .then(|| (row.message.platform, row.message.author.id.clone()));
        if deque
            .back()
            .is_some_and(|last| row.message.timestamp_ms < last.message.timestamp_ms)
        {
            let pos = deque.partition_point(|r| r.message.timestamp_ms <= row.message.timestamp_ms);
            deque.insert(pos, row);
        } else {
            deque.push_back(row);
        }

        // Remove `buffer_key` from evicted authors if they no longer appear in `deque`.
        for (ev_platform, ev_uid) in evicted_authors {
            let still_present = deque
                .iter()
                .any(|r| r.message.platform == ev_platform && r.message.author.id == ev_uid);
            if !still_present {
                let key = (ev_platform, ev_uid);
                let mut became_empty = false;
                if let Some(set) = self.author_channels.get_mut(&key) {
                    set.remove(buffer_key);
                    became_empty = set.is_empty();
                }
                if became_empty {
                    self.author_channels.remove(&key);
                }
            }
        }

        if let Some(author_key) = new_author {
            if !self.author_channels.contains_key(&author_key) {
                while self.author_channels.len() >= MAX_AUTHOR_CHANNELS {
                    let Some(oldest) = self.author_channels_order.pop_front() else {
                        break;
                    };
                    self.author_channels.remove(&oldest);
                }
                self.author_channels_order.push_back(author_key.clone());
            }
            self.author_channels
                .entry(author_key)
                .or_default()
                .insert(buffer_key.to_string());
        }
        self.bump_buffer_revision(buffer_key);
        true
    }

    fn record_recent_author(&mut self, buffer_key: &str, message: &NormalizedChatMessage) {
        let list = self
            .recent_authors
            .entry(buffer_key.to_string())
            .or_default();
        if let Some(existing) = list
            .iter_mut()
            .find(|a| a.platform == message.platform && a.user_id == message.author.id)
        {
            existing.display_name = message.author.display_name.clone();
            if message.author.color.is_some() {
                existing.color = message.author.color.clone();
            }
            if message.author.avatar_url.is_some() {
                existing.avatar_url = message.author.avatar_url.clone();
            }
            return;
        }
        list.push(AuthorEntry {
            platform: message.platform,
            user_id: message.author.id.clone(),
            username: message.author.username.clone(),
            display_name: message.author.display_name.clone(),
            color: message.author.color.clone(),
            avatar_url: message.author.avatar_url.clone(),
        });
        if list.len() > 250 {
            list.remove(0);
        }
    }

    /// Lazily resolves avatar URL, 7TV user cosmetics (paints/badge/personal emotes), and
    /// community badges ONLY for authors whose rows are currently rendered in a visible pane,
    /// deduplicated per `(platform, author_id)` with 60s retry after failures and zero heap
    /// allocation on repeat frames.
    pub fn request_visible_row_author_metadata(&mut self, message: &NormalizedChatMessage) {
        if !self.network_enabled
            || message.author.id.is_empty()
            || !matches!(message.platform, Platform::Twitch | Platform::Kick)
        {
            return;
        }

        let platform = message.platform;
        let author_id = message.author.id.as_str();

        // 1. Avatar URL resolution (if missing on message and not in-flight/succeeded/within 60s cooldown)
        let should_request_avatar = message.author.avatar_url.is_none()
            && match self
                .requested_author_avatars
                .get(&platform)
                .and_then(|map| map.get(author_id))
            {
                None => true,
                Some(None) => false,
                Some(Some(failed_at)) => failed_at.elapsed() >= NEGATIVE_RETRY_COOLDOWN,
            };
        if should_request_avatar {
            let map = self.requested_author_avatars.entry(platform).or_default();
            if map.len() > 10_000 {
                map.clear();
            }
            map.insert(author_id.into(), None);

            let resolver = self.avatar_resolver.clone();
            let user_id = author_id.to_string();
            let tx = self.ui_tx.clone();
            let waker = Arc::clone(&self.waker);
            let twitch_auth = self.twitch_auth_context();
            self.tokio_rt.spawn(async move {
                let resolved = resolver
                    .resolve(platform, &user_id, twitch_auth.as_ref())
                    .await;
                let url = resolved.unwrap_or_default();
                let signal = RuntimeSignal::AvatarResolved {
                    platform,
                    user_id,
                    url: url.clone(),
                };
                if url.is_empty() {
                    let _ = tx.send(signal);
                } else {
                    Self::emit_signal_from_task(&tx, &waker, signal);
                }
            });
        }

        // 2. 7TV user cosmetics (paint + active badge + personal emotes) & Twitch provider/community badges
        let should_request_cosmetics = match self
            .requested_author_cosmetics
            .get(&platform)
            .and_then(|map| map.get(author_id))
        {
            None => true,
            Some(None) => false,
            Some(Some(failed_at)) => failed_at.elapsed() >= NEGATIVE_RETRY_COOLDOWN,
        };
        if should_request_cosmetics {
            let map = self.requested_author_cosmetics.entry(platform).or_default();
            if map.len() > 10_000 {
                map.clear();
            }
            map.insert(author_id.into(), None);

            if self
                .cosmetics
                .get_user_cosmetics(platform, author_id)
                .is_none()
            {
                let stv = self.seventv_client.clone();
                let providers = self.emote_providers.clone();
                let community_prefs = self.prefs.emote_preferences.community_badges.clone();
                let user_id = author_id.to_string();
                let username = message.author.username.clone();
                let badges_enabled = self.prefs.emote_preferences.badges;
                let personal_enabled = self.prefs.emote_preferences.personal;
                let tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                self.tokio_rt.spawn(async move {
                    let (cosmetics, provider_badges) =
                        tokio::join!(stv.fetch_user_cosmetics(platform, &user_id, false), async {
                            if platform == Platform::Twitch && badges_enabled {
                                providers
                                    .get_provider_and_community_badges(
                                        platform,
                                        &user_id,
                                        username.as_deref(),
                                        &community_prefs,
                                        badges_enabled,
                                    )
                                    .await
                            } else {
                                Vec::new()
                            }
                        });
                    let personal_set_id = cosmetics.personal_emote_set_id.clone();
                    let has_visible_cosmetics =
                        !cosmetics.badges.is_empty() || cosmetics.paint.is_some();
                    let cos_signal = RuntimeSignal::UserCosmeticsLoaded {
                        platform,
                        user_id: user_id.clone(),
                        cosmetics,
                    };
                    if has_visible_cosmetics {
                        Self::emit_signal_from_task(&tx, &waker, cos_signal);
                    } else {
                        let _ = tx.send(cos_signal);
                    }
                    if !provider_badges.is_empty() {
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::UserProviderBadgesLoaded {
                                platform,
                                user_id: user_id.clone(),
                                badges: provider_badges,
                            },
                        );
                    }
                    if personal_enabled
                        && let Some(set_id) = personal_set_id.as_deref().filter(|s| !s.is_empty())
                        && let Ok((_, emotes)) = stv
                            .fetch_emote_set_by_id(set_id, EmoteSource::Personal)
                            .await
                        && !emotes.is_empty()
                    {
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::UserPersonalEmotesLoaded {
                                platform,
                                user_id,
                                emotes,
                            },
                        );
                    }
                });
            }
        }
    }

    fn update_tab_counters(&mut self, row: &EnrichedChatRow) -> bool {
        if row.message.kind == MessageKind::System {
            return false;
        }
        if !self.prefs.app_settings.show_twitch_join_part
            && row
                .message
                .metadata
                .as_ref()
                .and_then(|m| m.twitch_notice.as_ref())
                .is_some_and(|n| matches!(n.kind, NoticeKind::Join | NoticeKind::Part))
        {
            return false;
        }
        let Some(tabs) = self
            .channel_to_tabs
            .get(&row.message.platform)
            .and_then(|per_chan| per_chan.get(row.message.channel_id.as_str()))
        else {
            return false;
        };

        let mut newly_lit_tabs: Vec<String> = Vec::new();
        let mut visual_changed = false;
        for tab_id in tabs {
            if tab_id == &self.active_tab_id {
                continue;
            }
            let unread = self.tab_unread.entry(tab_id.clone()).or_insert(0);
            if *unread == 0 {
                visual_changed = true;
                newly_lit_tabs.push(tab_id.clone());
            }
            *unread += 1;
            if row.classification.mention {
                *self.tab_mentions.entry(tab_id.clone()).or_insert(0) += 1;
                visual_changed = true;
            }
        }
        if !newly_lit_tabs.is_empty()
            && let Ok(mut filter) = self.visible_wake_filter.write()
        {
            for tid in newly_lit_tabs {
                filter.unread_lit_tabs.insert(tid);
            }
        }
        if visual_changed {
            self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
        }
        visual_changed
    }

    pub fn is_home_channel(&self, platform: Platform, channel_slug: &str) -> bool {
        if platform == Platform::Plugin {
            return self.prefs.home_plugin_channels.iter().any(|wid| {
                self.watched_channel_by_id(wid).is_some_and(|wc| {
                    wc.is_plugin_transport() && wc.buffer_channel_id() == channel_slug
                })
            });
        }
        let norm = platform.normalize_channel_id(channel_slug);
        if self.saved_home_channels.get(&platform).is_some_and(|list| {
            list.iter()
                .any(|s| platform.normalize_channel_id(s) == norm)
        }) {
            return true;
        }
        self.active_accounts
            .get(&platform)
            .is_some_and(|acc| platform.normalize_channel_id(&acc.username) == norm)
    }

    fn alloc_row_key(&mut self) -> u64 {
        let k = self.next_row_key;
        self.next_row_key = self.next_row_key.saturating_add(1);
        k
    }

    pub fn is_streamer_mode_active(&self) -> bool {
        match self.prefs.streamer_mode.mode {
            crate::model::StreamerMode::On => true,
            crate::model::StreamerMode::Off => false,
            crate::model::StreamerMode::Auto => {
                self.streaming_process_detected
                    || self.obs_snapshot.as_ref().is_some_and(|s| s.stream.active)
            }
        }
    }

    pub fn take_pending_taskbar_flash(&mut self) -> bool {
        std::mem::take(&mut self.pending_taskbar_flash)
    }

    pub fn push_toast(&mut self, text: String, is_error: bool) {
        self.toast_notice = Some(ToastNotice {
            text,
            is_error,
            expires_at: Instant::now() + Duration::from_secs(4),
        });
        self.wake_ui();
    }

    pub fn reload_accounts(&mut self) {
        self.accounts = self.account_store.find_all().unwrap_or_default();
        self.active_accounts = self
            .account_store
            .find_all_active()
            .unwrap_or_default()
            .into_iter()
            .map(|a| (a.platform, a))
            .collect();
        self.seed_avatars_from_accounts();
        self.rebuild_rules_engine();
        self.rebuild_tab_channel_index();
        self.maybe_discover_twitch_client_id();
        self.sync_donation_share_identities();
        self.sync_status_targets();
        *self.last_synced_watched_ids.borrow_mut() = None;
        self.refresh_user_twitch_emotes(None, false);
    }

    /// Refreshes the active Twitch account's user emote catalog (`/chat/emotes/user`) in the
    /// background, and optionally reloads a specific Twitch channel's emotes afterwards (e.g.
    /// right after redeeming a Channel Points emote reward).
    pub fn refresh_user_twitch_emotes(&mut self, channel_slug: Option<&str>, force: bool) {
        if !self.network_enabled {
            return;
        }
        let Some(auth) = self.twitch_auth_context() else {
            return;
        };
        let Some(uid) = self
            .active_accounts
            .get(&Platform::Twitch)
            .map(|a| a.platform_user_id.clone())
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        if force {
            self.emote_providers.invalidate_twitch_user_emotes(&uid);
        }
        let providers = self.emote_providers.clone();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        let reload_slug = channel_slug
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| Platform::Twitch.normalize_channel_id(s));

        self.tokio_rt.spawn(async move {
            if let Ok(user_twitch_emotes) =
                providers.fetch_twitch_user_emotes(&auth, &uid, force).await
            {
                Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::UserTwitchEmotesLoaded {
                        user_id: uid,
                        emotes: user_twitch_emotes.iter().cloned().map(Arc::new).collect(),
                    },
                );
            }
        });

        if let Some(slug) = reload_slug {
            self.reload_channel_emotes(Platform::Twitch, &slug);
        }
    }

    pub fn rebuild_rules_engine(&mut self) {
        if let Ok(engine) = CompiledRulesEngine::compile(&self.prefs.chat_rules, &self.accounts) {
            self.rules_engine = engine;
        }
        self.similarity
            .configure(self.prefs.message_similarity.clone(), Some(&self.accounts));
        self.rules_revision = self.rules_revision.wrapping_add(1);
        self.refresh_visible_wake_filter();
    }

    pub fn twitch_auth_context(&self) -> Option<TwitchAuthContext> {
        let client_id = self.current_twitch_client_id()?;
        let acc = self.active_accounts.get(&Platform::Twitch)?;
        let tok = self.account_store.get_tokens(&acc.id).ok().flatten()?;
        Some(TwitchAuthContext {
            access_token: tok.access_token,
            client_id,
        })
    }

    pub fn twitch_helix_credentials(&self) -> Option<TwitchHelixCredentials> {
        self.twitch_helix_credentials_for(None)
            .map(|(creds, _)| creds)
    }

    /// Resolves Twitch Helix credentials and OAuth scopes for `account_id` (falling back to the
    /// active Twitch account when `account_id` is `None` or not found).
    pub fn twitch_helix_credentials_for(
        &self,
        account_id: Option<&str>,
    ) -> Option<(TwitchHelixCredentials, Vec<String>)> {
        let client_id = self.current_twitch_client_id()?;
        let acc = account_id
            .and_then(|aid| {
                self.accounts
                    .iter()
                    .find(|a| a.platform == Platform::Twitch && a.id == aid)
            })
            .or_else(|| self.active_accounts.get(&Platform::Twitch))?;
        let tok = self.account_store.get_tokens(&acc.id).ok().flatten()?;
        Some((
            TwitchHelixCredentials {
                access_token: tok.access_token,
                client_id,
                user_id: acc.platform_user_id.clone(),
            },
            acc.scopes.clone(),
        ))
    }

    /// Builds deduplicated Twitch/Kick chatters targets for `content` (matching GPUIX
    /// `buildChattersTargets`: watched Twitch/Kick channel, combined feed channels, or connected
    /// Twitch/Kick accounts on the Home (`My channels`) pane).
    pub fn build_chatters_targets(
        &self,
        content: &PanelContent,
    ) -> Vec<crate::model::ChattersTarget> {
        use crate::model::{ChattersTarget, supports_chatters};

        let mut targets = Vec::new();
        let mut seen: HashSet<(Platform, String)> = HashSet::new();
        let mut push_unique = |platform: Platform, slug: &str, account_id: Option<String>| {
            if !supports_chatters(platform) {
                return;
            }
            let norm = platform.normalize_channel_id(slug);
            if norm.is_empty() || !seen.insert((platform, norm)) {
                return;
            }
            targets.push(ChattersTarget {
                platform,
                channel_slug: slug.trim().to_string(),
                account_id,
            });
        };

        match content {
            PanelContent::Watched {
                channel_id,
                account_id,
            } => {
                if let Some(wc) = self.watched_channel_by_id(channel_id)
                    && !wc.is_plugin_transport()
                {
                    push_unique(wc.platform, &wc.channel_slug, account_id.clone());
                }
            }
            PanelContent::Feed { sources } => {
                for src in sources {
                    if let Some(wc) = self.watched_channel_by_id(&src.channel_id)
                        && !wc.is_plugin_transport()
                    {
                        push_unique(wc.platform, &wc.channel_slug, None);
                    }
                }
            }
            PanelContent::Main => {
                // Active accounts first (deterministic platform order: Twitch then Kick),
                // then any additional connected Twitch/Kick accounts.
                for platform in [Platform::Twitch, Platform::Kick] {
                    if let Some(acc) = self.active_accounts.get(&platform)
                        && !acc.username.trim().is_empty()
                    {
                        push_unique(platform, &acc.username, Some(acc.id.clone()));
                    }
                }
                for acc in &self.accounts {
                    if supports_chatters(acc.platform) && !acc.username.trim().is_empty() {
                        push_unique(acc.platform, &acc.username, Some(acc.id.clone()));
                    }
                }
            }
            PanelContent::Empty => {}
        }

        targets
    }

    pub fn twitch_web_or_points_session(&self) -> Option<crate::net::auth::TwitchWebSession> {
        let auth = self.twitch_auth.as_ref()?;
        auth.load_points_session()
            .ok()
            .flatten()
            .or_else(|| auth.load_web_session().ok().flatten())
    }

    pub fn twitch_gql_client(
        &self,
    ) -> Result<crate::platforms::twitch::TwitchGqlClient, crate::net::error::NetError> {
        crate::platforms::twitch::TwitchGqlClient::new(self.config.endpoints.twitch_gql_url.clone())
    }

    pub fn set_user_alias(
        &mut self,
        platform: Platform,
        user_id: &str,
        alias: &str,
    ) -> Result<(), String> {
        let trimmed = alias.trim();
        if trimmed.is_empty() {
            return self.remove_user_alias(platform, user_id);
        }
        self.alias_store
            .upsert(platform, user_id, trimmed)
            .map_err(|e| e.to_string())?;
        self.user_aliases
            .entry(platform)
            .or_default()
            .insert(user_id.to_string(), trimmed.to_string());
        self.alias_revision = self.alias_revision.wrapping_add(1);
        Ok(())
    }

    pub fn remove_user_alias(&mut self, platform: Platform, user_id: &str) -> Result<(), String> {
        self.alias_store
            .remove(platform, user_id)
            .map_err(|e| e.to_string())?;
        if let Some(per_plat) = self.user_aliases.get_mut(&platform) {
            per_plat.remove(user_id);
        }
        self.alias_revision = self.alias_revision.wrapping_add(1);
        Ok(())
    }

    pub fn push_whisper_local(&mut self, whisper: TwitchWhisperEvent) {
        self.whispers.push(whisper);
        if self.whispers.len() > 200 {
            let excess = self.whispers.len() - 200;
            self.whispers.drain(0..excess);
        }
    }

    pub fn tab_history_back(&mut self) {
        if self.tab_history_pos > 0 {
            self.tab_history_pos -= 1;
            if let Some(target) = self.tab_history.get(self.tab_history_pos).cloned() {
                self.active_tab_id = target.clone();
                self.tab_unread.remove(&target);
                self.tab_mentions.remove(&target);
                self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
                self.refresh_visible_wake_filter();
                self.sync_active_watched_connections();
            }
        }
    }

    pub fn tab_history_forward(&mut self) {
        if self.tab_history_pos + 1 < self.tab_history.len() {
            self.tab_history_pos += 1;
            if let Some(target) = self.tab_history.get(self.tab_history_pos).cloned() {
                self.active_tab_id = target.clone();
                self.tab_unread.remove(&target);
                self.tab_mentions.remove(&target);
                self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
                self.refresh_visible_wake_filter();
                self.sync_active_watched_connections();
            }
        }
    }

    pub fn step_chat_font_size(&mut self, delta: i16) {
        let cur = i16::try_from(self.prefs.app_settings.font_size).unwrap_or(14);
        let next = (cur + delta).clamp(11, 22) as u16;
        if next != self.prefs.app_settings.font_size {
            self.prefs.app_settings.font_size = next;
            self.save_app_settings();
        }
    }

    pub fn find_tab_and_panel_for_channel(
        &self,
        platform: Platform,
        channel_id: &str,
    ) -> Option<(String, String)> {
        let norm = platform.normalize_channel_id(channel_id);
        for tab_id in self.all_open_tab_ids() {
            let Some(layout) = self.tab_layouts.get(&tab_id) else {
                continue;
            };
            for panel in layout.collect_panels() {
                match panel.content {
                    PanelContent::Watched {
                        channel_id: wid, ..
                    } => {
                        if let Some(wc) = self.watched_channel_by_id(wid)
                            && wc.platform == platform
                            && wc.platform.normalize_channel_id(&wc.channel_slug) == norm
                        {
                            return Some((tab_id, panel.id.to_string()));
                        }
                    }
                    PanelContent::Feed { sources } => {
                        if sources.iter().any(|s| {
                            self.watched_channel_by_id(&s.channel_id).is_some_and(|wc| {
                                wc.platform == platform
                                    && wc.platform.normalize_channel_id(&wc.channel_slug) == norm
                            })
                        }) {
                            return Some((tab_id, panel.id.to_string()));
                        }
                    }
                    PanelContent::Main => {
                        if self.is_home_channel(platform, &norm) {
                            return Some((tab_id, panel.id.to_string()));
                        }
                    }
                    PanelContent::Empty => {}
                }
            }
        }
        None
    }

    /// Locates and activates the tab & pane displaying `(platform, channel_id)` when the user
    /// clicks an OS desktop notification.
    ///
    /// Preference order: dedicated watched pane -> feed pane containing the channel -> Home pane
    /// (for home/account channels) -> reopening a closed watched channel tab.
    /// Returns `(tab_id, panel_id, is_home_pane)`.
    pub fn open_channel_for_notification(
        &mut self,
        platform: Platform,
        channel_id: &str,
    ) -> Option<(String, String, bool)> {
        let norm = platform.normalize_channel_id(channel_id);
        let open_tabs = self.all_open_tab_ids();

        let mut feed_match: Option<(String, String)> = None;
        let mut home_match: Option<(String, String)> = None;
        let mut unloaded_watched_tab: Option<String> = None;

        for tab_id in &open_tabs {
            if let Some(layout) = self.tab_layouts.get(tab_id) {
                for panel in layout.collect_panels() {
                    match panel.content {
                        PanelContent::Watched {
                            channel_id: wid, ..
                        } => {
                            if let Some(wc) = self.watched_channel_by_id(wid)
                                && wc.platform == platform
                                && wc.platform.normalize_channel_id(&wc.channel_slug) == norm
                            {
                                let tab = tab_id.clone();
                                let pane = panel.id.to_string();
                                self.select_tab(&tab);
                                return Some((tab, pane, false));
                            }
                        }
                        PanelContent::Feed { sources }
                            if feed_match.is_none()
                                && sources.iter().any(|s| {
                                    self.watched_channel_by_id(&s.channel_id).is_some_and(|wc| {
                                        wc.platform == platform
                                            && wc.platform.normalize_channel_id(&wc.channel_slug)
                                                == norm
                                    })
                                }) =>
                        {
                            feed_match = Some((tab_id.clone(), panel.id.to_string()));
                        }
                        PanelContent::Main
                            if home_match.is_none() && self.is_home_channel(platform, &norm) =>
                        {
                            home_match = Some((tab_id.clone(), panel.id.to_string()));
                        }
                        _ => {}
                    }
                }
            } else if unloaded_watched_tab.is_none()
                && let Some(wc) = self.watched_channel_by_id(tab_id)
                && wc.platform == platform
                && wc.platform.normalize_channel_id(&wc.channel_slug) == norm
            {
                unloaded_watched_tab = Some(tab_id.clone());
            }
        }

        if let Some(tab_id) = unloaded_watched_tab {
            self.select_tab(&tab_id);
            let panel_id = self
                .tab_layouts
                .get(&tab_id)
                .and_then(|layout| layout.collect_panels().into_iter().next())
                .map(|p| p.id.to_string())?;
            return Some((tab_id, panel_id, false));
        }

        if let Some((tab_id, panel_id)) = feed_match {
            self.select_tab(&tab_id);
            return Some((tab_id, panel_id, false));
        }

        if let Some((tab_id, panel_id)) = home_match {
            self.select_tab(&tab_id);
            return Some((tab_id, panel_id, true));
        }

        // If the channel is a saved watched channel whose tab was closed after the mention
        // arrived, reopen its tab and focus it.
        if let Some(wc_id) = self
            .watched_channels
            .iter()
            .find(|wc| {
                wc.platform == platform
                    && wc.platform.normalize_channel_id(&wc.channel_slug) == norm
            })
            .map(|wc| wc.id.clone())
        {
            if !self.prefs.chat_tabs.open_ids.contains(&wc_id) {
                self.prefs.chat_tabs.open_ids.push(wc_id.clone());
                let _ = self.settings_store.save_chat_tabs(&self.prefs.chat_tabs);
                self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
            }
            self.select_tab(&wc_id);
            self.rebuild_tab_channel_index();
            let panel_id = self
                .tab_layouts
                .get(&wc_id)
                .and_then(|layout| layout.collect_panels().into_iter().next())
                .map(|p| p.id.to_string())?;
            return Some((wc_id, panel_id, false));
        }

        None
    }

    /// Returns how many rows from the newest end of `buffer_key` a message sits (`0` = newest row),
    /// or `None` if the message is not currently retained in that buffer.
    pub fn message_distance_from_end(&self, buffer_key: &str, message_id: &str) -> Option<usize> {
        let deque = self.channel_messages.get(buffer_key)?;
        deque
            .iter()
            .rev()
            .position(|row| row.message.id == message_id)
    }

    pub fn reconnect_channel(&self, platform: Platform, channel_slug: &str) {
        if !self.network_enabled {
            return;
        }
        let coord = Arc::clone(&self.coordinator);
        let slug = channel_slug.to_string();
        let watched_id = self
            .watched_channels
            .iter()
            .find(|w| {
                w.platform == platform
                    && w.platform.normalize_channel_id(&w.channel_slug)
                        == platform.normalize_channel_id(&slug)
            })
            .map(|w| w.id.clone());
        let active_ids: Vec<String> = self
            .all_open_tab_ids()
            .into_iter()
            .filter_map(|tid| self.tab_layouts.get(&tid))
            .flat_map(|l| l.active_watched_channel_ids())
            .collect();
        self.tokio_rt.spawn(async move {
            if platform == Platform::Twitch
                && coord
                    .force_reconnect_twitch_channel(&slug, watched_id.as_deref())
                    .await
            {
                return;
            }
            if let Some(wid) = watched_id {
                let without: Vec<String> = active_ids
                    .iter()
                    .filter(|id| id.as_str() != wid)
                    .cloned()
                    .collect();
                let _ = coord.set_active_watched_channels(&without).await;
                let _ = coord.set_active_watched_channels(&active_ids).await;
            } else {
                let _ = coord.connect_home_channel(platform, &slug).await;
            }
        });
    }

    // ============================================================
    // Channel & Tab Operations
    // ============================================================

    pub fn all_open_tab_ids(&self) -> Vec<String> {
        let mut out = vec![HOME_TAB_ID.to_string()];
        for id in &self.prefs.chat_tabs.open_ids {
            if id != HOME_TAB_ID && !out.contains(id) {
                out.push(id.clone());
            }
        }
        out
    }

    pub fn watched_channel_by_id(&self, id: &str) -> Option<&WatchedChannel> {
        self.watched_channel_index
            .get(id)
            .and_then(|&idx| self.watched_channels.get(idx))
            .filter(|w| w.id == id)
            .or_else(|| self.watched_channels.iter().find(|w| w.id == id))
    }

    pub fn active_layout(&self) -> &WatchedChannelsLayout {
        self.tab_layouts
            .get(&self.active_tab_id)
            .or_else(|| self.tab_layouts.get(HOME_TAB_ID))
            .expect("home layout always initialized")
    }

    pub fn active_layout_mut(&mut self) -> &mut WatchedChannelsLayout {
        let tab_id = self.active_tab_id.clone();
        self.tab_layouts.entry(tab_id.clone()).or_insert_with(|| {
            let known = self.watched_channels.iter().any(|w| w.id == tab_id);
            WatchedChannelsLayout::default_for_tab(&tab_id, known, Utc::now().timestamp_millis())
        })
    }

    pub fn persist_active_layout(&self) {
        if let Some(layout) = self.tab_layouts.get(&self.active_tab_id) {
            let _ = self
                .settings_store
                .save_tab_layout(&self.active_tab_id, layout);
        }
    }

    pub fn select_tab(&mut self, tab_id: &str) {
        if self.active_tab_id == tab_id {
            return;
        }
        if !self.tab_layouts.contains_key(tab_id) {
            let known = self.watched_channels.iter().any(|w| w.id == tab_id);
            let layout = self
                .settings_store
                .load_tab_layout(tab_id)
                .unwrap_or_else(|_| {
                    WatchedChannelsLayout::default_for_tab(
                        tab_id,
                        known,
                        Utc::now().timestamp_millis(),
                    )
                });
            self.tab_layouts.insert(tab_id.to_string(), layout);
        }
        self.active_tab_id = tab_id.to_string();
        self.tab_unread.remove(tab_id);
        self.tab_mentions.remove(tab_id);
        self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
        self.refresh_visible_wake_filter();

        // Update tab navigation history.
        if self.tab_history_pos + 1 < self.tab_history.len() {
            self.tab_history.truncate(self.tab_history_pos + 1);
        }
        self.tab_history.push(tab_id.to_string());
        if self.tab_history.len() > 64 {
            self.tab_history.remove(0);
        }
        self.tab_history_pos = self.tab_history.len().saturating_sub(1);

        self.lazy_load_persisted_for_tab(tab_id);
        self.sync_active_watched_connections();
    }

    pub fn cycle_tab(&mut self, delta: isize) {
        let tabs = self.all_open_tab_ids();
        if tabs.len() <= 1 {
            return;
        }
        let cur = tabs
            .iter()
            .position(|id| id == &self.active_tab_id)
            .unwrap_or(0);
        let next = (cur as isize + delta).rem_euclid(tabs.len() as isize) as usize;
        self.select_tab(&tabs[next]);
    }

    pub fn add_watched_channel(
        &mut self,
        platform: Platform,
        raw_slug: &str,
        open_new_tab: bool,
        target_panel_id: Option<&str>,
    ) -> Result<WatchedChannel, String> {
        if let Some(panel_id) = target_panel_id
            && self.is_protected_home_main_panel(&self.active_tab_id, panel_id)
        {
            return Err(self.protected_home_main_error());
        }
        let slug = platform.normalize_channel_slug(raw_slug);
        if slug.is_empty() {
            return Err("Channel name cannot be empty".to_string());
        }
        let display = raw_slug.trim().trim_start_matches(['#', '@']).to_string();
        let display_name = if display.is_empty() {
            slug.clone()
        } else {
            display
        };

        let wc = self
            .watched_store
            .upsert(platform, &slug, &display_name)
            .map_err(|e| e.to_string())?;
        if !self.watched_channels.iter().any(|w| w.id == wc.id) {
            self.watched_channels.push(wc.clone());
        }
        self.refresh_plugin_channels_snapshot();
        self.rebuild_tab_channel_index();

        // Load persisted history from SQLite for this channel if buffer is empty.
        let buf_channel = wc.buffer_channel_id();
        let buf_key = channel_buffer_key(wc.platform, &buf_channel);
        if !self.channel_messages.contains_key(&buf_key) {
            let query = ChatHistoryQuery {
                platform: Some(wc.platform),
                channel_id: Some(buf_channel.into_owned()),
                limit: Some(WATCHED_BUFFER_CAPACITY),
                ..ChatHistoryQuery::default()
            };
            if let Ok(page) = self.message_store.search(&query, false) {
                for msg in page.messages {
                    self.ingest_message(msg, false);
                }
            }
        }

        if let Some(panel_id) = target_panel_id {
            let content = PanelContent::watched(wc.id.clone(), wc.account_id.clone());
            self.replace_pane_content(panel_id, content)?;
        } else if open_new_tab {
            if !self.prefs.chat_tabs.open_ids.contains(&wc.id) {
                self.prefs.chat_tabs.open_ids.push(wc.id.clone());
                let _ = self.settings_store.save_chat_tabs(&self.prefs.chat_tabs);
            }
            let layout = self
                .settings_store
                .load_tab_layout(&wc.id)
                .unwrap_or_else(|_| {
                    WatchedChannelsLayout::default_for_tab(
                        &wc.id,
                        true,
                        Utc::now().timestamp_millis(),
                    )
                });
            self.tab_layouts.insert(wc.id.clone(), layout);
            self.rebuild_tab_channel_index();
            self.select_tab(&wc.id);
        }

        self.rebuild_tab_channel_index();
        self.sync_active_watched_connections();
        if self.network_enabled {
            self.load_channel_cosmetics(wc.platform, &wc.channel_slug);
            let coord = Arc::clone(&self.coordinator);
            let targets = self.collect_status_targets();
            self.tokio_rt.spawn(async move {
                coord.set_status_targets(targets.clone()).await;
                coord.poll_statuses_now(&targets).await;
            });
        }
        Ok(wc)
    }

    pub fn close_tab(&mut self, tab_id: &str) {
        if tab_id == HOME_TAB_ID {
            return;
        }
        if self
            .prefs
            .chat_tabs
            .metadata
            .get(tab_id)
            .is_some_and(|m| m.locked)
        {
            let lang = self.effective_app_settings().language;
            self.push_toast(
                tr(
                    lang,
                    "Tab is locked. Unlock it before closing.",
                    "Вкладка закреплена. Сначала снимите блокировку.",
                )
                .to_string(),
                false,
            );
            return;
        }

        let mut closed_watched_ids = Vec::new();
        if let Some(layout) = self.tab_layouts.get(tab_id) {
            closed_watched_ids.extend(layout.active_watched_channel_ids());
        } else if self.watched_channels.iter().any(|w| w.id == tab_id) {
            closed_watched_ids.push(tab_id.to_string());
        }

        if let Some(pos) = self
            .prefs
            .chat_tabs
            .open_ids
            .iter()
            .position(|id| id == tab_id)
        {
            self.prefs.chat_tabs.open_ids.remove(pos);
            let meta = self
                .prefs
                .chat_tabs
                .metadata
                .get(tab_id)
                .cloned()
                .unwrap_or_default();
            self.prefs.chat_tabs.closed.push(ClosedTabEntry {
                id: tab_id.to_string(),
                index: pos,
                metadata: meta,
                closed_at: Utc::now().timestamp_millis(),
            });
            if self.prefs.chat_tabs.closed.len() > 25 {
                self.prefs.chat_tabs.closed.remove(0);
            }
            let _ = self.settings_store.save_chat_tabs(&self.prefs.chat_tabs);
        }
        self.tab_unread.remove(tab_id);
        self.tab_mentions.remove(tab_id);
        self.rebuild_tab_channel_index();
        if self.active_tab_id == tab_id {
            let fallback = self
                .prefs
                .chat_tabs
                .open_ids
                .last()
                .cloned()
                .unwrap_or_else(|| HOME_TAB_ID.to_string());
            self.select_tab(&fallback);
        } else {
            self.sync_active_watched_connections();
        }
        self.sync_status_targets();

        // Release in-RAM buffers, emote catalogs, 7TV tracking, and similarity history for
        // closed channels that are no longer referenced by any remaining open tab or Home.
        let still_open: HashSet<String> = self.open_watched_channel_ids().into_iter().collect();
        for wid in closed_watched_ids {
            if still_open.contains(&wid) {
                continue;
            }
            let Some(wc) = self.watched_channel_by_id(&wid).cloned() else {
                continue;
            };
            if self.is_home_channel(wc.platform, &wc.buffer_channel_id()) {
                continue;
            }
            let norm = wc.platform.normalize_channel_id(&wc.buffer_channel_id());
            let buf_key = channel_buffer_key(wc.platform, &norm);
            self.channel_messages.remove(&buf_key);
            self.channel_identities.remove(&buf_key);
            self.recent_authors.remove(&buf_key);
            self.channel_revisions.remove(&buf_key);
            self.loaded_emote_channels
                .remove(&(wc.platform, norm.clone()));
            if wc.platform == Platform::Twitch {
                self.twitch_helix_loaded_channels.remove(&norm);
            }
            self.cosmetics.remove_channel(wc.platform, &norm);
            if let Some(stv) = &self.seventv_events {
                stv.untrack_channel(wc.platform, &norm);
            }
            self.similarity.reset(Some(&buf_key));
            self.author_channels.retain(|_, channels| {
                channels.remove(&buf_key);
                !channels.is_empty()
            });
            self.author_channels_order
                .retain(|k| self.author_channels.contains_key(k));
        }
        self.trim_offscreen_caches();
    }

    pub fn reopen_closed_tab(&mut self) {
        let Some(entry) = self.prefs.chat_tabs.closed.pop() else {
            return;
        };
        let idx = entry.index.min(self.prefs.chat_tabs.open_ids.len());
        if !self.prefs.chat_tabs.open_ids.contains(&entry.id) {
            self.prefs.chat_tabs.open_ids.insert(idx, entry.id.clone());
        }
        self.prefs
            .chat_tabs
            .metadata
            .insert(entry.id.clone(), entry.metadata);
        let _ = self.settings_store.save_chat_tabs(&self.prefs.chat_tabs);
        self.rebuild_tab_channel_index();
        self.select_tab(&entry.id);
    }

    pub fn duplicate_tab(&mut self, source_tab_id: &str) {
        let new_id = format!("tab-{}", Uuid::new_v4());
        let cloned_layout = self
            .tab_layouts
            .get(source_tab_id)
            .cloned()
            .unwrap_or_else(|| {
                WatchedChannelsLayout::default_for_tab(
                    &new_id,
                    false,
                    Utc::now().timestamp_millis(),
                )
            });
        self.tab_layouts
            .insert(new_id.clone(), cloned_layout.clone());
        let _ = self.settings_store.save_tab_layout(&new_id, &cloned_layout);

        if let Some(meta) = self.prefs.chat_tabs.metadata.get(source_tab_id).cloned() {
            let mut copy = meta;
            copy.locked = false;
            self.prefs.chat_tabs.metadata.insert(new_id.clone(), copy);
        }
        self.prefs.chat_tabs.open_ids.push(new_id.clone());
        let _ = self.settings_store.save_chat_tabs(&self.prefs.chat_tabs);
        self.rebuild_tab_channel_index();
        self.select_tab(&new_id);
    }

    pub fn toggle_lock_tab(&mut self, tab_id: &str) {
        if tab_id == HOME_TAB_ID {
            return;
        }
        let meta = self
            .prefs
            .chat_tabs
            .metadata
            .entry(tab_id.to_string())
            .or_default();
        meta.locked = !meta.locked;
        let _ = self.settings_store.save_chat_tabs(&self.prefs.chat_tabs);
        self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
    }

    pub fn move_tab(&mut self, tab_id: &str, delta: isize) {
        let Some(pos) = self
            .prefs
            .chat_tabs
            .open_ids
            .iter()
            .position(|id| id == tab_id)
        else {
            return;
        };
        let target = (pos as isize + delta).clamp(
            0,
            self.prefs.chat_tabs.open_ids.len().saturating_sub(1) as isize,
        ) as usize;
        if target != pos {
            let item = self.prefs.chat_tabs.open_ids.remove(pos);
            self.prefs.chat_tabs.open_ids.insert(target, item);
            let _ = self.settings_store.save_chat_tabs(&self.prefs.chat_tabs);
            self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
        }
    }

    pub fn rename_and_color_tab(
        &mut self,
        tab_id: &str,
        title: Option<String>,
        color: Option<String>,
    ) {
        let meta = self
            .prefs
            .chat_tabs
            .metadata
            .entry(tab_id.to_string())
            .or_default();
        meta.title = title.and_then(|s| {
            let t = s.trim().to_string();
            (!t.is_empty()).then_some(t)
        });
        meta.color = color.and_then(|s| {
            let t = s.trim().to_string();
            (!t.is_empty()).then_some(t)
        });
        let _ = self.settings_store.save_chat_tabs(&self.prefs.chat_tabs);
        self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
    }

    // ============================================================
    // Split Tree Operations
    // ============================================================

    pub fn split_pane(
        &mut self,
        panel_id: &str,
        direction: SplitDirection,
        content: PanelContent,
    ) -> Result<String, String> {
        let new_id = self
            .active_layout_mut()
            .root
            .split_panel(panel_id, direction, content)
            .map_err(|e| e.to_string())?;
        self.persist_active_layout();
        self.rebuild_tab_channel_index();
        let active_tab = self.active_tab_id.clone();
        self.lazy_load_persisted_for_tab(&active_tab);
        self.sync_active_watched_connections();
        Ok(new_id)
    }

    pub fn is_protected_home_main_panel(&self, tab_id: &str, panel_id: &str) -> bool {
        tab_id == HOME_TAB_ID
            && self
                .tab_layouts
                .get(tab_id)
                .is_some_and(|layout| layout.is_sole_main_panel(panel_id))
    }

    fn protected_home_main_error(&self) -> String {
        let lang = self.effective_app_settings().language;
        tr(
            lang,
            "My channels pane cannot be replaced or closed. Split the pane or open a new tab instead.",
            "Панель «Мои каналы» нельзя заменить или закрыть. Разделите панель или откройте новую вкладку.",
        )
        .to_string()
    }

    pub fn replace_pane_content(
        &mut self,
        panel_id: &str,
        content: PanelContent,
    ) -> Result<(), String> {
        if !matches!(content, PanelContent::Main)
            && self.is_protected_home_main_panel(&self.active_tab_id, panel_id)
        {
            return Err(self.protected_home_main_error());
        }
        let replaced = self
            .active_layout_mut()
            .root
            .replace_panel(panel_id, content);
        if !replaced {
            return Err(format!("Panel not found: {panel_id}"));
        }
        self.persist_active_layout();
        self.rebuild_tab_channel_index();
        let active_tab = self.active_tab_id.clone();
        self.lazy_load_persisted_for_tab(&active_tab);
        self.sync_active_watched_connections();
        Ok(())
    }

    pub fn close_pane(&mut self, panel_id: &str) -> Result<(), String> {
        if self.is_protected_home_main_panel(&self.active_tab_id, panel_id) {
            return Err(self.protected_home_main_error());
        }
        self.active_layout_mut()
            .root
            .close_panel(panel_id)
            .map_err(|e| e.to_string())?;
        self.persist_active_layout();
        self.rebuild_tab_channel_index();
        self.sync_active_watched_connections();
        Ok(())
    }

    pub fn resize_split_pair(
        &mut self,
        split_id: &str,
        divider_index: usize,
        delta_px: f32,
        pair_px: f32,
    ) {
        let layout = self.active_layout_mut();
        if let Some(LayoutNode::Split { children, .. }) = layout.root.find_node_mut(split_id) {
            let flexes: Vec<f32> = children.iter().map(LayoutNode::flex).collect();
            let updated =
                crate::model::resized_pair(&flexes, divider_index, delta_px, pair_px, 160.0);
            for (child, flex) in children.iter_mut().zip(updated) {
                child.set_flex(flex);
            }
        }
    }

    pub fn set_pane_sender_account(&mut self, panel_id: &str, account_id: Option<String>) {
        let layout = self.active_layout_mut();
        if let Some(LayoutNode::Panel { content, .. }) = layout.root.find_node_mut(panel_id)
            && let PanelContent::Watched {
                account_id: slot, ..
            } = content
        {
            *slot = account_id;
        }
        self.persist_active_layout();
    }

    pub fn watched_sync_dispatch_count(&self) -> u64 {
        self.watched_sync_dispatch_count.get()
    }

    pub fn sync_active_watched_connections(&mut self) {
        if !self.network_enabled {
            return;
        }
        // Preserve priority order (active tab's watched channels first) instead of unordered HashSet.
        let ids = self.open_watched_channel_ids();
        let current_set: HashSet<String> = ids.iter().cloned().collect();
        {
            let mut last_synced = self.last_synced_watched_ids.borrow_mut();
            if last_synced.as_ref() == Some(&current_set) {
                return;
            }
            *last_synced = Some(current_set);
        }
        self.watched_sync_dispatch_count
            .set(self.watched_sync_dispatch_count.get() + 1);
        let mut builtin_ids = Vec::new();
        let mut plugin_ids = Vec::new();
        let mut seen_watches = HashSet::new();
        let mut donation_watches = Vec::new();
        for wid in &ids {
            if let Some(wc) = self.watched_channel_by_id(wid) {
                if wc.is_plugin_transport() {
                    plugin_ids.push(wid.clone());
                } else {
                    builtin_ids.push(wid.clone());
                }
                if matches!(wc.platform, Platform::Twitch | Platform::Kick) {
                    let channel = wc.platform.normalize_channel_id(&wc.channel_slug);
                    if !channel.is_empty() && seen_watches.insert((wc.platform, channel.clone())) {
                        donation_watches.push(DonationShareChannel {
                            platform: wc.platform,
                            channel,
                        });
                    }
                }
            }
        }
        self.sync_active_plugin_transport_connections(&plugin_ids);
        let coord = Arc::clone(&self.coordinator);
        let backend = self.backend.clone();
        self.tokio_rt.spawn(async move {
            let _ = coord.set_active_watched_channels(&builtin_ids).await;
            if let Some(backend) = backend {
                let _ = backend.set_donation_watches(donation_watches).await;
            }
        });
    }

    // ============================================================
    // Cosmetics & Channel Emotes Loading
    // ============================================================

    pub fn load_channel_cosmetics(&mut self, platform: Platform, channel_slug: &str) {
        let norm = platform.normalize_channel_id(channel_slug);
        if !self.loaded_emote_channels.insert((platform, norm.clone())) {
            return;
        }
        self.reload_channel_emotes(platform, &norm);
    }

    pub fn reload_channel_emotes(&mut self, platform: Platform, channel_slug: &str) {
        if !self.network_enabled {
            return;
        }
        let norm = platform.normalize_channel_id(channel_slug);
        let stv = self.seventv_client.clone();
        let providers = self.emote_providers.clone();
        let avatar_resolver = self.avatar_resolver.clone();
        let coord = Arc::clone(&self.coordinator);
        let twitch_auth = self.twitch_auth_context();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        let bot_client = self.bot_client.clone();
        let twir_enabled = self
            .prefs
            .app_settings
            .is_bot_integration_enabled(BotProvider::Twir.to_source());
        let enabled_twitch_bots: Vec<BotProvider> = if platform == Platform::Twitch {
            [
                BotProvider::Jeetbot,
                BotProvider::Fossabot,
                BotProvider::Nightbot,
                BotProvider::Streamlabs,
                BotProvider::StreamElements,
                BotProvider::Potat,
                BotProvider::Supibot,
            ]
            .into_iter()
            .filter(|provider| {
                self.prefs
                    .app_settings
                    .is_bot_integration_enabled(provider.to_source())
            })
            .collect()
        } else {
            Vec::new()
        };
        let seen_bot_sources = if platform == Platform::Twitch {
            let key = channel_buffer_key(platform, &norm);
            self.recent_authors
                .get(&key)
                .map(|authors| {
                    detect_active_bots_from_logins(authors.iter().map(|a| {
                        a.username
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .unwrap_or(a.display_name.as_str())
                    }))
                })
                .unwrap_or_default()
        } else {
            HashSet::new()
        };
        let active_twitch_uid = self
            .active_accounts
            .get(&Platform::Twitch)
            .map(|a| a.platform_user_id.clone())
            .filter(|s| !s.is_empty());
        let send_seventv_presence = self.prefs.emote_preferences.send_presence;

        let sem = Arc::clone(&self.channel_cosmetics_sem);

        self.tokio_rt.spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };

            // Resolve Twitch numeric broadcaster ID via Helix -> Backend -> unauthenticated IVR
            // so 7TV, BTTV, FFZ, and Twitch channel badges load even anonymously!
            let mut broadcaster_id: Option<String> = None;
            let mut channel_display_name: Option<String> = None;
            let mut channel_avatar_url: Option<String> = None;
            if platform == Platform::Twitch {
                let auth_pair = twitch_auth
                    .as_ref()
                    .map(|a| (a.access_token.clone(), a.client_id.clone()));
                if let Some(profile) = avatar_resolver
                    .resolve_twitch_user_profile(&norm, false, auth_pair.as_ref())
                    .await
                {
                    broadcaster_id = Some(profile.id.clone());
                    let display = if !profile.display_name.trim().is_empty() {
                        profile.display_name.clone()
                    } else {
                        profile.login.clone()
                    };
                    channel_display_name = Some(display.clone());
                    let avatar = profile.avatar_url.filter(|s| !s.is_empty());
                    channel_avatar_url = avatar.clone();
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::TwitchChannelIdentityLoaded {
                            channel_id: norm.clone(),
                            broadcaster_id: profile.id.clone(),
                            display_name: display,
                            avatar_url: avatar.clone(),
                        },
                    );
                    if let Some(url) = avatar {
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::AvatarResolved {
                                platform: Platform::Twitch,
                                user_id: profile.id,
                                url,
                            },
                        );
                    }
                }
            } else if platform == Platform::Kick
                && let Ok(bid) = coord.resolve_kick_broadcaster_id(&norm, None).await
            {
                broadcaster_id = Some(bid.to_string());
            }

            let lookup_id = broadcaster_id.as_deref().unwrap_or(&norm);

            // 7TV channel emotes
            if matches!(
                platform,
                Platform::Twitch | Platform::Kick | Platform::YouTube
            ) && let Ok(found) = stv.fetch_channel_emotes(platform, lookup_id).await
            {
                Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::ChannelEmotesLoaded {
                        platform,
                        channel_id: norm.clone(),
                        provider: EmoteProvider::SevenTv,
                        emotes: found.emotes.into_iter().map(Arc::new).collect(),
                        seven_tv_user_id: found.seven_tv_user_id,
                        emote_set_id: found.active_emote_set_id,
                        emote_set_name: found.active_emote_set_name,
                    },
                );
            }

            // BTTV & FFZ & Twitch channel badges / emotes (Twitch only; NEVER fetch global catalogs here!)
            if platform == Platform::Twitch {
                // FFZ room emotes & badges work by login OR numeric ID (never gate on broadcaster_id).
                let ffz_target = broadcaster_id.as_deref().unwrap_or(&norm);
                if let Ok((emotes, room_badges)) = providers.fetch_ffz_room(ffz_target).await {
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::ChannelEmotesLoaded {
                            platform,
                            channel_id: norm.clone(),
                            provider: EmoteProvider::Ffz,
                            emotes: emotes.into_iter().map(Arc::new).collect(),
                            seven_tv_user_id: None,
                            emote_set_id: None,
                            emote_set_name: None,
                        },
                    );
                    if room_badges.moderator.is_some()
                        || room_badges.vip.is_some()
                        || !room_badges.users.is_empty()
                    {
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::FfzRoomBadgesLoaded {
                                platform,
                                channel_id: norm.clone(),
                                room_badges,
                            },
                        );
                    }
                }

                // Twitch channel badges work via Helix (with auth+bid) OR backend by login (never gate on broadcaster_id).
                if let Ok(ch_badges) = providers
                    .fetch_twitch_channel_badges(
                        &norm,
                        broadcaster_id.as_deref(),
                        twitch_auth.as_ref(),
                    )
                    .await
                    && !ch_badges.is_empty()
                {
                    coord.badges().set_channel_badges(&norm, ch_badges);
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::TwitchChannelBadgesLoaded {
                            channel_id: norm.clone(),
                            with_helix: twitch_auth.is_some() && broadcaster_id.is_some(),
                        },
                    );
                }

                if send_seventv_presence
                    && let Some(uid) = active_twitch_uid.as_deref()
                    && let Some(bid) = broadcaster_id.as_deref()
                {
                    let own_cos = stv.fetch_user_cosmetics(Platform::Twitch, uid, false).await;
                    if let Some(own_stv_id) = own_cos.seven_tv_user_id.as_deref() {
                        let _ = stv.send_presence(own_stv_id, Platform::Twitch, bid).await;
                    }
                }

                if let Some(bid) = broadcaster_id.as_deref() {
                    if let Ok(emotes) = providers.fetch_bttv_channel(bid).await {
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::ChannelEmotesLoaded {
                                platform,
                                channel_id: norm.clone(),
                                provider: EmoteProvider::Bttv,
                                emotes: emotes.into_iter().map(Arc::new).collect(),
                                seven_tv_user_id: None,
                                emote_set_id: None,
                                emote_set_name: None,
                            },
                        );
                    }
                    if let Some(auth) = &twitch_auth
                        && let Ok((channel_sub_emotes, user_emotes)) = providers
                            .fetch_twitch_channel_helix_emotes(
                                auth,
                                Some(bid),
                                active_twitch_uid.as_deref(),
                            )
                            .await
                    {
                        let ch_emotes: Vec<Arc<crate::model::EmoteCatalogEntry>> =
                            channel_sub_emotes
                                .into_iter()
                                .map(|mut entry| {
                                    let owner = entry.entry.owner_mut();
                                    if owner.owner_id.is_none() {
                                        owner.owner_id = Some(bid.to_string());
                                    }
                                    if owner.owner_name.is_none() {
                                        owner.owner_name = channel_display_name.clone();
                                    }
                                    if owner.owner_avatar_url.is_none() {
                                        owner.owner_avatar_url = channel_avatar_url.clone();
                                    }
                                    Arc::new(entry.entry)
                                })
                                .collect();
                        if !ch_emotes.is_empty() {
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::ChannelEmotesLoaded {
                                    platform,
                                    channel_id: norm.clone(),
                                    provider: EmoteProvider::Twitch,
                                    emotes: ch_emotes,
                                    seven_tv_user_id: None,
                                    emote_set_id: None,
                                    emote_set_name: None,
                                },
                            );
                        }
                        if !user_emotes.is_empty()
                            && let Some(uid) = active_twitch_uid.as_deref()
                        {
                            let unlocked: Vec<Arc<crate::model::EmoteCatalogEntry>> =
                                user_emotes.into_iter().map(Arc::new).collect();
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::UserTwitchEmotesLoaded {
                                    user_id: uid.to_string(),
                                    emotes: unlocked,
                                },
                            );
                        }
                    }
                }
            }

            // Public & private bot commands across all enabled providers (Twir works on Twitch,
            // Kick, and YouTube; Jeetbot/Fossabot/Nightbot/Streamlabs/StreamElements/Potat/Supibot
            // run on Twitch and are gated by live channel bot presence when known).
            let mut merged_cmds = Vec::new();
            let push_bot_entries =
                |dst: &mut Vec<PrefixedBotCommand>,
                 entries: Vec<crate::integrations::BotCommandEntry>| {
                    for e in entries {
                        dst.push(PrefixedBotCommand {
                            source: e.provider.to_source(),
                            prefix: e.prefix,
                            name: e.name,
                            description: e.description,
                            alias_for: e.alias_for,
                        });
                    }
                };
            if twir_enabled
                && matches!(
                    platform,
                    Platform::Twitch | Platform::Kick | Platform::YouTube
                )
            {
                let entries = bot_client
                    .fetch_bot_commands(
                        BotProvider::Twir,
                        platform,
                        &norm,
                        broadcaster_id.as_deref(),
                        None,
                    )
                    .await;
                push_bot_entries(&mut merged_cmds, entries);
            }
            if platform == Platform::Twitch && !enabled_twitch_bots.is_empty() {
                let mut presence = bot_client.fetch_twitch_channel_active_bots(&norm).await;
                if let ChannelBotPresence::Known(ref mut active) = presence {
                    active.extend(seen_bot_sources);
                }
                for provider in enabled_twitch_bots {
                    if !presence.allows(provider.to_source()) {
                        continue;
                    }
                    let uid = (provider == BotProvider::Jeetbot)
                        .then_some(active_twitch_uid.as_deref())
                        .flatten();
                    let entries = bot_client
                        .fetch_bot_commands(
                            provider,
                            platform,
                            &norm,
                            broadcaster_id.as_deref(),
                            uid,
                        )
                        .await;
                    push_bot_entries(&mut merged_cmds, entries);
                }
            }
            Self::emit_signal_from_task(
                &tx,
                &waker,
                RuntimeSignal::BotCommandsLoaded {
                    channel_key: channel_buffer_key(platform, &norm),
                    commands: merged_cmds,
                },
            );
        });
    }

    pub fn reload_bot_commands_uncached(&mut self, platform: Platform, channel_slug: &str) {
        let bot_client = self.bot_client.clone();
        self.tokio_rt.block_on(bot_client.clear_commands_cache());
        self.reload_channel_emotes(platform, channel_slug);
    }

    // ============================================================
    // Sending, Moderation, Clipboard Upload, Auth, Preferences
    // ============================================================

    #[allow(clippy::too_many_arguments)]
    pub fn send_chat_message(
        &mut self,
        pane_id: String,
        platform: Platform,
        channel_slug: String,
        text: String,
        reply_to_message_id: Option<String>,
        pane_account_id: Option<String>,
        watched_channel_id: Option<String>,
        keep_input: bool,
    ) {
        self.send_chat_message_with_translation_override(
            pane_id,
            platform,
            channel_slug,
            text,
            reply_to_message_id,
            pane_account_id,
            watched_channel_id,
            keep_input,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn send_chat_message_with_translation_override(
        &mut self,
        pane_id: String,
        platform: Platform,
        channel_slug: String,
        text: String,
        reply_to_message_id: Option<String>,
        pane_account_id: Option<String>,
        watched_channel_id: Option<String>,
        keep_input: bool,
        target_lang_override: Option<String>,
    ) {
        let coord = Arc::clone(&self.coordinator);
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        let submitted = text.clone();
        let resolved_tr = crate::integrations::resolve_channel_translation(
            &self.prefs.translation,
            platform,
            &channel_slug,
        );
        let outgoing_target = target_lang_override.or_else(|| {
            if !text.trim_start().starts_with('/')
                && resolved_tr.outgoing_mode == crate::model::OutgoingTranslationMode::Send
            {
                Some(resolved_tr.target_language.clone())
            } else {
                None
            }
        });
        let translation_client = self.translation_client.clone();
        let translation_settings = self.prefs.translation.clone();
        let translation_api_key = self.get_translation_api_key(translation_settings.provider);

        self.tokio_rt.spawn(async move {
            let text = if let Some(target_lang) = outgoing_target {
                let req = TranslationRequest {
                    text: text.clone(),
                    source_language: Some("auto".to_string()),
                    target_language: Some(target_lang),
                    provider: Some(translation_settings.provider),
                    protected_terms: Vec::new(),
                    decode_morse: Some(false),
                };
                match translation_client
                    .translate(&req, &translation_settings, translation_api_key.as_deref())
                    .await
                {
                    Ok(tr) if !tr.text.trim().is_empty() => tr.text,
                    _ => text,
                }
            } else {
                text
            };
            let result = coord
                .send_message(
                    platform,
                    &channel_slug,
                    &text,
                    reply_to_message_id.as_deref(),
                    pane_account_id.as_deref(),
                    watched_channel_id.as_deref(),
                )
                .await
                .map_err(|e| e.to_string());

            let local_echo = if platform == Platform::Twitch
                && let Ok(SendChatOutcome::TwitchSent(ref outcome @ TwitchSendOutcome::Sent { .. })) =
                    result
                && let Ok(Some(sender)) = coord.resolve_sender_account(
                    Platform::Twitch,
                    pane_account_id.as_deref(),
                    watched_channel_id.as_deref(),
                )
            {
                let trimmed = text.trim();
                let (echo_text, is_action) = if let Some(after_me) = trimmed
                    .strip_prefix("/me")
                    .filter(|rest| rest.starts_with(char::is_whitespace))
                {
                    (after_me.trim(), true)
                } else {
                    (text.as_str(), false)
                };
                Some(Box::new(
                    coord
                        .sender_pool()
                        .build_local_echo_with_state(
                            &sender,
                            &channel_slug,
                            echo_text,
                            is_action,
                            outcome,
                        )
                        .await,
                ))
            } else {
                None
            };

            Self::emit_signal_from_task(
                &tx,
                &waker,
                RuntimeSignal::SendFinished {
                    pane_id,
                    submitted,
                    keep_input,
                    result,
                    local_echo,
                },
            );
        });
    }

    pub fn reply_last_whisper(&mut self, text: String) {
        let lang = self.effective_app_settings().language;
        let self_login = self
            .active_accounts
            .get(&Platform::Twitch)
            .map(|a| a.username.clone())
            .unwrap_or_default();
        let last_target = self.whispers.iter().rev().find_map(|w| {
            if !w.from_user_login.eq_ignore_ascii_case(&self_login) && !w.from_user_login.is_empty()
            {
                Some((w.from_user_id.clone(), w.from_user_login.clone()))
            } else if !w.to_user_login.eq_ignore_ascii_case(&self_login)
                && !w.to_user_login.is_empty()
            {
                Some((w.to_user_id.clone(), w.to_user_login.clone()))
            } else {
                None
            }
        });
        let Some((uid, login)) = last_target else {
            self.push_toast(
                tr(
                    lang,
                    "No recent whisper conversation to reply to",
                    "Нет недавних шёпотов для ответа",
                )
                .to_string(),
                true,
            );
            return;
        };
        self.send_whisper_async(uid, login, text);
    }

    pub fn set_channel_autotranslate_override(
        &mut self,
        platform: Platform,
        channel_slug: &str,
        target_lang: Option<String>,
    ) {
        let lang = self.effective_app_settings().language;
        let norm = platform.normalize_channel_id(channel_slug);
        if norm.is_empty() {
            return;
        }
        let existing = self.prefs.translation.channels.iter_mut().find(|c| {
            c.platform == platform
                && platform
                    .normalize_channel_id(&c.channel_id)
                    .eq_ignore_ascii_case(&norm)
        });
        match target_lang {
            Some(target) => {
                if let Some(ov) = existing {
                    ov.outgoing_mode = Some(crate::model::OutgoingTranslationMode::Send);
                    ov.target_language = Some(target.clone());
                } else {
                    self.prefs.translation.channels.push(
                        crate::model::ChannelTranslationOverride {
                            platform,
                            channel_id: norm.clone(),
                            incoming: None,
                            outgoing_mode: Some(crate::model::OutgoingTranslationMode::Send),
                            source_language: None,
                            target_language: Some(target.clone()),
                        },
                    );
                }
                let _ = self
                    .settings_store
                    .save_translation(&self.prefs.translation);
                self.push_toast(
                    if lang == Language::Ru {
                        format!("Автоперевод отправки в #{norm} -> {target}")
                    } else {
                        format!("Auto-translate outgoing in #{norm} -> {target}")
                    },
                    false,
                );
            }
            None => {
                if let Some(ov) = existing {
                    ov.outgoing_mode = Some(crate::model::OutgoingTranslationMode::Off);
                } else {
                    self.prefs.translation.channels.push(
                        crate::model::ChannelTranslationOverride {
                            platform,
                            channel_id: norm.clone(),
                            incoming: None,
                            outgoing_mode: Some(crate::model::OutgoingTranslationMode::Off),
                            source_language: None,
                            target_language: None,
                        },
                    );
                }
                let _ = self
                    .settings_store
                    .save_translation(&self.prefs.translation);
                self.push_toast(
                    if lang == Language::Ru {
                        format!("Автоперевод отправки в #{norm} отключён")
                    } else {
                        format!("Auto-translate outgoing disabled in #{norm}")
                    },
                    false,
                );
            }
        }
    }

    pub fn send_whisper_async(
        &mut self,
        target_user_id: String,
        target_login: String,
        text: String,
    ) {
        let lang = self.effective_app_settings().language;
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let Some(creds) = self.twitch_helix_credentials() else {
            self.push_toast(
                tr(
                    lang,
                    "Sign in to Twitch to send whispers",
                    "Войдите в Twitch, чтобы отправлять личные сообщения",
                )
                .to_string(),
                true,
            );
            return;
        };
        let Some(sender) = self.active_accounts.get(&Platform::Twitch).cloned() else {
            return;
        };
        let coord = Arc::clone(&self.coordinator);
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let resolved_uid = if target_user_id.trim().is_empty() {
                match coord.helix().resolve_user_id(&creds, &target_login).await {
                    Ok(uid) => uid,
                    Err(err) => {
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::Notice {
                                text: format!(
                                    "{}: {err}",
                                    tr(lang, "Whisper failed", "Не удалось отправить шёпот")
                                ),
                                is_error: true,
                            },
                        );
                        return;
                    }
                }
            } else {
                target_user_id
            };
            match coord
                .helix()
                .send_whisper(&creds, &resolved_uid, &trimmed)
                .await
            {
                Ok(()) => {
                    let whisper = TwitchWhisperEvent {
                        whisper_id: format!("local-whisper-{}", Uuid::new_v4()),
                        from_user_id: sender.platform_user_id,
                        from_user_login: sender.username,
                        from_user_name: sender.display_name,
                        to_user_id: resolved_uid,
                        to_user_login: target_login.clone(),
                        to_user_name: target_login,
                        text: trimmed,
                        timestamp_ms: now_unix_ms(),
                    };
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::PlatformEvent(PlatformRuntimeEvent::Whisper(Box::new(
                            whisper,
                        ))),
                    );
                }
                Err(err) => {
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::Notice {
                            text: format!(
                                "{}: {err}",
                                tr(lang, "Whisper failed", "Не удалось отправить шёпот")
                            ),
                            is_error: true,
                        },
                    );
                }
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn moderate_message(
        &mut self,
        platform: Platform,
        channel_slug: String,
        action: ModerationAction,
        target_user_id: Option<String>,
        message_id: Option<String>,
        duration_seconds: Option<u32>,
        reason: Option<String>,
        pane_account_id: Option<String>,
        watched_channel_id: Option<String>,
    ) {
        let coord = Arc::clone(&self.coordinator);
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            match coord
                .moderate(
                    platform,
                    &channel_slug,
                    action,
                    target_user_id.as_deref(),
                    message_id.as_deref(),
                    duration_seconds,
                    reason.as_deref(),
                    pane_account_id.as_deref(),
                    watched_channel_id.as_deref(),
                )
                .await
            {
                Ok(()) => {
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::Notice {
                            text: format!("Moderation action ({action:?}) sent"),
                            is_error: false,
                        },
                    );
                }
                Err(err) => {
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::Notice {
                            text: format!("Moderation failed: {err}"),
                            is_error: true,
                        },
                    );
                }
            }
        });
    }

    pub fn resolve_automod_message(&mut self, message_id: String, allow: bool) {
        let lang = self.effective_app_settings().language;
        let Some(client_id) = self.current_twitch_client_id() else {
            self.push_toast(
                tr(
                    lang,
                    "Twitch client ID is not configured",
                    "Twitch client ID не настроен",
                )
                .to_string(),
                true,
            );
            return;
        };
        let Some(acc) = self.active_accounts.get(&Platform::Twitch).cloned() else {
            self.push_toast(
                tr(
                    lang,
                    "Sign in to Twitch to manage AutoMod",
                    "Войдите в Twitch для управления AutoMod",
                )
                .to_string(),
                true,
            );
            return;
        };
        let Ok(Some(tokens)) = self.account_store.get_tokens(&acc.id) else {
            self.push_toast(
                tr(
                    lang,
                    "Missing Twitch credentials",
                    "Отсутствуют учётные данные Twitch",
                )
                .to_string(),
                true,
            );
            return;
        };
        let coord = Arc::clone(&self.coordinator);
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        let action_str = if allow { "ALLOW" } else { "DENY" };
        self.tokio_rt.spawn(async move {
            let creds = TwitchHelixCredentials {
                access_token: tokens.access_token,
                client_id,
                user_id: acc.platform_user_id,
            };
            let res = coord
                .helix()
                .manage_automod_message(&creds, &message_id, allow)
                .await;
            if res.is_ok() {
                Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::AutoModStatusUpdated {
                        message_id: message_id.clone(),
                        status: if allow {
                            "allowed".to_string()
                        } else {
                            "denied".to_string()
                        },
                    },
                );
            }
            let signal = match res {
                Ok(()) => RuntimeSignal::Notice {
                    text: format!("AutoMod message {action_str}"),
                    is_error: false,
                },
                Err(err) => RuntimeSignal::Notice {
                    text: format!("AutoMod action failed: {err}"),
                    is_error: true,
                },
            };
            Self::emit_signal_from_task(&tx, &waker, signal);
        });
    }

    pub fn request_chat_preview(&mut self, url: &str) -> Option<Arc<ResolvedChatPreview>> {
        let rt_handle = self.tokio_rt.handle().clone();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.preview_cache
            .get_or_request(url, &rt_handle, move |u, res| {
                Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::ChatPreviewResolved {
                        url: u,
                        preview: res,
                    },
                );
            })
    }

    pub fn prepare_clipboard_upload(
        &mut self,
        pane_id: String,
        png_fallback: Option<Vec<u8>>,
        clipboard_text: Option<String>,
    ) {
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let images = collect_clipboard_upload_images(png_fallback, clipboard_text).await;
            if !images.is_empty() {
                Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::ClipboardImagesPrepared { pane_id, images },
                );
            }
        });
    }

    pub fn upload_clipboard_image(&mut self, pane_id: String, image: ClipboardUploadImage) {
        let lang = self.effective_app_settings().language;
        let settings = self.prefs.image_uploader.clone();
        if !settings.enabled {
            self.push_toast(
                tr(
                    lang,
                    "Clipboard image upload is disabled (enable in Settings -> Image Uploader)",
                    "Загрузка изображений из буфера отключена (включите в Настройках -> Загрузчик изображений)",
                )
                .to_string(),
                false,
            );
            return;
        }
        let uploader = self.image_uploader.clone();
        let db = self.db.clone();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let result = if settings.provider == ImageUploaderProvider::Twir {
                match upload_clipboard_via_twir(&uploader, &db, &image, lang).await {
                    Ok(res) => Ok(res),
                    Err((err, reconnect_required)) => {
                        if reconnect_required {
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::TwirUploaderSessionExpired,
                            );
                        }
                        Err(err)
                    }
                }
            } else {
                uploader
                    .upload_custom(&image, &settings)
                    .await
                    .map_err(|e| e.to_string())
            };
            Self::emit_signal_from_task(
                &tx,
                &waker,
                RuntimeSignal::ImageUploaded { pane_id, result },
            );
        });
    }

    pub fn upload_clipboard_png(&mut self, pane_id: String, png_bytes: Vec<u8>) {
        let lang = self.effective_app_settings().language;
        let (mime_type, extension) = match detect_raster_image(&png_bytes) {
            Ok((m, e)) => (m.to_string(), e.to_string()),
            Err(err) => {
                self.push_toast(
                    format!(
                        "{}: {err}",
                        tr(
                            lang,
                            "Clipboard image error",
                            "Ошибка изображения из буфера"
                        )
                    ),
                    true,
                );
                return;
            }
        };
        self.upload_clipboard_image(
            pane_id,
            ClipboardUploadImage {
                mime_type,
                extension,
                bytes: png_bytes,
            },
        );
    }

    pub fn translate_message(&mut self, message: &NormalizedChatMessage) {
        let client = self.translation_client.clone();
        let settings = self.prefs.translation.clone();
        let resolved = crate::integrations::resolve_channel_translation(
            &settings,
            message.platform,
            &message.channel_id,
        );
        let api_key = self.get_translation_api_key(settings.provider);
        let identity_key = message.identity_key();
        let req = TranslationRequest {
            text: message.text.clone(),
            source_language: Some(resolved.source_language),
            target_language: Some(resolved.target_language),
            provider: Some(settings.provider),
            protected_terms: message.emotes.iter().map(|e| e.name.clone()).collect(),
            decode_morse: Some(settings.decode_morse),
        };
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let result = client
                .translate(&req, &settings, api_key.as_deref())
                .await
                .map_err(|e| e.to_string());
            Self::emit_signal_from_task(
                &tx,
                &waker,
                RuntimeSignal::TranslationFinished {
                    identity_key,
                    result,
                },
            );
        });
    }

    pub fn open_url_in_browser(&self, url: String) {
        let lang = self.effective_app_settings().language;
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            if let Err(err) = open_external_url(&url).await {
                warn!(url = %url, error = %err, "failed to open external URL");
                Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::Notice {
                        text: format!(
                            "{}: {err}",
                            tr(
                                lang,
                                "Failed to open link in browser",
                                "Не удалось открыть ссылку в браузере"
                            )
                        ),
                        is_error: true,
                    },
                );
            }
        });
    }

    pub fn toggle_favorite_emote(&mut self, entry: EmoteCatalogEntry) {
        if let Some(pos) = self
            .prefs
            .emote_preferences
            .favorites
            .iter()
            .position(|e| e.id == entry.id && e.name == entry.name)
        {
            self.prefs.emote_preferences.favorites.remove(pos);
        } else {
            self.prefs.emote_preferences.favorites.push(entry);
        }
        let _ = self
            .settings_store
            .save_emote_preferences(&self.prefs.emote_preferences);
        self.cosmetics
            .set_preferences(self.prefs.emote_preferences.clone());
    }

    pub fn is_favorite_emote(&self, id: &str, name: &str) -> bool {
        self.prefs
            .emote_preferences
            .favorites
            .iter()
            .any(|e| e.id == id && e.name == name)
    }

    pub fn add_quick_ignore_user(&mut self, platform: Platform, user_id: &str, username: &str) {
        if self.prefs.chat_rules.ignores.iter().any(|r| {
            r.target == IgnoreTarget::User
                && r.platform == Some(platform)
                && r.user_id.as_deref() == Some(user_id)
        }) {
            return;
        }
        self.prefs.chat_rules.ignores.push(IgnoreRule {
            id: format!("ignore-{}", Uuid::new_v4()),
            name: Some(format!("Ignore {username}")),
            pattern: username.to_string(),
            enabled: true,
            regex: false,
            case_sensitive: false,
            whole_word: true,
            target: IgnoreTarget::User,
            platform: Some(platform),
            user_id: Some(user_id.to_string()),
            placeholder: true,
            replacement: None,
            action: Some(IgnoreAction::Hide),
        });
        let _ = self.settings_store.save_chat_rules(&self.prefs.chat_rules);
        self.rebuild_rules_engine();
        let lang = self.effective_app_settings().language;
        self.push_toast(
            format!(
                "{} {username}",
                tr(lang, "Ignored user", "Пользователь скрыт:")
            ),
            false,
        );
    }

    pub fn clear_buffer(&mut self, buffer_key: &str) {
        if let Some(deque) = self.channel_messages.get_mut(buffer_key) {
            deque.clear();
        }
        if let Some(ids) = self.channel_identities.get_mut(buffer_key) {
            ids.clear();
        }
        self.bump_buffer_revision(buffer_key);
    }

    pub fn save_app_settings(&mut self) {
        if let Ok(saved) = self
            .settings_store
            .save_app_settings(&self.prefs.app_settings)
        {
            self.prefs.app_settings = saved;
        }
        self.resolved_theme = resolve_theme_from_settings(&self.prefs.app_settings);
        self.readable_color_cache.clear();
        self.theme_dirty = true;
        self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
        self.sync_show_twitch_join_part_flag();
        self.sync_updater_auto_check();
        if !self.prefs.app_settings.twir_now_playing_enabled {
            self.now_playing.clear();
        }
        self.sync_banner_poller_targets();
    }

    /// Toggles mention notifications (matching legacy GPUIX tray checkbox semantics) and persists
    /// the updated notification preferences to SQLite.
    pub fn toggle_mention_notifications(&mut self) -> bool {
        let next = crate::integrations::toggle_mention_notifications(&mut self.prefs.notifications);
        if let Err(err) = self
            .settings_store
            .save_notifications(&self.prefs.notifications)
        {
            warn!(error = %err, "Failed to persist mention notification toggle");
        }
        next
    }

    /// Returns whether `platform` is currently muted/disabled as a Home (`My channels`) send target.
    pub fn is_home_platform_disabled(&self, platform: Platform) -> bool {
        self.prefs
            .home_composer_disabled_platforms
            .contains(&platform)
    }

    /// Toggles `platform` in the persisted Home (`My channels`) composer disabled-platforms list
    /// (`gpuix_ui_ui.homeComposerDisabledPlatforms`) and saves immediately to SQLite.
    /// Returns `true` if `platform` is now enabled for sending, or `false` if disabled.
    pub fn toggle_home_composer_platform(&mut self, platform: Platform) -> bool {
        let now_enabled = if let Some(pos) = self
            .prefs
            .home_composer_disabled_platforms
            .iter()
            .position(|&p| p == platform)
        {
            self.prefs.home_composer_disabled_platforms.remove(pos);
            true
        } else {
            self.prefs.home_composer_disabled_platforms.push(platform);
            false
        };
        let _ = self
            .settings_store
            .save_home_composer_disabled_platforms(&self.prefs.home_composer_disabled_platforms);
        now_enabled
    }

    /// Replaces and immediately persists the Home (`My channels`) composer disabled platforms.
    pub fn set_home_composer_disabled_platforms(
        &mut self,
        platforms: Vec<Platform>,
    ) -> Result<(), crate::store::StoreError> {
        let mut deduped = Vec::with_capacity(platforms.len());
        for platform in platforms {
            if !deduped.contains(&platform) {
                deduped.push(platform);
            }
        }
        self.settings_store
            .save_home_composer_disabled_platforms(&deduped)?;
        self.prefs.home_composer_disabled_platforms = deduped;
        Ok(())
    }

    pub fn current_cpui_theme(&self) -> cpui::Theme {
        let app_font_size = f32::from(clamp_app_font_size(self.prefs.app_settings.app_font_size));
        self.resolved_theme.to_cpui_theme(app_font_size)
    }

    pub fn start_twitch_device_login(&mut self) {
        let Some(auth) = self.twitch_auth.clone() else {
            self.push_toast(
                "Twitch auth is not configured (set TWIRCHAT_TWITCH_CLIENT_ID)".to_string(),
                true,
            );
            return;
        };
        let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        self.twitch_auth_cancel_tx = Some(cancel_tx);
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            match auth.request_device_code().await {
                Ok(attempt) => {
                    let prompt = attempt.prompt();
                    let _ = open_external_url(&prompt.url).await;
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::DeviceCodePrompt(prompt),
                    );
                    let result = auth
                        .complete_device_login(&attempt, Some(cancel_rx))
                        .await
                        .map_err(|e| e.to_string());
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::DeviceCodeFinished(result),
                    );
                }
                Err(err) => {
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::DeviceCodeFinished(Err(err.to_string())),
                    );
                }
            }
        });
    }

    pub fn cancel_twitch_auth(&mut self) {
        if let Some(cancel_tx) = self.twitch_auth_cancel_tx.take() {
            let _ = cancel_tx.send(true);
        }
        self.pending_device_code = None;
        self.pending_callbacks
            .push_back(UiRuntimeCallback::DeviceCodeClosed);
    }

    pub fn start_oauth_login(&mut self, platform: Platform) {
        match platform {
            Platform::Twitch => self.start_twitch_device_login(),
            Platform::YouTube => {
                let Some(auth) = self.youtube_auth.clone() else {
                    self.push_toast(
                        "YouTube OAuth client ID is not configured".to_string(),
                        true,
                    );
                    return;
                };
                let tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                self.tokio_rt.spawn(async move {
                    match auth.start_auth().await {
                        Ok((url, _state)) => {
                            let _ = open_external_url(&url).await;
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::Notice {
                                    text: "Opened YouTube sign-in in browser".to_string(),
                                    is_error: false,
                                },
                            );
                        }
                        Err(err) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::Notice {
                                text: format!("YouTube auth failed: {err}"),
                                is_error: true,
                            },
                        ),
                    }
                });
            }
            Platform::Kick => {
                let Some(auth) = self.kick_auth.clone() else {
                    self.push_toast("Kick OAuth requires TwirChat backend URL".to_string(), true);
                    return;
                };
                let tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                self.tokio_rt.spawn(async move {
                    match auth.start_auth().await {
                        Ok((url, _state)) => {
                            let _ = open_external_url(&url).await;
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::Notice {
                                    text: "Opened Kick sign-in in browser".to_string(),
                                    is_error: false,
                                },
                            );
                        }
                        Err(err) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::Notice {
                                text: format!("Kick auth failed: {err}"),
                                is_error: true,
                            },
                        ),
                    }
                });
            }
            Platform::VkPlay => {
                let Some(auth) = self.vkplay_auth.clone() else {
                    self.push_toast(
                        "VK Play OAuth client ID is not configured".to_string(),
                        true,
                    );
                    return;
                };
                let tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                self.tokio_rt.spawn(async move {
                    match auth.start_auth().await {
                        Ok((url, _state)) => {
                            let _ = open_external_url(&url).await;
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::Notice {
                                    text: "Opened VK Play Live sign-in in browser".to_string(),
                                    is_error: false,
                                },
                            );
                        }
                        Err(err) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::Notice {
                                text: format!("VK Play auth failed: {err}"),
                                is_error: true,
                            },
                        ),
                    }
                });
            }
            Platform::Plugin => {}
        }
    }

    pub fn set_active_account(&mut self, platform: Platform, account_id: Option<&str>) {
        let lang = self.effective_app_settings().language;
        let prev_account_id = self.active_accounts.get(&platform).map(|a| a.id.clone());
        if let Err(err) = self.account_store.set_active(platform, account_id) {
            self.push_toast(
                format!(
                    "{}: {err}",
                    tr(
                        lang,
                        "Account switch failed",
                        "Не удалось переключить аккаунт"
                    )
                ),
                true,
            );
            return;
        }
        self.reload_accounts();
        if self.network_enabled {
            let coord = Arc::clone(&self.coordinator);
            let next_target = self.home_target_channel_for_platform(platform);
            let next_twitch_acc = (platform == Platform::Twitch)
                .then(|| {
                    self.active_accounts
                        .get(&Platform::Twitch)
                        .map(|a| a.id.clone())
                })
                .flatten();
            let new_account_id = account_id.map(str::to_string);
            self.tokio_rt.spawn(async move {
                if platform == Platform::Twitch {
                    if let Some(prev) = prev_account_id {
                        coord.invalidate_twitch_sender(&prev).await;
                    }
                    if let Some(next_id) = new_account_id {
                        coord.invalidate_twitch_sender(&next_id).await;
                    }
                }
                if let Some(slug) = next_target {
                    let _ = coord.connect_home_channel(platform, &slug).await;
                    if let Some(acc_id) = next_twitch_acc {
                        let _ = coord.retain_twitch_sender_channel(&acc_id, &slug).await;
                    }
                }
            });
        }
    }

    pub fn remove_account(&mut self, account_id: &str) {
        let lang = self.effective_app_settings().language;
        let was_twitch = self
            .accounts
            .iter()
            .any(|a| a.id == account_id && a.platform == Platform::Twitch);
        if let Err(err) = self.account_store.delete(account_id) {
            self.push_toast(
                format!(
                    "{}: {err}",
                    tr(
                        lang,
                        "Failed to remove account",
                        "Не удалось удалить аккаунт"
                    )
                ),
                true,
            );
            return;
        }
        if was_twitch && self.network_enabled {
            let coord = Arc::clone(&self.coordinator);
            let acc_id = account_id.to_string();
            self.tokio_rt.spawn(async move {
                coord.invalidate_twitch_sender(&acc_id).await;
            });
        }
        self.reload_accounts();
    }

    pub fn resolve_pane_sender(
        &self,
        platform: Platform,
        pane_account_id: Option<&str>,
        watched_channel_id: Option<&str>,
    ) -> Option<Account> {
        self.coordinator
            .resolve_sender_account(platform, pane_account_id, watched_channel_id)
            .ok()
            .flatten()
    }

    // ============================================================
    // PlatformsPanel: Auth Links & Stream Editor (Twitch / Kick)
    // ============================================================

    pub fn request_oauth_link(&mut self, platform: Platform) {
        match platform {
            Platform::Twitch => {
                let Some(auth) = self.twitch_auth.clone() else {
                    self.push_toast(
                        "Twitch auth is not configured (set TWIRCHAT_TWITCH_CLIENT_ID)".to_string(),
                        true,
                    );
                    return;
                };
                let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
                self.twitch_auth_cancel_tx = Some(cancel_tx);
                let tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                self.tokio_rt.spawn(async move {
                    match auth.request_device_code().await {
                        Ok(attempt) => {
                            let prompt = attempt.prompt();
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::AuthLinkReady {
                                    platform: Platform::Twitch,
                                    url: prompt.url.clone(),
                                },
                            );
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::DeviceCodePrompt(prompt),
                            );
                            let result = auth
                                .complete_device_login(&attempt, Some(cancel_rx))
                                .await
                                .map_err(|e| e.to_string());
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::DeviceCodeFinished(result),
                            );
                        }
                        Err(err) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::Notice {
                                text: format!("Twitch auth link failed: {err}"),
                                is_error: true,
                            },
                        ),
                    }
                });
            }
            Platform::YouTube => {
                let Some(auth) = self.youtube_auth.clone() else {
                    self.push_toast(
                        "YouTube OAuth client ID is not configured".to_string(),
                        true,
                    );
                    return;
                };
                let tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                self.tokio_rt.spawn(async move {
                    match auth.start_auth().await {
                        Ok((url, _)) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::AuthLinkReady {
                                platform: Platform::YouTube,
                                url,
                            },
                        ),
                        Err(err) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::Notice {
                                text: format!("YouTube auth link failed: {err}"),
                                is_error: true,
                            },
                        ),
                    }
                });
            }
            Platform::Kick => {
                let Some(auth) = self.kick_auth.clone() else {
                    self.push_toast("Kick OAuth requires TwirChat backend URL".to_string(), true);
                    return;
                };
                let tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                self.tokio_rt.spawn(async move {
                    match auth.start_auth().await {
                        Ok((url, _)) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::AuthLinkReady {
                                platform: Platform::Kick,
                                url,
                            },
                        ),
                        Err(err) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::Notice {
                                text: format!("Kick auth link failed: {err}"),
                                is_error: true,
                            },
                        ),
                    }
                });
            }
            Platform::VkPlay => {
                let Some(auth) = self.vkplay_auth.clone() else {
                    self.push_toast(
                        "VK Play OAuth client ID is not configured".to_string(),
                        true,
                    );
                    return;
                };
                let tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                self.tokio_rt.spawn(async move {
                    match auth.start_auth().await {
                        Ok((url, _)) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::AuthLinkReady {
                                platform: Platform::VkPlay,
                                url,
                            },
                        ),
                        Err(err) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::Notice {
                                text: format!("VK Play auth link failed: {err}"),
                                is_error: true,
                            },
                        ),
                    }
                });
            }
            Platform::Plugin => {}
        }
    }

    pub fn fetch_stream_editor_info(&mut self, platform: Platform) {
        let Some(account) = self.active_accounts.get(&platform).cloned() else {
            return;
        };
        let twitch_auth = self.twitch_auth_context();
        let backend = self.backend.clone();
        let entry = self.stream_info_cache.entry(platform).or_default();
        entry.loading = true;
        entry.error = None;
        entry.channel_id = account.platform_user_id.clone();

        if !self.network_enabled {
            entry.loading = false;
            return;
        }

        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        match platform {
            Platform::Twitch => {
                let coord = Arc::clone(&self.coordinator);
                let uid = account.platform_user_id.clone();
                self.tokio_rt.spawn(async move {
                    if let Some(auth) = twitch_auth {
                        let creds = TwitchHelixCredentials {
                            access_token: auth.access_token,
                            client_id: auth.client_id,
                            user_id: uid.clone(),
                        };
                        let (ch_res, st_res) = tokio::join!(
                            coord
                                .helix()
                                .get_channels(&creds, std::slice::from_ref(&uid)),
                            coord
                                .helix()
                                .get_streams(&creds, std::slice::from_ref(&uid)),
                        );
                        if let Ok(channels) = ch_res {
                            let ch = channels.into_iter().next();
                            let stream = st_res.ok().and_then(|v| v.into_iter().next());
                            let info = StreamEditorInfo {
                                channel_id: uid,
                                is_live: stream.is_some(),
                                viewers: stream.as_ref().map(|s| s.viewer_count).unwrap_or(0),
                                title: stream
                                    .as_ref()
                                    .map(|s| s.title.clone())
                                    .or_else(|| ch.as_ref().map(|c| c.title.clone()))
                                    .unwrap_or_default(),
                                category_id: ch
                                    .as_ref()
                                    .map(|c| c.game_id.clone())
                                    .unwrap_or_default(),
                                category_name: stream
                                    .as_ref()
                                    .map(|s| s.game_name.clone())
                                    .or_else(|| ch.as_ref().map(|c| c.game_name.clone()))
                                    .unwrap_or_default(),
                                loading: false,
                                saving: false,
                                last_saved_at: None,
                                error: None,
                            };
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::StreamInfoLoaded {
                                    platform: Platform::Twitch,
                                    info,
                                },
                            );
                            return;
                        } else if let Err(helix_err) = ch_res {
                            // Fall back to BackendClient::fetch_stream_status before failing.
                            if let Some(b) = backend.as_ref()
                                && let Ok(status) =
                                    b.fetch_stream_status(Platform::Twitch, &uid).await
                            {
                                Self::emit_signal_from_task(
                                    &tx,
                                    &waker,
                                    RuntimeSignal::StreamInfoLoaded {
                                        platform: Platform::Twitch,
                                        info: stream_editor_info_from_status(uid, status),
                                    },
                                );
                                return;
                            }
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::StreamInfoError {
                                    platform: Platform::Twitch,
                                    error: helix_err.to_string(),
                                },
                            );
                            return;
                        }
                    }

                    if let Some(b) = backend.as_ref() {
                        match b.fetch_stream_status(Platform::Twitch, &uid).await {
                            Ok(status) => Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::StreamInfoLoaded {
                                    platform: Platform::Twitch,
                                    info: stream_editor_info_from_status(uid, status),
                                },
                            ),
                            Err(err) => Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::StreamInfoError {
                                    platform: Platform::Twitch,
                                    error: err.to_string(),
                                },
                            ),
                        }
                    } else {
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::StreamInfoError {
                                platform: Platform::Twitch,
                                error: "Missing Twitch credentials".to_string(),
                            },
                        );
                    }
                });
            }
            Platform::Kick => {
                let accounts = self.account_store.clone();
                let kick_auth = self.kick_auth.clone();
                let api_url = self
                    .config
                    .endpoints
                    .kick_public_api_url
                    .trim_end_matches('/')
                    .to_string();
                let acc_id = account.id.clone();
                let uid = account.platform_user_id.clone();
                let slug = account.username.clone();
                self.tokio_rt.spawn(async move {
                    // Prefer BackendClient::fetch_stream_status (backend has KICK_CLIENT_ID app credentials),
                    // falling back to direct Kick public API with 401 token refresh if offline.
                    if let Some(b) = backend.as_ref()
                        && let Ok(status) = b.fetch_stream_status(Platform::Kick, &slug).await
                    {
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::StreamInfoLoaded {
                                platform: Platform::Kick,
                                info: stream_editor_info_from_status(uid, status),
                            },
                        );
                        return;
                    }

                    let mut token = match resolve_kick_access_token(
                        &accounts,
                        kick_auth.as_ref(),
                        &acc_id,
                        false,
                    )
                    .await
                    {
                        Ok(t) => t,
                        Err(err) => {
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::StreamInfoError {
                                    platform: Platform::Kick,
                                    error: err.to_string(),
                                },
                            );
                            return;
                        }
                    };
                    let http = crate::net::http::shared_http_client();
                    let url = format!("{api_url}/channels?slug={}", urlencoding::encode(&slug));
                    let mut resp = http
                        .get(&url)
                        .header("Authorization", format!("Bearer {token}"))
                        .send()
                        .await;
                    if let Ok(r) = &resp
                        && r.status().as_u16() == 401
                        && kick_auth.is_some()
                        && let Ok(fresh) =
                            resolve_kick_access_token(&accounts, kick_auth.as_ref(), &acc_id, true)
                                .await
                    {
                        token = fresh;
                        resp = http
                            .get(&url)
                            .header("Authorization", format!("Bearer {token}"))
                            .send()
                            .await;
                    }
                    match resp {
                        Ok(resp) if resp.status().is_success() => {
                            let val: serde_json::Value =
                                resp.json().await.unwrap_or(serde_json::Value::Null);
                            let ch = val
                                .get("data")
                                .and_then(serde_json::Value::as_array)
                                .and_then(|a| a.first());
                            let stream = ch.and_then(|c| c.get("stream"));
                            let cat = ch.and_then(|c| c.get("category"));
                            let info = StreamEditorInfo {
                                channel_id: uid,
                                is_live: stream
                                    .and_then(|s| s.get("is_live"))
                                    .and_then(serde_json::Value::as_bool)
                                    .unwrap_or(false),
                                viewers: stream
                                    .and_then(|s| s.get("viewer_count"))
                                    .and_then(serde_json::Value::as_u64)
                                    .unwrap_or(0),
                                title: ch
                                    .and_then(|c| c.get("stream_title"))
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                category_id: cat
                                    .and_then(|c| c.get("id"))
                                    .and_then(|v| {
                                        v.as_u64()
                                            .map(|n| n.to_string())
                                            .or_else(|| v.as_str().map(str::to_string))
                                    })
                                    .unwrap_or_default(),
                                category_name: cat
                                    .and_then(|c| c.get("name"))
                                    .and_then(serde_json::Value::as_str)
                                    .unwrap_or("")
                                    .to_string(),
                                loading: false,
                                saving: false,
                                last_saved_at: None,
                                error: None,
                            };
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::StreamInfoLoaded {
                                    platform: Platform::Kick,
                                    info,
                                },
                            );
                        }
                        Ok(resp) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::StreamInfoError {
                                platform: Platform::Kick,
                                error: format!("HTTP {}", resp.status().as_u16()),
                            },
                        ),
                        Err(err) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::StreamInfoError {
                                platform: Platform::Kick,
                                error: err.to_string(),
                            },
                        ),
                    }
                });
            }
            _ => {
                entry.loading = false;
            }
        }
    }

    pub fn search_stream_categories(&mut self, platform: Platform, query: String) {
        let trimmed = query.trim().to_string();
        if trimmed.is_empty() {
            self.stream_categories.remove(&platform);
            return;
        }
        if !self.network_enabled {
            return;
        }
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        let backend = self.backend.clone();
        match platform {
            Platform::Twitch => {
                let twitch_auth = self.twitch_auth_context();
                let acc = self.active_accounts.get(&Platform::Twitch).cloned();
                let coord = Arc::clone(&self.coordinator);
                self.tokio_rt.spawn(async move {
                    if let (Some(auth), Some(acc)) = (twitch_auth, acc) {
                        let creds = TwitchHelixCredentials {
                            access_token: auth.access_token,
                            client_id: auth.client_id,
                            user_id: acc.platform_user_id,
                        };
                        if let Ok(cats) = coord.helix().search_categories(&creds, &trimmed).await {
                            let items = cats
                                .into_iter()
                                .map(|c| StreamCategoryResult {
                                    id: c.id,
                                    name: c.name,
                                    box_art_url: (!c.box_art_url.is_empty())
                                        .then_some(c.box_art_url),
                                })
                                .collect();
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::CategorySearchResults {
                                    platform: Platform::Twitch,
                                    query: trimmed,
                                    items,
                                },
                            );
                            return;
                        }
                    }
                    if let Some(b) = backend
                        && let Ok(cats) = b.search_categories(Platform::Twitch, &trimmed).await
                    {
                        let items = cats
                            .into_iter()
                            .map(|c| StreamCategoryResult {
                                id: c.id,
                                name: c.name,
                                box_art_url: c.box_art_url,
                            })
                            .collect();
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::CategorySearchResults {
                                platform: Platform::Twitch,
                                query: trimmed,
                                items,
                            },
                        );
                    }
                });
            }
            Platform::Kick => {
                let acc = self.active_accounts.get(&Platform::Kick).cloned();
                let accounts = self.account_store.clone();
                let kick_auth = self.kick_auth.clone();
                let api_url = self
                    .config
                    .endpoints
                    .kick_public_api_url
                    .trim_end_matches('/')
                    .to_string();
                self.tokio_rt.spawn(async move {
                    // Route Kick category search through BackendClient first (uses Kick app creds).
                    if let Some(b) = backend
                        && let Ok(cats) = b.search_categories(Platform::Kick, &trimmed).await
                    {
                        let items = cats
                            .into_iter()
                            .map(|c| StreamCategoryResult {
                                id: c.id,
                                name: c.name,
                                box_art_url: c.box_art_url,
                            })
                            .collect();
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::CategorySearchResults {
                                platform: Platform::Kick,
                                query: trimmed,
                                items,
                            },
                        );
                        return;
                    }

                    let Some(acc) = acc else {
                        return;
                    };
                    let Ok(token) =
                        resolve_kick_access_token(&accounts, kick_auth.as_ref(), &acc.id, false)
                            .await
                    else {
                        return;
                    };
                    let http = crate::net::http::shared_http_client();
                    let url = format!("{api_url}/categories?q={}", urlencoding::encode(&trimmed));
                    if let Ok(resp) = http
                        .get(&url)
                        .header("Authorization", format!("Bearer {token}"))
                        .send()
                        .await
                        && resp.status().is_success()
                        && let Ok(val) = resp.json::<serde_json::Value>().await
                    {
                        let items = val
                            .get("data")
                            .and_then(serde_json::Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .take(10)
                                    .filter_map(|c| {
                                        let id = c.get("id").and_then(|v| {
                                            v.as_u64()
                                                .map(|n| n.to_string())
                                                .or_else(|| v.as_str().map(str::to_string))
                                        })?;
                                        let name = c.get("name")?.as_str()?.to_string();
                                        let box_art_url = c
                                            .get("thumbnail")
                                            .and_then(serde_json::Value::as_str)
                                            .map(str::to_string);
                                        Some(StreamCategoryResult {
                                            id,
                                            name,
                                            box_art_url,
                                        })
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::CategorySearchResults {
                                platform: Platform::Kick,
                                query: trimmed,
                                items,
                            },
                        );
                    }
                });
            }
            _ => {}
        }
    }

    pub fn update_stream_info(
        &mut self,
        platform: Platform,
        title: String,
        category_id: String,
        category_name: String,
    ) {
        let lang = self.effective_app_settings().language;
        let Some(account) = self.active_accounts.get(&platform).cloned() else {
            self.push_toast(
                tr(
                    lang,
                    "Connect an account first",
                    "Сначала подключите аккаунт",
                )
                .to_string(),
                true,
            );
            return;
        };
        let twitch_auth = self.twitch_auth_context();
        let backend = self.backend.clone();
        let entry = self.stream_info_cache.entry(platform).or_default();
        entry.saving = true;
        entry.error = None;
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);

        match platform {
            Platform::Twitch => {
                let Some(auth) = twitch_auth else {
                    entry.saving = false;
                    self.push_toast(
                        tr(
                            lang,
                            "Missing Twitch credentials",
                            "Отсутствуют учётные данные Twitch",
                        )
                        .to_string(),
                        true,
                    );
                    return;
                };
                let coord = Arc::clone(&self.coordinator);
                let uid = account.platform_user_id.clone();
                self.tokio_rt.spawn(async move {
                    let creds = TwitchHelixCredentials {
                        access_token: auth.access_token,
                        client_id: auth.client_id,
                        user_id: uid.clone(),
                    };
                    let cat_opt = (!category_id.trim().is_empty()).then_some(category_id.as_str());
                    let res = coord
                        .helix()
                        .update_channel_info(&creds, &uid, Some(&title), cat_opt)
                        .await
                        .map_err(|e| e.to_string());
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::StreamInfoSaved {
                            platform: Platform::Twitch,
                            title,
                            category_id,
                            category_name,
                            result: res,
                        },
                    );
                });
            }
            Platform::Kick => {
                let accounts = self.account_store.clone();
                let kick_auth = self.kick_auth.clone();
                let api_url = self
                    .config
                    .endpoints
                    .kick_public_api_url
                    .trim_end_matches('/')
                    .to_string();
                let acc_id = account.id.clone();
                let channel_slug = account.username.clone();
                self.tokio_rt.spawn(async move {
                    let cat_opt = (!category_id.trim().is_empty()).then_some(category_id.as_str());
                    let res = match resolve_kick_access_token(
                        &accounts,
                        kick_auth.as_ref(),
                        &acc_id,
                        false,
                    )
                    .await
                    {
                        Ok(mut token) => {
                            if let Some(b) = backend.as_ref() {
                                let first = b
                                    .update_kick_stream(
                                        &channel_slug,
                                        &token,
                                        Some(&title),
                                        cat_opt,
                                    )
                                    .await;
                                match first {
                                    Ok(()) => Ok(()),
                                    Err(ref err)
                                        if is_kick_auth_retryable(err) && kick_auth.is_some() =>
                                    {
                                        match resolve_kick_access_token(
                                            &accounts,
                                            kick_auth.as_ref(),
                                            &acc_id,
                                            true,
                                        )
                                        .await
                                        {
                                            Ok(fresh) => b
                                                .update_kick_stream(
                                                    &channel_slug,
                                                    &fresh,
                                                    Some(&title),
                                                    cat_opt,
                                                )
                                                .await
                                                .map_err(|e| e.to_string()),
                                            Err(e) => Err(e.to_string()),
                                        }
                                    }
                                    Err(err) => Err(err.to_string()),
                                }
                            } else {
                                let http = crate::net::http::shared_http_client();
                                let mut body = serde_json::json!({ "stream_title": title });
                                if let Ok(cat_num) = category_id.trim().parse::<u64>() {
                                    body["category_id"] = serde_json::json!(cat_num);
                                }
                                let url = format!("{api_url}/channels");
                                let mut resp = http
                                    .patch(&url)
                                    .header("Authorization", format!("Bearer {token}"))
                                    .json(&body)
                                    .send()
                                    .await;
                                if let Ok(r) = &resp
                                    && r.status().as_u16() == 401
                                    && kick_auth.is_some()
                                    && let Ok(fresh) = resolve_kick_access_token(
                                        &accounts,
                                        kick_auth.as_ref(),
                                        &acc_id,
                                        true,
                                    )
                                    .await
                                {
                                    token = fresh;
                                    resp = http
                                        .patch(&url)
                                        .header("Authorization", format!("Bearer {token}"))
                                        .json(&body)
                                        .send()
                                        .await;
                                }
                                match resp {
                                    Ok(r) if r.status().is_success() => Ok(()),
                                    Ok(r) => Err(format!("HTTP {}", r.status().as_u16())),
                                    Err(e) => Err(e.to_string()),
                                }
                            }
                        }
                        Err(err) => Err(err.to_string()),
                    };
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::StreamInfoSaved {
                            platform: Platform::Kick,
                            title,
                            category_id,
                            category_name,
                            result: res,
                        },
                    );
                });
            }
            _ => {
                entry.saving = false;
            }
        }
    }

    // ============================================================
    // Settings Persistence, Fonts, Audio, Uploader, Donations, Plugins, Sessions
    // ============================================================

    pub fn save_all_preferences(&mut self) -> Result<(), String> {
        let prev_overlay_port = self.overlay_server.as_ref().map(|h| h.port());
        let saved_app = self
            .settings_store
            .save_app_settings(&self.prefs.app_settings)
            .map_err(|e| e.to_string())?;
        self.prefs.app_settings = saved_app;
        self.settings_store
            .save_chat_rules(&self.prefs.chat_rules)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_notifications(&self.prefs.notifications)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_emote_preferences(&self.prefs.emote_preferences)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_message_similarity(&self.prefs.message_similarity)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_moderation_settings(&self.prefs.moderation_settings)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_streamer_mode(&self.prefs.streamer_mode)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_custom_commands(&self.prefs.custom_commands)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_action_bindings(&self.prefs.action_bindings)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_player_settings(&self.prefs.player_settings)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_chat_logging(&self.prefs.chat_logging)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_translation(&self.prefs.translation)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_chat_pause(&self.prefs.chat_pause)
            .map_err(|e| e.to_string())?;
        self.settings_store
            .save_image_uploader(&self.prefs.image_uploader)
            .map_err(|e| e.to_string())?;

        self.resolved_theme = resolve_theme_from_settings(&self.prefs.app_settings);
        self.readable_color_cache.clear();
        self.theme_dirty = true;
        self.tab_bar_revision = self.tab_bar_revision.wrapping_add(1);
        self.sync_show_twitch_join_part_flag();
        self.sync_updater_auto_check();
        self.batch_writer.set_retention(HistoryRetention {
            max_messages: self.prefs.chat_logging.max_messages.max(100),
            max_age_days: self.prefs.chat_logging.max_age_days,
        });
        self.cosmetics
            .set_preferences(self.prefs.emote_preferences.clone());
        self.rebuild_rules_engine();

        if self.network_enabled && prev_overlay_port != Some(self.prefs.app_settings.overlay.port) {
            self.restart_overlay_server(self.prefs.app_settings.overlay.port);
        }
        Ok(())
    }

    pub fn reload_all_preferences_from_store(&mut self) {
        if let Ok(loaded) = self.settings_store.load_all() {
            self.prefs = loaded;
            self.resolved_theme = resolve_theme_from_settings(&self.prefs.app_settings);
            self.readable_color_cache.clear();
            self.theme_dirty = true;
            self.sync_show_twitch_join_part_flag();
            self.sync_updater_auto_check();
            self.batch_writer.set_retention(HistoryRetention {
                max_messages: self.prefs.chat_logging.max_messages.max(100),
                max_age_days: self.prefs.chat_logging.max_age_days,
            });
            self.cosmetics
                .set_preferences(self.prefs.emote_preferences.clone());
            self.rebuild_rules_engine();
        }
        if let Ok(mut watched) = self.watched_store.find_all() {
            if let Ok(plugin_watched) = self.watched_store.find_all_plugin_channels() {
                watched.extend(plugin_watched);
            }
            self.watched_channels = watched;
            self.refresh_plugin_channels_snapshot();
        }
        for tab_id in self.prefs.chat_tabs.open_ids.clone() {
            if let Ok(layout) = self.settings_store.load_tab_layout(&tab_id) {
                self.tab_layouts.insert(tab_id, layout);
            }
        }
        self.rebuild_tab_channel_index();
        self.sync_active_watched_connections();
    }

    pub fn restart_overlay_server(&mut self, port: u16) {
        if let Some(old) = self.overlay_server.take() {
            old.stop();
        }
        if !self.network_enabled {
            return;
        }
        match self.tokio_rt.block_on(start_overlay_server(port)) {
            Ok(handle) => {
                self.overlay_server = Some(handle);
            }
            Err(err) => {
                self.push_toast(
                    format!("Failed to bind OBS overlay port {port}: {err}"),
                    true,
                );
            }
        }
    }

    pub fn test_notification_sound(&mut self, custom_path: Option<String>) {
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let trimmed = custom_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            match play_notification_sound(trimmed).await {
                Ok(()) => Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::Notice {
                        text: "Played notification sound".to_string(),
                        is_error: false,
                    },
                ),
                Err(err) => Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::Notice {
                        text: format!("Sound test failed: {err}"),
                        is_error: true,
                    },
                ),
            }
        });
    }

    pub fn flush_chat_logs(&mut self) {
        let lang = self.effective_app_settings().language;
        self.flush_persistence();
        self.push_toast(
            tr(lang, "Flushed pending chat logs", "Логи чата сохранены").to_string(),
            false,
        );
    }

    pub fn clear_favorite_emotes(&mut self) {
        let lang = self.effective_app_settings().language;
        self.prefs.emote_preferences.favorites.clear();
        let _ = self
            .settings_store
            .save_emote_preferences(&self.prefs.emote_preferences);
        self.cosmetics
            .set_preferences(self.prefs.emote_preferences.clone());
        self.push_toast(
            tr(lang, "Cleared favorite emotes", "Избранные смайлы очищены").to_string(),
            false,
        );
    }

    pub fn connect_twir_uploader(&mut self) {
        let uploader = self.image_uploader.clone();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            match uploader.start_twir_oauth_pkce().await {
                Ok((auth_url, completion)) => {
                    let _ = open_external_url(&auth_url).await;
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::Notice {
                            text: "Opened Twir uploader sign-in in browser".to_string(),
                            is_error: false,
                        },
                    );
                    let res = completion.await.map_err(|e| e.to_string());
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::TwirUploaderAuthFinished(res),
                    );
                }
                Err(err) => Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::TwirUploaderAuthFinished(Err(err.to_string())),
                ),
            }
        });
    }

    pub fn disconnect_twir_uploader(&mut self) {
        let lang = self.effective_app_settings().language;
        if let Some(stored) = load_twir_upload_tokens(&self.db) {
            let uploader = self.image_uploader.clone();
            let refresh_token = stored.refresh_token;
            self.tokio_rt.spawn(async move {
                let _ = uploader.revoke_twir_tokens(&refresh_token).await;
            });
        }
        let _ = self.db.delete_encrypted_secret(SECRET_TWIR_UPLOAD_TOKENS);
        let _ = self
            .db
            .delete_encrypted_secret(LEGACY_SECRET_TWIR_UPLOAD_TOKENS);
        self.twir_upload_connected = false;
        self.prefs.image_uploader.provider = crate::model::ImageUploaderProvider::Custom;
        let _ = self
            .settings_store
            .save_image_uploader(&self.prefs.image_uploader);
        self.push_toast(
            tr(
                lang,
                "Disconnected Twir image uploader",
                "Загрузчик изображений Twir отключён",
            )
            .to_string(),
            false,
        );
    }

    fn translation_key_secret_name(provider: TranslationProvider) -> &'static str {
        match provider {
            TranslationProvider::GoogleFree => "translation_key_google_free",
            TranslationProvider::MicrosoftFree => "translation_key_microsoft_free",
            TranslationProvider::Deepl => "translation_key_deepl",
            TranslationProvider::Libretranslate => "translation_key_libretranslate",
            TranslationProvider::GoogleCloud => "translation_key_google_cloud",
            TranslationProvider::Azure => "translation_key_azure",
        }
    }

    fn legacy_translation_key_secret_name(provider: TranslationProvider) -> &'static str {
        match provider {
            TranslationProvider::GoogleFree => "translation:google_free",
            TranslationProvider::MicrosoftFree => "translation:microsoft_free",
            TranslationProvider::Deepl => "translation:deepl",
            TranslationProvider::Libretranslate => "translation:libretranslate",
            TranslationProvider::GoogleCloud => "translation:google_cloud",
            TranslationProvider::Azure => "translation:azure",
        }
    }

    pub fn get_translation_api_key(&self, provider: TranslationProvider) -> Option<String> {
        self.db
            .get_encrypted_secret(Self::translation_key_secret_name(provider))
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.db
                    .get_encrypted_secret(Self::legacy_translation_key_secret_name(provider))
                    .ok()
                    .flatten()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
    }

    pub fn has_translation_api_key(&self, provider: TranslationProvider) -> bool {
        self.get_translation_api_key(provider).is_some()
    }

    pub fn save_translation_api_key(&mut self, provider: TranslationProvider, key: &str) {
        let lang = self.effective_app_settings().language;
        let trimmed = key.trim();
        if trimmed.is_empty() {
            self.push_toast(
                tr(
                    lang,
                    "Clipboard does not contain an API key",
                    "Буфер обмена не содержит API-ключ",
                )
                .to_string(),
                true,
            );
            return;
        }
        match self
            .db
            .set_encrypted_secret(Self::translation_key_secret_name(provider), trimmed)
        {
            Ok(()) => self.push_toast(
                tr(
                    lang,
                    "Saved encrypted translation API key",
                    "API-ключ переводчика сохранён",
                )
                .to_string(),
                false,
            ),
            Err(err) => self.push_toast(
                format!(
                    "{}: {err}",
                    tr(
                        lang,
                        "Failed to save API key",
                        "Не удалось сохранить API-ключ"
                    )
                ),
                true,
            ),
        }
    }

    pub fn remove_translation_api_key(&mut self, provider: TranslationProvider) {
        let lang = self.effective_app_settings().language;
        let _ = self
            .db
            .delete_encrypted_secret(Self::translation_key_secret_name(provider));
        let _ = self
            .db
            .delete_encrypted_secret(Self::legacy_translation_key_secret_name(provider));
        self.push_toast(
            tr(
                lang,
                "Removed translation API key",
                "API-ключ переводчика удалён",
            )
            .to_string(),
            false,
        );
    }

    // ── Twitch Channel Points & Manual Web OAuth Session ────────────────────

    pub fn connect_twitch_points(&mut self) {
        let Some(auth) = self.twitch_auth.clone() else {
            self.push_toast("Twitch auth is not configured".to_string(), true);
            return;
        };
        let Some(expected_uid) = self
            .active_accounts
            .get(&Platform::Twitch)
            .map(|a| a.platform_user_id.clone())
        else {
            self.push_toast(
                "Sign in to a Twitch account first before connecting Channel Points".to_string(),
                true,
            );
            return;
        };
        let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        self.twitch_auth_cancel_tx = Some(cancel_tx);
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            match auth.request_points_device_code().await {
                Ok(attempt) => {
                    let prompt = attempt.prompt();
                    let _ = open_external_url(&prompt.url).await;
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::DeviceCodePrompt(prompt),
                    );
                    let res = auth
                        .complete_points_device_login(&attempt, &expected_uid, Some(cancel_rx))
                        .await
                        .map(Some)
                        .map_err(|e| e.to_string());
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::TwitchPointsSessionUpdated(res),
                    );
                }
                Err(err) => Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::TwitchPointsSessionUpdated(Err(err.to_string())),
                ),
            }
        });
    }

    pub fn disconnect_twitch_points(&mut self) {
        if let Some(auth) = &self.twitch_auth {
            let _ = auth.clear_points_session();
        }
        self.twitch_points_session = None;
        self.push_toast(
            "Disconnected Twitch Channel Points session".to_string(),
            false,
        );
    }

    pub fn set_twitch_web_session_token(&mut self, raw_token: String) {
        let Some(auth) = self.twitch_auth.clone() else {
            self.push_toast("Twitch auth is not configured".to_string(), true);
            return;
        };
        let expected_uid = self
            .active_accounts
            .get(&Platform::Twitch)
            .map(|a| a.platform_user_id.clone());
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let res = auth
                .save_manual_web_session(&raw_token, expected_uid.as_deref())
                .await
                .map(Some)
                .map_err(|e| e.to_string());
            Self::emit_signal_from_task(&tx, &waker, RuntimeSignal::TwitchWebSessionUpdated(res));
        });
    }

    pub fn disconnect_twitch_web_session(&mut self) {
        if let Some(auth) = &self.twitch_auth {
            let _ = auth.clear_web_session();
        }
        self.twitch_web_session = None;
        self.push_toast("Disconnected Twitch web session".to_string(), false);
    }

    // ── Donations ───────────────────────────────────────────────────────────

    fn donation_supervisor_config(&self) -> DonationSupervisorConfig {
        DonationSupervisorConfig {
            endpoints: DonationEndpoints::default(),
            db: Some(self.db.clone()),
            backend_url: self.backend.as_ref().map(|b| b.base_url().to_string()),
            backend_client_secret: self.backend.as_ref().map(|b| b.client_secret().to_string()),
            donationalerts_client_id: self.config.oauth_clients.donationalerts_client_id.clone(),
            donatex_client_id: self.config.oauth_clients.donatex_client_id.clone(),
        }
    }

    pub fn supports_donation_browser_oauth(&self, provider: DonationProvider) -> bool {
        match provider {
            DonationProvider::DonationAlerts => {
                self.config.oauth_clients.donationalerts_client_id.is_some()
            }
            DonationProvider::DonateX => self.config.oauth_clients.donatex_client_id.is_some(),
            DonationProvider::MemeAlerts => self.backend.is_some(),
            DonationProvider::DonatePay | DonationProvider::Streamlabs => false,
        }
    }

    fn restore_saved_donation_providers(&mut self) {
        for provider in DonationProvider::ALL {
            if let Some(cred) = load_saved_donation_credential(&self.db, provider) {
                self.start_donation_connector_with_credential(provider, cred);
            }
        }
    }

    fn attach_donation_channels(
        &self,
        mut don_rx: mpsc::UnboundedReceiver<DonationChatEntry>,
        mut stat_rx: mpsc::UnboundedReceiver<DonationStatus>,
    ) {
        let tx1 = self.ui_tx.clone();
        let waker1 = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            while let Some(entry) = don_rx.recv().await {
                Self::emit_signal_from_task(&tx1, &waker1, RuntimeSignal::DonationReceived(entry));
            }
        });
        let tx2 = self.ui_tx.clone();
        let waker2 = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            while let Some(stat) = stat_rx.recv().await {
                Self::emit_signal_from_task(
                    &tx2,
                    &waker2,
                    RuntimeSignal::DonationStatusChanged(stat),
                );
            }
        });
    }

    fn start_donation_connector_with_credential(
        &mut self,
        provider: DonationProvider,
        credential: DonationCredential,
    ) {
        if let Some(old) = self.donation_handles.remove(&provider) {
            old.stop();
        }
        let st = self.donation_states.entry(provider).or_default();
        st.connecting = true;
        st.authorizing = false;
        st.error = None;

        if !self.network_enabled {
            st.connecting = false;
            st.connected = true;
            return;
        }

        let cfg = self.donation_supervisor_config();
        let (don_tx, don_rx) = mpsc::unbounded_channel();
        let (stat_tx, stat_rx) = mpsc::unbounded_channel();
        let handle = {
            let _guard = self.tokio_rt.enter();
            spawn_supervised_donation_connector(credential, cfg, don_tx, stat_tx)
        };
        self.donation_handles.insert(provider, handle);
        self.attach_donation_channels(don_rx, stat_rx);
    }

    pub fn connect_donation_provider(&mut self, provider: DonationProvider, credential: String) {
        let parsed = match DonationCredential::parse_stored(provider, &credential) {
            Ok(cred) => cred,
            Err(_) => {
                self.push_toast(
                    format!("Provide a valid {} token / API key", provider.label()),
                    true,
                );
                return;
            }
        };
        if provider.is_shareable() {
            self.set_donation_sharing(provider, true);
        }
        let _ = save_donation_credential(&self.db, &parsed);
        self.start_donation_connector_with_credential(provider, parsed);
    }

    pub fn connect_donation_provider_oauth(&mut self, provider: DonationProvider) {
        if !self.supports_donation_browser_oauth(provider) {
            self.push_toast(
                format!("{} browser sign-in is not configured", provider.label()),
                true,
            );
            return;
        }
        if provider.is_shareable() {
            self.set_donation_sharing(provider, true);
        }
        if let Some(old) = self.donation_handles.remove(&provider) {
            old.stop();
        }
        let st = self.donation_states.entry(provider).or_default();
        st.connected = false;
        st.connecting = false;
        st.authorizing = true;
        st.error = None;

        if !self.network_enabled {
            return;
        }

        let cfg = self.donation_supervisor_config();
        let (don_tx, don_rx) = mpsc::unbounded_channel();
        let (stat_tx, stat_rx) = mpsc::unbounded_channel();
        let handle = {
            let _guard = self.tokio_rt.enter();
            spawn_oauth_donation_connector(
                provider,
                cfg,
                |url| async move { open_external_url(&url).await.map_err(|e| e.to_string()) },
                don_tx,
                stat_tx,
            )
        };
        self.donation_handles.insert(provider, handle);
        self.attach_donation_channels(don_rx, stat_rx);
    }

    pub fn disconnect_donation_provider(&mut self, provider: DonationProvider) {
        let saved_donatex_refresh = if provider == DonationProvider::DonateX {
            load_saved_donation_credential(&self.db, DonationProvider::DonateX)
                .and_then(|c| c.refresh_token().map(str::to_string))
        } else {
            None
        };
        if let Some(handle) = self.donation_handles.remove(&provider) {
            handle.stop();
        }
        let _ = delete_donation_credential(&self.db, provider);
        if provider.is_shareable() {
            let _ = save_donation_sharing(&self.db, provider, true);
        }
        let st = self.donation_states.entry(provider).or_default();
        st.connected = false;
        st.connecting = false;
        st.authorizing = false;
        st.share_with_viewers = provider.is_shareable();
        st.error = None;
        self.sync_donation_share_identities();
        if let (Some(rt), Some(cid)) = (
            saved_donatex_refresh,
            self.config.oauth_clients.donatex_client_id.clone(),
        ) && self.network_enabled
        {
            let base = DonationEndpoints::default().donatex_connect_base;
            self.tokio_rt.spawn(async move {
                revoke_donatex_token(&base, &cid, &rt).await;
            });
        }
        self.push_toast(format!("Disconnected {}", provider.label()), false);
    }

    pub fn set_donation_sharing(&mut self, provider: DonationProvider, share: bool) {
        if !provider.is_shareable() {
            return;
        }
        self.donation_states
            .entry(provider)
            .or_default()
            .share_with_viewers = share;
        let _ = save_donation_sharing(&self.db, provider, share);
        self.sync_donation_share_identities();
    }

    pub fn sync_donation_share_identities(&self) {
        if !self.network_enabled {
            return;
        }
        let Some(backend) = self.backend.clone() else {
            return;
        };
        let sharing_active = self
            .donation_states
            .iter()
            .any(|(p, st)| p.is_shareable() && st.connected && st.share_with_viewers);
        let identities = if sharing_active {
            let mut out = Vec::new();
            for platform in [Platform::Twitch, Platform::Kick] {
                if let Some(acc) = self.active_accounts.get(&platform)
                    && let Ok(Some(tok)) = self.account_store.get_tokens(&acc.id)
                    && !tok.access_token.trim().is_empty()
                {
                    out.push(DonationShareIdentity {
                        platform,
                        access_token: tok.access_token,
                    });
                }
            }
            out
        } else {
            Vec::new()
        };
        self.tokio_rt.spawn(async move {
            let _ = backend.set_donation_share_identities(identities).await;
        });
    }

    // ── Plugins ─────────────────────────────────────────────────────────────

    fn build_plugin_channel_list(
        active_accounts: &HashMap<Platform, Account>,
        watched_channels: &[WatchedChannel],
    ) -> Vec<PluginChannel> {
        let mut out = Vec::new();
        for (&platform, acc) in active_accounts {
            if !acc.username.is_empty() {
                out.push(PluginChannel {
                    platform: platform.as_str().to_string(),
                    id: platform.normalize_channel_id(&acc.username),
                    name: acc.display_name.clone(),
                    watched_channel_id: None,
                });
            }
        }
        for wc in watched_channels {
            let platform = wc
                .plugin_platform
                .clone()
                .unwrap_or_else(|| wc.platform.as_str().to_string());
            out.push(PluginChannel {
                platform,
                id: wc.channel_slug.clone(),
                name: wc.display_name.clone(),
                watched_channel_id: Some(wc.id.clone()),
            });
        }
        out
    }

    fn refresh_plugin_channels_snapshot(&self) {
        if let Ok(mut guard) = self.plugin_channels_snapshot.write() {
            *guard = Self::build_plugin_channel_list(&self.active_accounts, &self.watched_channels);
        }
    }

    fn recompute_plugin_subscribed_events(&mut self) {
        let mut mask = 0u8;
        for reg in self.plugin_registrations.values() {
            for ev in &reg.events {
                match ev.as_str() {
                    "message" => mask |= PLUGIN_EV_MESSAGE,
                    "channelStatus" => mask |= PLUGIN_EV_CHANNEL_STATUS,
                    "chatEvent" => mask |= PLUGIN_EV_CHAT_EVENT,
                    "roomState" => mask |= PLUGIN_EV_ROOM_STATE,
                    "moderation" => mask |= PLUGIN_EV_MODERATION,
                    "chatCleared" => mask |= PLUGIN_EV_CHAT_CLEARED,
                    _ => {}
                }
            }
        }
        self.plugin_subscribed_events = mask;
    }

    fn teardown_plugin_runtime_state(&mut self, plugin_id: &str) {
        self.plugin_registrations.remove(plugin_id);
        self.recompute_plugin_subscribed_events();
        let dropped: Vec<String> = self
            .active_plugin_transports
            .iter()
            .filter(|(_, c)| c.plugin_id == plugin_id)
            .map(|(wid, _)| wid.clone())
            .collect();
        for wid in dropped {
            if let Some(conn) = self.active_plugin_transports.remove(&wid)
                && let Some(cid) = conn.connection_id
            {
                self.plugin_conn_index.remove(&(conn.plugin_id, cid));
            }
            self.connection_states.insert(
                wid,
                PlatformConnectionState {
                    platform: Platform::Plugin,
                    status: PlatformStatus::Disconnected,
                    error: None,
                    mode: ConnectionMode::Anonymous,
                    channel_login: None,
                    channel_id: None,
                },
            );
        }
    }

    /// Returns all currently registered transports across running plugins as
    /// `(plugin_platform, plugin_id, display_name, can_send)`.
    pub fn available_plugin_transports(&self) -> Vec<(String, String, String, bool)> {
        let mut out = Vec::new();
        for (plugin_id, reg) in &self.plugin_registrations {
            for t in &reg.transports {
                out.push((
                    format!("plugin:{plugin_id}:{}", t.id),
                    plugin_id.clone(),
                    t.name.clone(),
                    t.can_send,
                ));
            }
        }
        out.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
        out
    }

    pub fn plugin_transport_can_send(&self, plugin_platform: &str) -> bool {
        let Some((plugin_id, transport_id)) = Self::parse_plugin_platform(plugin_platform) else {
            return false;
        };
        self.plugin_registrations
            .get(plugin_id)
            .and_then(|reg| reg.transports.iter().find(|t| t.id == transport_id))
            .is_some_and(|t| t.can_send)
    }

    fn parse_plugin_platform(plugin_platform: &str) -> Option<(&str, &str)> {
        let rest = plugin_platform.strip_prefix("plugin:")?;
        let (plugin_id, transport_id) = rest.split_once(':')?;
        if plugin_id.is_empty() || transport_id.is_empty() {
            return None;
        }
        Some((plugin_id, transport_id))
    }

    pub fn add_plugin_watched_channel(
        &mut self,
        plugin_platform: &str,
        transport_name: &str,
        raw_slug: &str,
        open_new_tab: bool,
        target_panel_id: Option<&str>,
    ) -> Result<WatchedChannel, String> {
        if let Some(panel_id) = target_panel_id
            && self.is_protected_home_main_panel(&self.active_tab_id, panel_id)
        {
            return Err(self.protected_home_main_error());
        }
        let slug = raw_slug.trim().to_string();
        if slug.is_empty() {
            return Err("Channel name cannot be empty".to_string());
        }
        let wc = self
            .watched_store
            .upsert_plugin_channel(plugin_platform, &slug, transport_name)
            .map_err(|e| e.to_string())?;
        if let Some(existing) = self.watched_channels.iter_mut().find(|w| w.id == wc.id) {
            *existing = wc.clone();
        } else {
            self.watched_channels.push(wc.clone());
        }
        self.refresh_plugin_channels_snapshot();
        self.rebuild_tab_channel_index();

        if let Some(panel_id) = target_panel_id {
            let content = PanelContent::watched(wc.id.clone(), None);
            self.replace_pane_content(panel_id, content)?;
        } else if open_new_tab {
            if !self.prefs.chat_tabs.open_ids.contains(&wc.id) {
                self.prefs.chat_tabs.open_ids.push(wc.id.clone());
                let _ = self.settings_store.save_chat_tabs(&self.prefs.chat_tabs);
            }
            let layout = self
                .settings_store
                .load_tab_layout(&wc.id)
                .unwrap_or_else(|_| {
                    WatchedChannelsLayout::default_for_tab(
                        &wc.id,
                        true,
                        Utc::now().timestamp_millis(),
                    )
                });
            self.tab_layouts.insert(wc.id.clone(), layout);
            self.rebuild_tab_channel_index();
            self.select_tab(&wc.id);
        }

        self.rebuild_tab_channel_index();
        self.sync_active_watched_connections();
        self.sync_active_plugin_transport_connections_now();
        Ok(wc)
    }

    pub fn home_plugin_channels(&self) -> Vec<WatchedChannel> {
        self.prefs
            .home_plugin_channels
            .iter()
            .filter_map(|wid| self.watched_channel_by_id(wid).cloned())
            .filter(WatchedChannel::is_plugin_transport)
            .collect()
    }

    pub fn is_home_plugin_channel(&self, watched_channel_id: &str) -> bool {
        self.prefs
            .home_plugin_channels
            .iter()
            .any(|id| id == watched_channel_id)
    }

    pub fn add_home_plugin_channel(&mut self, watched_channel_id: &str) -> Result<(), String> {
        let lang = self.effective_app_settings().language;
        let wc = self
            .watched_channel_by_id(watched_channel_id)
            .filter(|w| w.is_plugin_transport())
            .cloned()
            .ok_or_else(|| {
                tr(
                    lang,
                    "Plugin channel was not found.",
                    "Канал плагина не найден.",
                )
                .to_string()
            })?;

        if !self.is_home_plugin_channel(&wc.id) {
            if self.prefs.home_plugin_channels.len() >= MAX_HOME_PLUGIN_CHANNELS {
                return Err(tr(
                    lang,
                    "Maximum number of plugin sources in My channels reached.",
                    "Достигнут лимит источников плагинов в «Моих каналах».",
                )
                .to_string());
            }
            let mut next = self.prefs.home_plugin_channels.clone();
            next.push(wc.id.clone());
            self.settings_store
                .save_home_plugin_channels(&next)
                .map_err(|e| e.to_string())?;
            self.prefs.home_plugin_channels = next;
        }

        // Mirror any already buffered messages from this plugin channel into the Home timeline.
        let buf_key = channel_buffer_key(wc.platform, &wc.buffer_channel_id());
        let existing_rows: Vec<Arc<EnrichedChatRow>> = self
            .channel_messages
            .get(&buf_key)
            .map(|d| d.iter().cloned().collect())
            .unwrap_or_default();
        for row in existing_rows {
            self.push_row_to_buffer(HOME_TAB_ID, row, HOME_BUFFER_CAPACITY);
        }

        self.rebuild_tab_channel_index();
        self.sync_active_watched_connections();
        self.sync_active_plugin_transport_connections_now();
        Ok(())
    }

    pub fn remove_home_plugin_channel(&mut self, watched_channel_id: &str) -> Result<(), String> {
        let Some(pos) = self
            .prefs
            .home_plugin_channels
            .iter()
            .position(|id| id == watched_channel_id)
        else {
            return Ok(());
        };
        let removed_channel_id = self
            .watched_channel_by_id(watched_channel_id)
            .map(|wc| wc.buffer_channel_id().into_owned());

        let mut next = self.prefs.home_plugin_channels.clone();
        next.remove(pos);
        self.settings_store
            .save_home_plugin_channels(&next)
            .map_err(|e| e.to_string())?;
        self.prefs.home_plugin_channels = next;

        if let Some(ref target_ch) = removed_channel_id
            && let Some(deque) = self.channel_messages.get_mut(HOME_TAB_ID)
        {
            let before = deque.len();
            let mut removed_identities = Vec::new();
            deque.retain(|row| {
                let drop_row = row.message.platform == Platform::Plugin
                    && row.message.channel_id == *target_ch;
                if drop_row {
                    removed_identities.push(chat_message_identity(
                        row.message.platform,
                        &row.message.channel_id,
                        &row.message.id,
                    ));
                }
                !drop_row
            });
            if deque.len() != before {
                if let Some(identities) = self.channel_identities.get_mut(HOME_TAB_ID) {
                    for ident in removed_identities {
                        identities.remove(&ident);
                    }
                }
                self.bump_buffer_revision(HOME_TAB_ID);
            }
        }

        self.rebuild_tab_channel_index();
        self.sync_active_watched_connections();
        self.sync_active_plugin_transport_connections_now();
        Ok(())
    }

    pub fn move_plugin_channel_to_home(
        &mut self,
        watched_channel_id: &str,
        source_tab_id: &str,
        source_panel_id: &str,
    ) -> Result<(), String> {
        let lang = self.effective_app_settings().language;
        let panel_count = self
            .tab_layouts
            .get(source_tab_id)
            .map_or(1, |layout| layout.root.panel_count());
        if source_tab_id != HOME_TAB_ID
            && panel_count == 1
            && self
                .prefs
                .chat_tabs
                .metadata
                .get(source_tab_id)
                .is_some_and(|meta| meta.locked)
        {
            return Err(tr(
                lang,
                "Unlock the tab before moving it to My channels.",
                "Снимите блокировку вкладки перед перемещением в «Мои каналы».",
            )
            .to_string());
        }

        self.add_home_plugin_channel(watched_channel_id)?;

        let panel_matches = self.tab_layouts.get(source_tab_id).is_some_and(|layout| {
            matches!(
                layout.root.find_node(source_panel_id),
                Some(LayoutNode::Panel {
                    content: PanelContent::Watched { channel_id, .. },
                    ..
                }) if channel_id == watched_channel_id
            )
        });
        if panel_matches {
            if panel_count > 1 && self.active_tab_id == source_tab_id {
                let _ = self.close_pane(source_panel_id);
            } else if source_tab_id != HOME_TAB_ID {
                self.close_tab(source_tab_id);
            }
        }

        self.select_tab(HOME_TAB_ID);
        Ok(())
    }

    fn sync_active_plugin_transport_connections_now(&mut self) {
        let plugin_ids: Vec<String> = self
            .open_watched_channel_ids()
            .into_iter()
            .filter(|wid| {
                self.watched_channel_by_id(wid)
                    .is_some_and(WatchedChannel::is_plugin_transport)
            })
            .collect();
        self.sync_active_plugin_transport_connections(&plugin_ids);
    }

    fn sync_active_plugin_transport_connections(&mut self, desired_ids: &[String]) {
        let Some(host) = self.plugin_host.clone() else {
            return;
        };
        let desired_set: HashSet<&str> = desired_ids.iter().map(String::as_str).collect();

        let to_disconnect: Vec<String> = self
            .active_plugin_transports
            .keys()
            .filter(|wid| !desired_set.contains(wid.as_str()))
            .cloned()
            .collect();
        for wid in to_disconnect {
            if let Some(conn) = self.active_plugin_transports.remove(&wid)
                && let Some(conn_id) = conn.connection_id
            {
                self.plugin_conn_index
                    .remove(&(conn.plugin_id.clone(), conn_id));
                let host_dc = Arc::clone(&host);
                let plugin_id = conn.plugin_id;
                self.tokio_rt.spawn(async move {
                    let _ = host_dc.disconnect_transport(&plugin_id, conn_id).await;
                });
            }
        }

        for wid in desired_ids {
            if self.active_plugin_transports.contains_key(wid) {
                continue;
            }
            let Some(wc) = self.watched_channel_by_id(wid).cloned() else {
                continue;
            };
            let Some(ref pp) = wc.plugin_platform else {
                continue;
            };
            let Some((plugin_id, transport_id)) = Self::parse_plugin_platform(pp) else {
                continue;
            };
            let transport_registered = self
                .plugin_registrations
                .get(plugin_id)
                .is_some_and(|reg| reg.transports.iter().any(|t| t.id == transport_id));
            if !transport_registered {
                continue;
            }

            let conn = ActivePluginTransportConn {
                plugin_id: plugin_id.to_string(),
                plugin_platform: pp.clone(),
                channel_slug: wc.channel_slug.clone(),
                connection_id: None,
            };
            self.active_plugin_transports.insert(wid.clone(), conn);
            self.connection_states.insert(
                wid.clone(),
                PlatformConnectionState {
                    platform: Platform::Plugin,
                    status: PlatformStatus::Connecting,
                    error: None,
                    mode: ConnectionMode::Anonymous,
                    channel_login: Some(wc.channel_slug.clone()),
                    channel_id: Some(wc.channel_slug.clone()),
                },
            );

            let host_conn = Arc::clone(&host);
            let tx = self.ui_tx.clone();
            let waker = Arc::clone(&self.waker);
            let wid_owned = wid.clone();
            let plugin_id_owned = plugin_id.to_string();
            let transport_id_owned = transport_id.to_string();
            let slug = wc.channel_slug.clone();
            self.tokio_rt.spawn(async move {
                let res = host_conn
                    .connect_transport(&plugin_id_owned, &transport_id_owned, &slug)
                    .await
                    .map_err(|e| e.to_string());
                Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::PluginTransportConnected {
                        watched_channel_id: wid_owned,
                        plugin_id: plugin_id_owned,
                        result: res,
                    },
                );
            });
        }
    }

    pub fn send_plugin_transport_message(
        &mut self,
        pane_id: String,
        watched_channel_id: &str,
        text: String,
        keep_input: bool,
    ) {
        let Some(host) = self.plugin_host.clone() else {
            return;
        };
        let Some(conn) = self.active_plugin_transports.get(watched_channel_id) else {
            self.push_toast("Plugin channel is not connected".to_string(), true);
            return;
        };
        let Some(conn_id) = conn.connection_id else {
            self.push_toast("Plugin channel is still connecting".to_string(), true);
            return;
        };
        let plugin_id = conn.plugin_id.clone();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        let submitted = text.clone();
        self.tokio_rt.spawn(async move {
            let res = host
                .send_transport_message(&plugin_id, conn_id, &text)
                .await
                .map(|()| SendChatOutcome::VkPlaySent)
                .map_err(|e| e.to_string());
            Self::emit_signal_from_task(
                &tx,
                &waker,
                RuntimeSignal::SendFinished {
                    pane_id,
                    submitted,
                    keep_input,
                    result: res,
                    local_echo: None,
                },
            );
        });
    }

    fn utf16_inclusive_to_char_span(
        text: &str,
        start_u16: usize,
        end_u16: usize,
    ) -> Option<EmoteSpan> {
        if start_u16 > end_u16 {
            return None;
        }
        let mut u16_pos = 0usize;
        let mut start_char = None;
        let mut end_char = None;
        for (char_idx, ch) in text.chars().enumerate() {
            let len16 = ch.len_utf16();
            let ch_end_u16 = u16_pos + len16 - 1;
            if start_char.is_none() && start_u16 >= u16_pos && start_u16 <= ch_end_u16 {
                start_char = Some(char_idx);
            }
            if end_u16 >= u16_pos && end_u16 <= ch_end_u16 {
                end_char = Some(char_idx);
                break;
            }
            u16_pos += len16;
        }
        match (start_char, end_char) {
            (Some(s), Some(e)) if s <= e => Some(EmoteSpan { start: s, end: e }),
            _ => None,
        }
    }

    fn ingest_plugin_transport_message(
        &mut self,
        plugin_id: &str,
        connection_id: u64,
        msg: PluginTransportMessage,
    ) -> bool {
        let Some(wid) = self
            .plugin_conn_index
            .get(&(plugin_id.to_string(), connection_id))
            .cloned()
        else {
            return false;
        };
        let Some(conn) = self.active_plugin_transports.get(&wid) else {
            return false;
        };
        let author_id = msg
            .author
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("remote")
            .to_string();
        let author_name = msg
            .author
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown")
            .to_string();
        let author_username = msg
            .author
            .get("username")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let author_color = msg
            .author
            .get("color")
            .and_then(|v| v.as_str())
            .map(str::to_string);

        let mut emotes = Vec::new();
        if let Some(raw_emotes) = msg.emotes {
            for item in raw_emotes {
                let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(image_url) = item.get("imageUrl").and_then(|v| v.as_str()) else {
                    continue;
                };
                let Some(raw_positions) = item.get("positions").and_then(|v| v.as_array()) else {
                    continue;
                };
                let mut positions = Vec::new();
                for pos in raw_positions {
                    let Some(s) = pos.get("start").and_then(|v| v.as_u64()) else {
                        continue;
                    };
                    let Some(e) = pos.get("end").and_then(|v| v.as_u64()) else {
                        continue;
                    };
                    if let Some(span) =
                        Self::utf16_inclusive_to_char_span(&msg.text, s as usize, e as usize)
                    {
                        positions.push(span);
                    }
                }
                if positions.is_empty() {
                    continue;
                }
                let aspect_ratio = item
                    .get("aspectRatio")
                    .and_then(|v| v.as_f64())
                    .map(|v| v as f32);
                emotes.push(EmoteOccurrence {
                    id: id.to_string(),
                    name: name.to_string(),
                    image_url: image_url.to_string(),
                    scale_urls: None,
                    positions,
                    aspect_ratio,
                    source: Some(EmoteSource::Channel),
                    provider: None,
                    animated: None,
                    zero_width: None,
                    modifier: None,
                });
            }
        }

        let normalized = NormalizedChatMessage {
            id: format!(
                "plugin:{}:{}:{}",
                conn.plugin_platform, conn.channel_slug, msg.id
            ),
            local_twitch_echo_id: None,
            platform: Platform::Plugin,
            channel_id: format!("{}/{}", conn.plugin_platform, conn.channel_slug),
            author: ChatAuthor {
                id: author_id,
                username: author_username,
                display_name: author_name,
                color: author_color,
                avatar_url: None,
                badges: Vec::new(),
            },
            text: msg.text,
            emotes,
            timestamp_ms: msg.timestamp.unwrap_or_else(now_unix_ms),
            kind: MessageKind::Message,
            metadata: None,
            reply: None,
            delivery: None,
        };

        let is_live = !msg.historical.unwrap_or(false);
        self.ingest_message_inner(normalized, is_live)
    }

    fn apply_plugin_transport_status(
        &mut self,
        plugin_id: &str,
        connection_id: u64,
        status: crate::integrations::PluginTransportStatus,
    ) -> bool {
        let Some(wid) = self
            .plugin_conn_index
            .get(&(plugin_id.to_string(), connection_id))
            .cloned()
        else {
            return false;
        };
        let mapped = match status.status.as_str() {
            "connected" => PlatformStatus::Connected,
            "connecting" => PlatformStatus::Connecting,
            "error" => PlatformStatus::Error,
            _ => PlatformStatus::Disconnected,
        };
        let slug = self
            .active_plugin_transports
            .get(&wid)
            .map(|c| c.channel_slug.clone());
        let state = PlatformConnectionState {
            platform: Platform::Plugin,
            status: mapped,
            error: status.error,
            mode: ConnectionMode::Anonymous,
            channel_login: slug.clone(),
            channel_id: slug,
        };
        let changed = self.connection_states.get(&wid) != Some(&state);
        if changed {
            self.connection_states.insert(wid, state);
        }
        changed
    }

    fn ingest_plugin_system_message(&mut self, channel: &PluginChannel, text: &str) -> bool {
        let (platform, channel_id) = if channel.platform.starts_with("plugin:") {
            (
                Platform::Plugin,
                format!("{}/{}", channel.platform, channel.id),
            )
        } else {
            let Ok(plat) = channel.platform.parse::<Platform>() else {
                return false;
            };
            (plat, plat.normalize_channel_id(&channel.id))
        };
        let synthetic = NormalizedChatMessage {
            id: format!("plugin-sys-{}", Uuid::new_v4()),
            local_twitch_echo_id: None,
            platform,
            channel_id,
            author: ChatAuthor {
                id: "system".to_string(),
                username: None,
                display_name: String::new(),
                color: None,
                avatar_url: None,
                badges: Vec::new(),
            },
            text: text.to_string(),
            emotes: Vec::new(),
            timestamp_ms: now_unix_ms(),
            kind: MessageKind::System,
            metadata: None,
            reply: None,
            delivery: None,
        };
        // Local system messages stay out of the plugin event stream and live overlay.
        self.ingest_message_inner(synthetic, false)
    }

    fn dispatch_plugin_host_send(&mut self, channel: &PluginChannel, text: &str) {
        if channel.platform.starts_with("plugin:") {
            if let Some(wid) = channel.watched_channel_id.as_deref() {
                self.send_plugin_transport_message(String::new(), wid, text.to_string(), true);
            }
            return;
        }
        let Ok(platform) = channel.platform.parse::<Platform>() else {
            return;
        };
        let coord = Arc::clone(&self.coordinator);
        let slug = platform.normalize_channel_id(&channel.id);
        let watched_id = channel.watched_channel_id.clone();
        let msg = text.to_string();
        self.tokio_rt.spawn(async move {
            let _ = coord
                .send_message(platform, &slug, &msg, None, None, watched_id.as_deref())
                .await;
        });
    }

    pub fn has_plugin_command(&self, command_name: &str) -> bool {
        self.plugin_registrations.values().any(|reg| {
            reg.commands
                .iter()
                .any(|c| c.eq_ignore_ascii_case(command_name))
        })
    }

    pub fn invoke_plugin_command(
        &mut self,
        command_name: &str,
        text: String,
        args: Vec<String>,
        channel: Option<PluginChannel>,
    ) {
        let Some(host) = self.plugin_host.clone() else {
            return;
        };
        let cmd = command_name.to_string();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let res = host
                .invoke_command(
                    &cmd,
                    PluginCommandInput {
                        text,
                        args,
                        channel,
                    },
                )
                .await
                .map(|_| ())
                .map_err(|e| e.to_string());
            Self::emit_signal_from_task(
                &tx,
                &waker,
                RuntimeSignal::PluginCommandFinished {
                    command: cmd,
                    result: res,
                },
            );
        });
    }

    pub fn install_plugin_from_source(&mut self, source_input: &str) {
        let trimmed = source_input.trim();
        if trimmed.is_empty() {
            self.push_toast(
                "Enter a local plugin path or HTTPS manifest.json URL".to_string(),
                true,
            );
            return;
        }
        if self.plugin_install_in_flight {
            self.push_toast(
                "A plugin installation is already in progress".to_string(),
                true,
            );
            return;
        }
        self.plugin_install_in_flight = true;

        let plugins_dir = self.config.plugins_dir.clone();
        let existing_ids: HashSet<String> = self
            .installed_plugins
            .iter()
            .map(|p| p.id.clone())
            .collect();
        let input = trimmed.to_string();
        let network_enabled = self.network_enabled;
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);

        self.tokio_rt.spawn(async move {
            let result = match remote_manifest_url(&input) {
                Ok(Some(remote_url)) => {
                    if !network_enabled {
                        Err("Network access is disabled in this session.".to_string())
                    } else {
                        match build_plugin_http_client() {
                            Ok(client) => {
                                match read_remote_plugin_manifest(&client, &remote_url).await {
                                    Ok(checked) => match download_remote_plugin(&client, &checked)
                                        .await
                                    {
                                        Ok(download) => tokio::task::spawn_blocking(move || {
                                            install_remote_plugin_package(
                                                &plugins_dir,
                                                &download,
                                                &existing_ids,
                                            )
                                        })
                                        .await
                                        .map_err(|e| format!("install task failed: {e}"))
                                        .and_then(|r| r.map_err(|e| e.to_string()))
                                        .map(InstalledPluginRecord::from_scanned),
                                        Err(err) => Err(err.to_string()),
                                    },
                                    Err(err) => Err(err.to_string()),
                                }
                            }
                            Err(err) => Err(err.to_string()),
                        }
                    }
                }
                Ok(None) => tokio::task::spawn_blocking(move || {
                    install_local_plugin_package(&plugins_dir, &input, &existing_ids)
                })
                .await
                .map_err(|e| format!("install task failed: {e}"))
                .and_then(|r| r.map_err(|e| e.to_string()))
                .map(InstalledPluginRecord::from_scanned),
                Err(err) => Err(err.to_string()),
            };

            Self::emit_signal_from_task(
                &tx,
                &waker,
                RuntimeSignal::PluginInstallFinished { result },
            );
        });
    }

    async fn run_remote_plugin_update_check(
        plugins_dir: std::path::PathBuf,
        host: Arc<PluginHost>,
        plugin_id: String,
        current_version: String,
        source_url: String,
        enabled: bool,
    ) -> Result<Option<(InstalledPluginRecord, Option<PluginRegistration>)>, String> {
        let client = build_plugin_http_client().map_err(|e| e.to_string())?;
        let checked = read_remote_plugin_manifest(&client, &source_url)
            .await
            .map_err(|e| e.to_string())?;
        if checked.manifest.id != plugin_id {
            return Err("Remote manifest belongs to a different plugin.".to_string());
        }
        if compare_semver(&current_version, &checked.manifest.version) != std::cmp::Ordering::Less {
            return Ok(None);
        }
        let download = download_remote_plugin(&client, &checked)
            .await
            .map_err(|e| e.to_string())?;
        let plugins_dir_stage = plugins_dir.clone();
        let pid_stage = plugin_id.clone();
        let url_stage = source_url.clone();
        let dl_manifest = download.manifest.clone();
        let staged = tokio::task::spawn_blocking(move || {
            stage_remote_plugin_update(&plugins_dir_stage, &pid_stage, &url_stage, &download)
        })
        .await
        .map_err(|e| format!("update stage task failed: {e}"))?
        .map_err(|e| e.to_string())?;

        if enabled {
            let _ = host.stop_plugin(&plugin_id).await;
            let start_res = host
                .start_ts_plugin(
                    &plugins_dir,
                    &staged.scanned.package_dir,
                    dl_manifest,
                    crate::config::app_version(),
                )
                .await;
            match start_res {
                Ok(reg) => {
                    let committed = staged.commit().map_err(|e| e.to_string())?;
                    let mut rec = InstalledPluginRecord::from_scanned(committed);
                    rec.status = "running".to_string();
                    Ok(Some((rec, Some(reg))))
                }
                Err(err) => {
                    staged.discard();
                    // Best-effort restore of previous installed release.
                    let prev_list = scan_installed_plugins(&plugins_dir);
                    if let Some(prev) = prev_list.into_iter().find(|p| p.id == plugin_id)
                        && let Ok(prev_manifest) = PluginManifest::load_from_dir(&prev.package_dir)
                    {
                        let _ = host
                            .start_ts_plugin(
                                &plugins_dir,
                                &prev.package_dir,
                                prev_manifest,
                                crate::config::app_version(),
                            )
                            .await;
                    }
                    Err(err.to_string())
                }
            }
        } else {
            let committed = staged.commit().map_err(|e| e.to_string())?;
            Ok(Some((InstalledPluginRecord::from_scanned(committed), None)))
        }
    }

    pub fn check_plugin_update(&mut self, plugin_id: &str) {
        if !self.network_enabled {
            self.push_toast("Network access is disabled.".to_string(), true);
            return;
        }
        if self.plugin_updating_id.is_some() {
            return;
        }
        let Some(rec) = self.installed_plugins.iter().find(|p| p.id == plugin_id) else {
            return;
        };
        let Some(source_url) = rec.source_url.clone() else {
            return;
        };
        let Some(host) = self.plugin_host.clone() else {
            return;
        };
        let id = rec.id.clone();
        let version = rec.version.clone();
        let enabled = rec.enabled;
        self.plugin_updating_id = Some(id.clone());

        let plugins_dir = self.config.plugins_dir.clone();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let res = Self::run_remote_plugin_update_check(
                plugins_dir,
                host,
                id.clone(),
                version,
                source_url,
                enabled,
            )
            .await;
            Self::emit_signal_from_task(
                &tx,
                &waker,
                RuntimeSignal::PluginUpdateFinished {
                    id,
                    manual: true,
                    result: res,
                },
            );
        });
    }

    pub fn start_installed_plugin(&mut self, plugin_id: &str) {
        let Some(rec) = self
            .installed_plugins
            .iter_mut()
            .find(|p| p.id == plugin_id)
        else {
            return;
        };
        if rec.status == "incompatible" {
            return;
        }
        rec.enabled = true;
        rec.status = "starting".to_string();
        rec.error = None;
        let dir = std::path::PathBuf::from(&rec.source);
        let id = rec.id.clone();
        let plugins_dir = self.config.plugins_dir.clone();
        let _ = write_plugin_enabled_marker(&plugins_dir, &id, true);
        let _ = self
            .settings_store
            .save_json(KEY_INSTALLED_PLUGINS, &self.installed_plugins);

        let Some(host) = self.plugin_host.clone() else {
            return;
        };
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let res = match PluginManifest::load_from_dir(&dir) {
                Ok(manifest) => host
                    .start_ts_plugin(&plugins_dir, &dir, manifest, crate::config::app_version())
                    .await
                    .map_err(|e| e.to_string()),
                Err(err) => Err(err.to_string()),
            };
            Self::emit_signal_from_task(
                &tx,
                &waker,
                RuntimeSignal::PluginStarted { id, result: res },
            );
        });
    }

    pub fn toggle_plugin_enabled(&mut self, plugin_id: &str) {
        let currently_enabled = self
            .installed_plugins
            .iter()
            .find(|p| p.id == plugin_id)
            .is_some_and(|p| p.enabled);
        if currently_enabled {
            if let Some(rec) = self
                .installed_plugins
                .iter_mut()
                .find(|p| p.id == plugin_id)
            {
                rec.enabled = false;
                if rec.status != "incompatible" {
                    rec.status = "disabled".to_string();
                    rec.error = None;
                }
            }
            let _ = write_plugin_enabled_marker(&self.config.plugins_dir, plugin_id, false);
            let _ = self
                .settings_store
                .save_json(KEY_INSTALLED_PLUGINS, &self.installed_plugins);
            self.teardown_plugin_runtime_state(plugin_id);
            if let Some(host) = self.plugin_host.clone() {
                let id = plugin_id.to_string();
                self.tokio_rt.spawn(async move {
                    let _ = host.stop_plugin(&id).await;
                });
            }
        } else {
            self.start_installed_plugin(plugin_id);
        }
    }

    pub fn remove_plugin(&mut self, plugin_id: &str) {
        self.teardown_plugin_runtime_state(plugin_id);
        let plugins_dir = self.config.plugins_dir.clone();
        let id_owned = plugin_id.to_string();
        if let Some(host) = self.plugin_host.clone() {
            self.tokio_rt.spawn(async move {
                let _ = host.stop_plugin(&id_owned).await;
                let _ = tokio::task::spawn_blocking(move || {
                    remove_plugin_package(&plugins_dir, &id_owned)
                })
                .await;
            });
        } else {
            let _ = remove_plugin_package(&plugins_dir, plugin_id);
        }
        self.installed_plugins.retain(|p| p.id != plugin_id);
        let _ = self
            .settings_store
            .save_json(KEY_INSTALLED_PLUGINS, &self.installed_plugins);
        self.push_toast(format!("Removed plugin {plugin_id}"), false);
    }

    // ── System Fonts & Updates ──────────────────────────────────────────────

    pub fn refresh_system_fonts(&mut self) {
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let fonts = discover_system_fonts_blocking().await;
            Self::emit_signal_from_task(&tx, &waker, RuntimeSignal::SystemFontsLoaded(fonts));
        });
    }

    pub fn check_for_updates(&mut self) {
        if !self.network_enabled {
            self.push_toast(
                format!("TwirChat v{} is up to date", crate::config::app_version()),
                false,
            );
            return;
        }
        self.updater.check_now(true);
    }

    // ── OBS Remote Controller ───────────────────────────────────────────────

    fn obs_password_secret_name(profile_id: &str) -> String {
        format!("obs_profile_pw_{profile_id}")
    }

    pub fn save_obs_profiles(&mut self) {
        let _ = self
            .settings_store
            .save_json(KEY_OBS_PROFILES, &self.obs_profiles);
    }

    pub fn save_obs_profile_password(&self, profile_id: &str, password: &str) {
        let key = Self::obs_password_secret_name(profile_id);
        if password.is_empty() {
            let _ = self.db.delete_encrypted_secret(&key);
        } else {
            let _ = self.db.set_encrypted_secret(&key, password);
        }
    }

    pub fn load_obs_profile_password(&self, profile_id: &str) -> String {
        self.db
            .get_encrypted_secret(&Self::obs_password_secret_name(profile_id))
            .ok()
            .flatten()
            .unwrap_or_default()
    }

    pub fn delete_obs_profile(&mut self, profile_id: &str) {
        if self.obs_connected_profile_id.as_deref() == Some(profile_id) {
            self.disconnect_obs();
        }
        let _ = self
            .db
            .delete_encrypted_secret(&Self::obs_password_secret_name(profile_id));
        self.obs_profiles.retain(|p| p.id != profile_id);
        self.save_obs_profiles();
    }

    pub fn connect_obs_profile(&mut self, profile_id: String, url: String, password: String) {
        self.disconnect_obs();
        self.obs_connecting = true;
        self.obs_error = None;
        let include_volume_meters = self.obs_metering_active;
        let obs_metering_atomic = Arc::clone(&self.obs_metering_atomic);
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
            let tx_ev = tx.clone();
            let waker_ev = Arc::clone(&waker);
            tokio::spawn(async move {
                while let Some(ev) = ev_rx.recv().await {
                    if matches!(ev, ObsRemoteEvent::VolumeMeters(_))
                        && !obs_metering_atomic.load(Ordering::Relaxed)
                    {
                        continue;
                    }
                    Self::emit_signal_from_task(&tx_ev, &waker_ev, RuntimeSignal::ObsEvent(ev));
                }
            });
            match ObsRemoteClient::connect(&url, &password, include_volume_meters, ev_tx).await {
                Ok(client) => {
                    let client = Arc::new(client);
                    match client.refresh_snapshot().await {
                        Ok(snap) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::ObsConnected {
                                profile_id,
                                client,
                                snapshot: Box::new(snap),
                            },
                        ),
                        Err(err) => Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::ObsConnectFailed {
                                profile_id,
                                error: err.to_string(),
                            },
                        ),
                    }
                }
                Err(err) => Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::ObsConnectFailed {
                        profile_id,
                        error: err.to_string(),
                    },
                ),
            }
        });
    }

    pub fn disconnect_obs(&mut self) {
        self.obs_client = None;
        self.obs_snapshot = None;
        self.obs_connected_profile_id = None;
        self.obs_connecting = false;
        self.obs_meters.clear();
        self.obs_program_frame = None;
        self.obs_preview_frame = None;
        self.obs_scene_thumbs.clear();
        self.obs_last_screenshot_poll = None;
    }

    pub fn spawn_obs_task<F>(&self, label: &'static str, op: F)
    where
        F: FnOnce(
                Arc<ObsRemoteClient>,
            ) -> std::pin::Pin<
                Box<
                    dyn std::future::Future<Output = Result<(), crate::integrations::ObsError>>
                        + Send,
                >,
            > + Send
            + 'static,
    {
        let Some(client) = self.obs_client.clone() else {
            return;
        };
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            match op(Arc::clone(&client)).await {
                Ok(()) => {
                    let _ = client.refresh_snapshot().await;
                }
                Err(err) => Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::Notice {
                        text: format!("OBS {label} failed: {err}"),
                        is_error: true,
                    },
                ),
            }
        });
    }

    pub fn poll_obs_live_data(&mut self, fetch_thumbs_for: Vec<String>) {
        let Some(client) = self.obs_client.clone() else {
            return;
        };
        let Some(snap) = self.obs_snapshot.as_ref() else {
            return;
        };
        if !snap.connected {
            return;
        }
        let now = Instant::now();
        if self
            .obs_last_screenshot_poll
            .is_some_and(|last| now.saturating_duration_since(last) < Duration::from_secs(1))
        {
            return;
        }
        self.obs_last_screenshot_poll = Some(now);

        let program_scene = snap.program_scene.clone();
        let preview_scene = if snap.studio_mode {
            Some(snap.preview_scene.clone())
        } else {
            None
        };
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let _ = client.refresh_snapshot().await;
            if !program_scene.is_empty()
                && let Ok(bmp) = client
                    .get_source_screenshot(&program_scene, "jpeg", 640)
                    .await
            {
                Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::ObsScreenshotReady {
                        kind: ObsScreenshotKind::Program,
                        scene: program_scene,
                        bitmap: bmp,
                    },
                );
            }
            if let Some(prev) = preview_scene
                && !prev.is_empty()
                && let Ok(bmp) = client.get_source_screenshot(&prev, "jpeg", 640).await
            {
                Self::emit_signal_from_task(
                    &tx,
                    &waker,
                    RuntimeSignal::ObsScreenshotReady {
                        kind: ObsScreenshotKind::Preview,
                        scene: prev,
                        bitmap: bmp,
                    },
                );
            }
            for thumb_scene in fetch_thumbs_for.into_iter().take(6) {
                if let Ok(bmp) = client
                    .get_source_screenshot(&thumb_scene, "jpeg", 192)
                    .await
                {
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::ObsScreenshotReady {
                            kind: ObsScreenshotKind::Thumbnail,
                            scene: thumb_scene,
                            bitmap: bmp,
                        },
                    );
                }
            }
        });
    }

    pub fn shutdown(&mut self) {
        self.flush_persistence();
        self.disconnect_obs();
        for (_, handle) in self.donation_handles.drain() {
            handle.stop();
        }
        if let Some(stv) = self.seventv_events.take() {
            stv.shutdown();
        }
        if let Some(auth) = self.auth_server.take() {
            auth.shutdown();
        }
        if let Some(overlay) = self.overlay_server.take() {
            overlay.stop();
        }
        if let Some(banner_tx) = self.banner_shutdown_tx.take() {
            let _ = banner_tx.send(true);
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_banner_poller_loop(
    gql_client: Option<crate::platforms::twitch::TwitchGqlClient>,
    helix: crate::platforms::twitch::TwitchHelixClient,
    accounts: AccountStore,
    twitch_client_id: Arc<StdRwLock<Option<String>>>,
    avatar_resolver: AvatarResolver,
    coordinator: Arc<PlatformCoordinator>,
    bot_client: BotIntegrationsClient,
    mut targets_rx: tokio::sync::watch::Receiver<BannerPollTargets>,
    mut shutdown_rx: tokio::sync::watch::Receiver<bool>,
    tx: mpsc::UnboundedSender<RuntimeSignal>,
    waker: Arc<CoalescedWaker>,
) {
    let mut twitch_ids: HashMap<String, String> = HashMap::new();
    let mut kick_ids: HashMap<String, String> = HashMap::new();
    let mut last_pinned: HashMap<String, Option<PinnedChatMessage>> = HashMap::new();
    let mut last_now_playing: HashMap<String, Option<TwirNowPlayingTrack>> = HashMap::new();

    let mut pinned_ticker = tokio::time::interval(PINNED_POLL_INTERVAL);
    pinned_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    pinned_ticker.tick().await;

    let mut np_ticker = tokio::time::interval(NOW_PLAYING_POLL_INTERVAL);
    np_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    np_ticker.tick().await;

    // Initial immediate poll for whatever is visible at bootstrap.
    let initial = targets_rx.borrow_and_update().clone();
    let mut last_force_seq = initial.force_refresh_seq;
    poll_pinned_targets(
        &initial.pinned_twitch,
        gql_client.as_ref(),
        &helix,
        &accounts,
        &twitch_client_id,
        &avatar_resolver,
        &mut twitch_ids,
        &mut last_pinned,
        &tx,
        &waker,
    )
    .await;
    poll_now_playing_targets(
        &initial.now_playing,
        &accounts,
        &twitch_client_id,
        &avatar_resolver,
        &coordinator,
        &bot_client,
        &mut twitch_ids,
        &mut kick_ids,
        &mut last_now_playing,
        &tx,
        &waker,
    )
    .await;

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            changed = targets_rx.changed() => {
                if changed.is_err() {
                    break;
                }
                let next = targets_rx.borrow_and_update().clone();
                let force_pinned = next.force_refresh_seq != last_force_seq;
                last_force_seq = next.force_refresh_seq;

                let pinned_to_poll: Vec<PinnedPollTarget> = if force_pinned {
                    next.pinned_twitch.clone()
                } else {
                    next.pinned_twitch
                        .iter()
                        .filter(|t| !last_pinned.contains_key(&t.channel_key))
                        .cloned()
                        .collect()
                };
                if !pinned_to_poll.is_empty() {
                    poll_pinned_targets(
                        &pinned_to_poll,
                        gql_client.as_ref(),
                        &helix,
                        &accounts,
                        &twitch_client_id,
                        &avatar_resolver,
                        &mut twitch_ids,
                        &mut last_pinned,
                        &tx,
                        &waker,
                    )
                    .await;
                }

                if next.now_playing.is_empty() {
                    last_now_playing.clear();
                } else {
                    let np_to_poll: Vec<NowPlayingPollTarget> = next
                        .now_playing
                        .iter()
                        .filter(|t| !last_now_playing.contains_key(&t.target_key))
                        .cloned()
                        .collect();
                    if !np_to_poll.is_empty() {
                        poll_now_playing_targets(
                            &np_to_poll,
                            &accounts,
                            &twitch_client_id,
                            &avatar_resolver,
                            &coordinator,
                            &bot_client,
                            &mut twitch_ids,
                            &mut kick_ids,
                            &mut last_now_playing,
                            &tx,
                            &waker,
                        )
                        .await;
                    }
                }
            }
            _ = pinned_ticker.tick() => {
                let current = targets_rx.borrow().pinned_twitch.clone();
                if !current.is_empty() {
                    poll_pinned_targets(
                        &current,
                        gql_client.as_ref(),
                        &helix,
                        &accounts,
                        &twitch_client_id,
                        &avatar_resolver,
                        &mut twitch_ids,
                        &mut last_pinned,
                        &tx,
                        &waker,
                    )
                    .await;
                }
            }
            _ = np_ticker.tick() => {
                let current = targets_rx.borrow().now_playing.clone();
                if !current.is_empty() {
                    poll_now_playing_targets(
                        &current,
                        &accounts,
                        &twitch_client_id,
                        &avatar_resolver,
                        &coordinator,
                        &bot_client,
                        &mut twitch_ids,
                        &mut kick_ids,
                        &mut last_now_playing,
                        &tx,
                        &waker,
                    )
                    .await;
                }
            }
        }
    }
}

fn load_twitch_creds_for_poller(
    accounts: &AccountStore,
    twitch_client_id: &StdRwLock<Option<String>>,
) -> Option<TwitchHelixCredentials> {
    let client_id = twitch_client_id.read().ok().and_then(|g| g.clone())?;
    let acc = accounts.find_by_platform(Platform::Twitch).ok().flatten()?;
    let tok = accounts.get_tokens(&acc.id).ok().flatten()?;
    Some(TwitchHelixCredentials {
        access_token: tok.access_token,
        client_id,
        user_id: acc.platform_user_id,
    })
}

fn insert_bounded_id(cache: &mut HashMap<String, String>, key: String, val: String) {
    if cache.len() >= MAX_BANNER_ID_CACHE
        && let Some(first) = cache.keys().next().cloned()
    {
        cache.remove(&first);
    }
    cache.insert(key, val);
}

#[allow(clippy::too_many_arguments)]
async fn resolve_twitch_broadcaster_id_cached(
    slug: &str,
    known_id: Option<&str>,
    accounts: &AccountStore,
    twitch_client_id: &StdRwLock<Option<String>>,
    avatar_resolver: &AvatarResolver,
    twitch_ids: &mut HashMap<String, String>,
) -> Option<String> {
    if let Some(id) = known_id.filter(|s| !s.trim().is_empty()) {
        return Some(id.trim().to_string());
    }
    if let Some(cached) = twitch_ids.get(slug) {
        return Some(cached.clone());
    }
    let auth_pair = load_twitch_creds_for_poller(accounts, twitch_client_id)
        .map(|c| (c.access_token, c.client_id));
    let profile = avatar_resolver
        .resolve_twitch_user_profile(slug, false, auth_pair.as_ref())
        .await?;
    if profile.id.trim().is_empty() {
        return None;
    }
    insert_bounded_id(twitch_ids, slug.to_string(), profile.id.clone());
    Some(profile.id)
}

#[allow(clippy::too_many_arguments)]
async fn poll_pinned_targets(
    targets: &[PinnedPollTarget],
    gql_client: Option<&crate::platforms::twitch::TwitchGqlClient>,
    helix: &crate::platforms::twitch::TwitchHelixClient,
    accounts: &AccountStore,
    twitch_client_id: &StdRwLock<Option<String>>,
    avatar_resolver: &AvatarResolver,
    twitch_ids: &mut HashMap<String, String>,
    last_pinned: &mut HashMap<String, Option<PinnedChatMessage>>,
    tx: &mpsc::UnboundedSender<RuntimeSignal>,
    waker: &Arc<CoalescedWaker>,
) {
    for target in targets {
        let Some(bid) = resolve_twitch_broadcaster_id_cached(
            &target.channel_slug,
            target.broadcaster_id.as_deref(),
            accounts,
            twitch_client_id,
            avatar_resolver,
            twitch_ids,
        )
        .await
        else {
            continue;
        };

        let fetched: Option<Option<PinnedChatMessage>> = if let Some(gql) = gql_client {
            match gql.fetch_pinned_chat_message(&bid).await {
                Ok(pin) => Some(pin),
                Err(_) => {
                    // Fallback to Helix `GET /chat/pins` when authenticated as broadcaster.
                    if let Some(creds) = load_twitch_creds_for_poller(accounts, twitch_client_id)
                        && creds.user_id == bid
                    {
                        helix.get_pinned_chat_message(&creds, &bid).await.ok()
                    } else {
                        None
                    }
                }
            }
        } else if let Some(creds) = load_twitch_creds_for_poller(accounts, twitch_client_id)
            && creds.user_id == bid
        {
            helix.get_pinned_chat_message(&creds, &bid).await.ok()
        } else {
            None
        };

        let Some(pin) = fetched else {
            // Preserve last known state on transient network errors.
            continue;
        };

        let changed = last_pinned.get(&target.channel_key) != Some(&pin);
        if changed {
            last_pinned.insert(target.channel_key.clone(), pin.clone());
            AppRuntime::emit_signal_from_task(
                tx,
                waker,
                RuntimeSignal::PinnedMessageLoaded {
                    channel_key: target.channel_key.clone(),
                    pinned: pin,
                },
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn poll_now_playing_targets(
    targets: &[NowPlayingPollTarget],
    accounts: &AccountStore,
    twitch_client_id: &StdRwLock<Option<String>>,
    avatar_resolver: &AvatarResolver,
    coordinator: &PlatformCoordinator,
    bot_client: &BotIntegrationsClient,
    twitch_ids: &mut HashMap<String, String>,
    kick_ids: &mut HashMap<String, String>,
    last_now_playing: &mut HashMap<String, Option<TwirNowPlayingTrack>>,
    tx: &mpsc::UnboundedSender<RuntimeSignal>,
    waker: &Arc<CoalescedWaker>,
) {
    for target in targets {
        let mut resolved_pairs: Vec<(Platform, String)> = Vec::new();
        for cand in &target.candidates {
            let pid = match cand.platform {
                Platform::Twitch => {
                    resolve_twitch_broadcaster_id_cached(
                        &cand.channel_slug,
                        cand.platform_channel_id.as_deref(),
                        accounts,
                        twitch_client_id,
                        avatar_resolver,
                        twitch_ids,
                    )
                    .await
                }
                Platform::Kick => {
                    if let Some(id) = cand
                        .platform_channel_id
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                    {
                        Some(id.trim().to_string())
                    } else if let Some(cached) = kick_ids.get(&cand.channel_slug) {
                        Some(cached.clone())
                    } else if let Ok(bid) = coordinator
                        .resolve_kick_broadcaster_id(&cand.channel_slug, None)
                        .await
                    {
                        let s = bid.to_string();
                        insert_bounded_id(kick_ids, cand.channel_slug.clone(), s.clone());
                        Some(s)
                    } else {
                        None
                    }
                }
                Platform::YouTube => {
                    if let Some(id) = cand
                        .platform_channel_id
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                    {
                        Some(id.trim().to_string())
                    } else if cand.channel_slug.starts_with("UC") && cand.channel_slug.len() == 24 {
                        Some(cand.channel_slug.clone())
                    } else {
                        None
                    }
                }
                Platform::VkPlay | Platform::Plugin => None,
            };
            if let Some(id) = pid {
                resolved_pairs.push((cand.platform, id));
            }
        }

        let track = bot_client
            .fetch_twir_now_playing_targets(&resolved_pairs)
            .await;
        let changed = last_now_playing.get(&target.target_key) != Some(&track);
        if changed {
            last_now_playing.insert(target.target_key.clone(), track.clone());
            AppRuntime::emit_signal_from_task(
                tx,
                waker,
                RuntimeSignal::NowPlayingLoaded {
                    channel_key: target.target_key.clone(),
                    track,
                },
            );
        }
    }
}

/// Discovers installed OS font families using `fc-list : family` on Linux.
#[cfg(target_os = "linux")]
pub async fn discover_system_fonts_blocking() -> Vec<String> {
    let output = tokio::process::Command::new("fc-list")
        .args([":", "family"])
        .output()
        .await;
    match output {
        Ok(out) if out.status.success() => {
            parse_fc_list_families(&String::from_utf8_lossy(&out.stdout))
        }
        _ => Vec::new(),
    }
}

/// Discovers installed OS font families on non-Linux targets (returns empty list when `fc-list`
/// is not available; bundled Inter/Manrope and System UI fonts remain available).
#[cfg(not(target_os = "linux"))]
pub async fn discover_system_fonts_blocking() -> Vec<String> {
    Vec::new()
}

/// Parses and deduplicates sorted font family names from `fc-list : family` output.
pub fn parse_fc_list_families(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut list = Vec::new();
    for line in raw.lines() {
        for part in line.split(',') {
            let trimmed = part.trim();
            if trimmed.is_empty()
                || trimmed.eq_ignore_ascii_case("inter")
                || trimmed.eq_ignore_ascii_case("manrope")
            {
                continue;
            }
            let key = trimmed.to_ascii_lowercase();
            if seen.insert(key) {
                list.push(trimmed.to_string());
            }
        }
    }
    list.sort_by_key(|a| a.to_ascii_lowercase());
    list
}

impl Drop for AppRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredTwirUploadTokens {
    access_token: String,
    refresh_token: String,
    #[serde(alias = "expiresAt")]
    expires_at_ms: i64,
}

fn load_twir_upload_tokens(db: &Database) -> Option<StoredTwirUploadTokens> {
    let raw = db
        .get_encrypted_secret(SECRET_TWIR_UPLOAD_TOKENS)
        .ok()
        .flatten()
        .or_else(|| {
            db.get_encrypted_secret(LEGACY_SECRET_TWIR_UPLOAD_TOKENS)
                .ok()
                .flatten()
        })?;
    serde_json::from_str::<StoredTwirUploadTokens>(&raw).ok()
}

fn persist_twir_upload_tokens(db: &Database, tokens: &TwirUploadTokens) {
    if let Ok(raw) = serde_json::to_string(tokens) {
        let _ = db.set_encrypted_secret(SECRET_TWIR_UPLOAD_TOKENS, &raw);
    }
}

async fn upload_clipboard_via_twir(
    uploader: &ImageUploaderClient,
    db: &Database,
    image: &crate::integrations::ClipboardUploadImage,
    lang: Language,
) -> Result<ImageUploadResult, (String, bool)> {
    let stored = load_twir_upload_tokens(db).ok_or_else(|| {
        (
            tr(
                lang,
                "Twir image uploader is not connected (connect in Settings -> Image Uploader)",
                "Загрузчик изображений Twir не подключён (подключите в Настройках -> Загрузчик изображений)",
            )
            .to_string(),
            false,
        )
    })?;

    let mut access_token = stored.access_token;
    let mut refresh_token = stored.refresh_token;
    if stored.expires_at_ms <= now_unix_ms() + 60_000 {
        let refreshed = uploader
            .refresh_twir_tokens(&refresh_token)
            .await
            .map_err(|e| {
                let expired = matches!(e, ImageUploaderError::TwirReconnectRequired);
                (e.to_string(), expired)
            })?;
        persist_twir_upload_tokens(db, &refreshed);
        access_token = refreshed.access_token;
        refresh_token = refreshed.refresh_token;
    }

    match uploader.upload_twir(image, &access_token).await {
        Ok(res) => Ok(res),
        Err(ImageUploaderError::HttpStatus(401)) => {
            let refreshed = uploader
                .refresh_twir_tokens(&refresh_token)
                .await
                .map_err(|e| {
                    let expired = matches!(e, ImageUploaderError::TwirReconnectRequired);
                    (e.to_string(), expired)
                })?;
            persist_twir_upload_tokens(db, &refreshed);
            uploader
                .upload_twir(image, &refreshed.access_token)
                .await
                .map_err(|e| (e.to_string(), false))
        }
        Err(err) => Err((err.to_string(), false)),
    }
}

fn stream_editor_info_from_status(channel_id: String, status: StreamStatus) -> StreamEditorInfo {
    StreamEditorInfo {
        channel_id,
        is_live: status.is_live,
        viewers: status.viewer_count.unwrap_or(0),
        title: status.title,
        category_id: status.category_id.unwrap_or_default(),
        category_name: status.category_name.unwrap_or_default(),
        loading: false,
        saving: false,
        last_saved_at: None,
        error: None,
    }
}

async fn resolve_kick_access_token(
    accounts: &AccountStore,
    kick_auth: Option<&KickAuth>,
    account_id: &str,
    force_refresh: bool,
) -> Result<String, crate::net::error::NetError> {
    let tokens = accounts.get_tokens(account_id)?.ok_or_else(|| {
        crate::net::error::NetError::AuthRequired(format!("missing Kick tokens for {account_id}"))
    })?;
    let expiring_soon = tokens
        .expires_at
        .is_some_and(|exp| exp <= now_unix_secs() + 300);
    if (force_refresh || expiring_soon)
        && let Some(auth) = kick_auth
    {
        match auth.refresh_token(account_id).await {
            Ok(fresh) => return Ok(fresh),
            Err(err) if force_refresh => return Err(err),
            Err(_) => {}
        }
    }
    Ok(tokens.access_token)
}

fn is_kick_auth_retryable(err: &crate::net::error::NetError) -> bool {
    match err {
        crate::net::error::NetError::AuthRequired(_) => true,
        crate::net::error::NetError::HttpStatus { status, body } => {
            *status == 401
                || (*status == 500
                    && (body.contains("401") || body.to_ascii_lowercase().contains("unauthorized")))
        }
        _ => false,
    }
}

fn matches_twitch_local_echo(a: &NormalizedChatMessage, b: &NormalizedChatMessage) -> bool {
    a.channel_id == b.channel_id
        && a.kind == b.kind
        && a.text == b.text
        && (a.timestamp_ms - b.timestamp_ms).abs() <= 5_000
        && ((!a.author.id.is_empty() && a.author.id == b.author.id)
            || a.author
                .username
                .as_deref()
                .zip(b.author.username.as_deref())
                .is_some_and(|(lhs, rhs)| lhs.eq_ignore_ascii_case(rhs)))
}

fn replace_row_chronologically(
    deque: &mut VecDeque<Arc<EnrichedChatRow>>,
    pos: usize,
    row: Arc<EnrichedChatRow>,
) {
    let ts = row.message.timestamp_ms;
    let out_of_order_left = pos
        .checked_sub(1)
        .and_then(|prev| deque.get(prev))
        .is_some_and(|prev| prev.message.timestamp_ms > ts);
    let out_of_order_right = deque
        .get(pos + 1)
        .is_some_and(|next| next.message.timestamp_ms < ts);
    if out_of_order_left || out_of_order_right {
        deque.remove(pos);
        let target = deque.partition_point(|r| r.message.timestamp_ms <= ts);
        deque.insert(target, row);
    } else {
        deque[pos] = row;
    }
}
