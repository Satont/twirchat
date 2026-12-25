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
use crate::i18n::tr;
use crate::integrations::{
    BotIntegrationsClient, BotProvider, DonationChatEntry, DonationConnectorHandle,
    DonationCredential, DonationEndpoints, DonationProvider, DonationStatus,
    DonationSupervisorConfig, ImageUploadResult, ImageUploaderClient, ImageUploaderError,
    NotificationContext, NotificationDispatcher, ObsRemoteClient, ObsRemoteEvent,
    ObsRemoteSnapshot, OverlayServerHandle, PluginHost, PluginHostEvent, PluginManifest,
    TranslationClient, TranslationRequest, TranslationResult, TwirNowPlayingTrack,
    TwirUploadTokens, delete_donation_credential, detect_raster_image, load_donation_sharing,
    load_saved_donation_credential, open_external_url, play_notification_sound,
    revoke_donatex_token, save_donation_credential, save_donation_sharing,
    spawn_oauth_donation_connector, spawn_supervised_donation_connector, start_overlay_server,
};
use crate::model::{
    Account, AppSettings, ChatAuthor, ChatBadge, ClosedTabEntry, EmoteCatalogEntry, EmoteProvider,
    EmoteSource, HighlightTarget, IgnoreAction, IgnoreRule, IgnoreTarget, ImageUploaderProvider,
    Language, LayoutNode, MessageKind, ModerationAction, ModerationOutcome, NormalizedChatMessage,
    NoticeKind, PanelContent, Platform, PlatformConnectionState, RoomState, SplitDirection,
    StreamStatus, TimestampFormat, TranslationProvider, UsernameDisplayMode, WatchedChannel,
    WatchedChannelsLayout, chat_message_identity,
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
use crate::platforms::twitch::{TwitchHelixCredentials, TwitchSendOutcome};
use crate::store::{
    AccountStore, AllPreferences, ChannelStore, ChatFileLogger, ChatHistoryQuery, Database,
    GLOBAL_TWITCH_BADGE_SCOPE, HistoryRetention, MessageBatchWriter, MessageStore, SettingsStore,
    TwitchBadgeCatalogStore, UserAliasStore, UserNotesStore, WatchedChannelStore,
};
use crate::theme::color::{color_to_rgba_u32, readable_color_on};
use crate::theme::{ResolvedTheme, clamp_app_font_size, resolve_theme_from_settings};
use crate::ui::drawers_modals::extract_image_preview_urls;
use crate::ui::state::ActiveMainView;
use crate::ui::widgets::{format_author_name, format_timestamp};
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
    PluginStarted {
        id: String,
        result: Result<(), String>,
    },
    PluginEvent(PluginHostEvent),
    SystemFontsLoaded(Vec<String>),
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
    pub system_fonts: Vec<String>,
    pub system_fonts_loaded: bool,
    pub pending_copy_text: Option<String>,
    twitch_auth_cancel_tx: Option<tokio::sync::watch::Sender<bool>>,
    banner_targets_tx: tokio::sync::watch::Sender<BannerPollTargets>,
    banner_shutdown_tx: Option<tokio::sync::watch::Sender<bool>>,
    banner_force_refresh_seq: Cell<u64>,
    pub image_uploader: ImageUploaderClient,
    pub translation_client: TranslationClient,
    pub bot_client: BotIntegrationsClient,
    pub notifications: Arc<NotificationDispatcher>,
    pub plugin_host: Option<Arc<PluginHost>>,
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
        let watched_channels = watched_store.find_all().unwrap_or_default();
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

        let obs_profiles: Vec<ObsConnectionProfile> = settings_store
            .load_json_or_default(KEY_OBS_PROFILES)
            .unwrap_or_default();
        let installed_plugins: Vec<InstalledPluginRecord> = settings_store
            .load_json_or_default(KEY_INSTALLED_PLUGINS)
            .unwrap_or_default();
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

        let (plugin_ev_tx, mut plugin_ev_rx) = mpsc::unbounded_channel();
        let plugin_host = Arc::new(PluginHost::new(
            plugin_ev_tx,
            Arc::new(|_plugin_id, _action| Ok(None)),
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
            system_fonts: Vec::new(),
            system_fonts_loaded: false,
            pending_copy_text: None,
            twitch_auth_cancel_tx: None,
            banner_targets_tx,
            banner_shutdown_tx: None,
            banner_force_refresh_seq: Cell::new(0),
            image_uploader,
            translation_client,
            bot_client,
            notifications,
            plugin_host: Some(plugin_host),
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
                            let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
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
                    let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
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
                                let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
                                visible_channels.insert((wc.platform, norm));
                            }
                        }
                        PanelContent::Feed { sources } => {
                            for src in sources {
                                if let Some(wc) = self.watched_channel_by_id(&src.channel_id) {
                                    let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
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
                let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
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
            let buf_key = channel_buffer_key(wc.platform, &wc.channel_slug);
            if !self.channel_messages.contains_key(&buf_key) {
                let query = ChatHistoryQuery {
                    platform: Some(wc.platform),
                    channel_id: Some(wc.channel_slug.clone()),
                    limit: Some(WATCHED_BUFFER_CAPACITY),
                    ..ChatHistoryQuery::default()
                };
                if let Ok(page) = self.message_store.search(&query, false) {
                    for msg in page.messages {
                        self.ingest_message(msg, false);
                    }
                }
            }
            if self.network_enabled {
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
                channel_id: Some(wc.channel_slug.clone()),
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
        let overlay_port = self.prefs.app_settings.overlay.port;
        match self.tokio_rt.block_on(start_overlay_server(overlay_port)) {
            Ok(overlay_handle) => {
                info!(port = overlay_handle.port(), "OBS overlay server listening");
                self.overlay_server = Some(overlay_handle);
            }
            Err(err) => {
                warn!(port = overlay_port, error = %err, "OBS overlay server unavailable");
            }
        }

        // 5. Start status poller & feed targets.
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
            if let Some(auth) = twitch_auth_global.as_ref()
                && let Ok(global_twitch_emotes) = providers.fetch_twitch_global_emotes(auth).await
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
                        if let Some(auth) = twitch_auth.as_ref()
                            && let Ok(global_twitch_emotes) =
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
            RuntimeSignal::PluginStarted { id, result } => {
                if let Some(rec) = self.installed_plugins.iter_mut().find(|p| p.id == id) {
                    match result {
                        Ok(()) => {
                            rec.status = "running".to_string();
                            rec.error = None;
                        }
                        Err(err) => {
                            rec.status = "error".to_string();
                            rec.error = Some(err);
                        }
                    }
                }
                let _ = self
                    .settings_store
                    .save_json(KEY_INSTALLED_PLUGINS, &self.installed_plugins);
                self.active_main_view == ActiveMainView::Settings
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
                    self.active_main_view == ActiveMainView::Settings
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
                    self.active_main_view == ActiveMainView::Settings
                }
                _ => false,
            },
            RuntimeSignal::SystemFontsLoaded(fonts) => {
                self.system_fonts = fonts;
                self.system_fonts_loaded = true;
                true
            }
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
            extract_image_preview_urls(&classified_msg.text).into()
        } else {
            Arc::from([])
        };
        let ts_fmt = self.effective_app_settings().timestamp_format;
        let display_cache = RowDisplayCache::with_timestamp(classified_msg.timestamp_ms, ts_fmt);

        let mention_flag = row_classification.mention;
        let sound_flag = row_classification.sound;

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
            self.file_logger
                .enqueue(&row.message, &self.prefs.chat_logging);

            // Broadcast to OBS browser overlay.
            if let Some(overlay) = &self.overlay_server {
                overlay.push_message(row.message.clone());
            }

            // Dispatch desktop/sound notification if highlight/mention triggered.
            if (mention_flag || sound_flag) && similarity.trigger_highlights && self.network_enabled
            {
                let dispatcher = Arc::clone(&self.notifications);
                let prefs = self.prefs.notifications.clone();
                let streamer = self.prefs.streamer_mode.clone();
                let window_focused = self.window_focused;
                let msg = row.message.clone();
                let title = format!("{} in #{}", msg.author.display_name, msg.channel_id);
                let body = msg.text.clone();
                self.tokio_rt.spawn(async move {
                    let ctx = NotificationContext {
                        platform: msg.platform,
                        channel_id: &msg.channel_id,
                        author_name: msg
                            .author
                            .username
                            .as_deref()
                            .unwrap_or(&msg.author.display_name),
                        author_badges: &msg.author.badges,
                        title: &title,
                        body: &body,
                        icon_path: None,
                        window_focused,
                        streamer_mode_active: streamer.mode == crate::model::StreamerMode::On,
                        is_mention: true,
                        play_sound: prefs.sound_enabled,
                    };
                    let _ = dispatcher.dispatch(&ctx, &prefs, &streamer).await;
                });
            }
        }

        let channel_visible = (inserted_channel
            && self.is_channel_currently_visible(row.message.platform, &row.message.channel_id))
            || (inserted_home && self.is_buffer_key_visible(HOME_TAB_ID));
        channel_visible
            || (tab_bar_visually_changed && self.active_main_view == ActiveMainView::Chat)
    }

    fn ingest_automod_held(&mut self, held: AutoModHeldEvent) {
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

        if is_real_twitch_msg && let Some(deque) = self.channel_messages.get_mut(buffer_key) {
            if identities.contains(&identity) {
                if let Some(existing) = deque.iter_mut().rev().find(|r| {
                    r.message.platform == Platform::Twitch
                        && r.message.channel_id == row.message.channel_id
                        && r.message.id == row.message.id
                        && r.message.local_twitch_echo_id.is_some()
                }) {
                    let preserved_key = existing.row_key;
                    let mut upgraded = (*row).clone();
                    upgraded.row_key = preserved_key;
                    *existing = Arc::new(upgraded);
                    self.bump_buffer_revision(buffer_key);
                    return true;
                }
                return false;
            }

            if let Some(pos) = deque.iter().rposition(|r| {
                r.message.platform == Platform::Twitch
                    && r.message.id.starts_with("local-echo-")
                    && r.message.channel_id == row.message.channel_id
                    && r.message.kind == row.message.kind
                    && r.message.text == row.message.text
                    && (row.message.timestamp_ms - r.message.timestamp_ms).abs() <= 5_000
                    && ((!r.message.author.id.is_empty()
                        && r.message.author.id == row.message.author.id)
                        || r.message
                            .author
                            .username
                            .as_deref()
                            .zip(row.message.author.username.as_deref())
                            .is_some_and(|(a, b)| a.eq_ignore_ascii_case(b)))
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
                deque[pos] = Arc::new(upgraded);
                self.bump_buffer_revision(buffer_key);
                return true;
            }
        }

        if !identities.insert(identity) {
            return false;
        }
        let deque = self
            .channel_messages
            .entry(buffer_key.to_string())
            .or_insert_with(|| VecDeque::with_capacity(capacity));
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
        deque.push_back(row);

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
        let client_id = self.current_twitch_client_id()?;
        let acc = self.active_accounts.get(&Platform::Twitch)?;
        let tok = self.account_store.get_tokens(&acc.id).ok().flatten()?;
        Some(TwitchHelixCredentials {
            access_token: tok.access_token,
            client_id,
            user_id: acc.platform_user_id.clone(),
        })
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
        self.rebuild_tab_channel_index();

        // Load persisted history from SQLite for this channel if buffer is empty.
        let buf_key = channel_buffer_key(wc.platform, &wc.channel_slug);
        if !self.channel_messages.contains_key(&buf_key) {
            let query = ChatHistoryQuery {
                platform: Some(wc.platform),
                channel_id: Some(wc.channel_slug.clone()),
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
            self.active_layout_mut()
                .root
                .replace_panel(panel_id, content);
            self.persist_active_layout();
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
            if self.is_home_channel(wc.platform, &wc.channel_slug) {
                continue;
            }
            let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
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

    pub fn close_pane(&mut self, panel_id: &str) -> Result<(), String> {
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

    pub fn sync_active_watched_connections(&self) {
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
        let mut seen_watches = HashSet::new();
        let mut donation_watches = Vec::new();
        for wid in &ids {
            if let Some(wc) = self.watched_channel_by_id(wid)
                && matches!(wc.platform, Platform::Twitch | Platform::Kick)
            {
                let channel = wc.platform.normalize_channel_id(&wc.channel_slug);
                if !channel.is_empty() && seen_watches.insert((wc.platform, channel.clone())) {
                    donation_watches.push(DonationShareChannel {
                        platform: wc.platform,
                        channel,
                    });
                }
            }
        }
        let coord = Arc::clone(&self.coordinator);
        let backend = self.backend.clone();
        self.tokio_rt.spawn(async move {
            let _ = coord.set_active_watched_channels(&ids).await;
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
        let twir_enabled = self.prefs.app_settings.twir_integration_enabled;
        let jeetbot_enabled = self.prefs.app_settings.jeetbot_integration_enabled;

        let sem = Arc::clone(&self.channel_cosmetics_sem);

        self.tokio_rt.spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };

            // Resolve Twitch numeric broadcaster ID via Helix -> Backend -> unauthenticated IVR
            // so 7TV, BTTV, FFZ, and Twitch channel badges load even anonymously!
            let mut broadcaster_id: Option<String> = None;
            if platform == Platform::Twitch {
                let auth_pair = twitch_auth
                    .as_ref()
                    .map(|a| (a.access_token.clone(), a.client_id.clone()));
                if let Some(profile) = avatar_resolver
                    .resolve_twitch_user_profile(&norm, false, auth_pair.as_ref())
                    .await
                {
                    broadcaster_id = Some(profile.id.clone());
                    if let Some(url) = profile.avatar_url.filter(|s| !s.is_empty()) {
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
                        && let Ok((channel_sub_emotes, _user_emotes)) = providers
                            .fetch_twitch_channel_helix_emotes(auth, Some(bid), None)
                            .await
                    {
                        let ch_emotes: Vec<Arc<crate::model::EmoteCatalogEntry>> =
                            channel_sub_emotes
                                .into_iter()
                                .map(|entry| Arc::new(entry.entry))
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
                    }
                }

                // Bot commands & Now Playing
                let mut merged_cmds = Vec::new();
                if twir_enabled {
                    let entries = bot_client
                        .fetch_bot_commands(
                            BotProvider::Twir,
                            platform,
                            &norm,
                            broadcaster_id.as_deref(),
                            None,
                        )
                        .await;
                    for e in entries {
                        merged_cmds.push(PrefixedBotCommand {
                            prefix: e.prefix,
                            name: e.name,
                            description: e.description,
                            alias_for: None,
                        });
                    }
                }
                if jeetbot_enabled {
                    let entries = bot_client
                        .fetch_bot_commands(
                            BotProvider::Jeetbot,
                            platform,
                            &norm,
                            broadcaster_id.as_deref(),
                            None,
                        )
                        .await;
                    for e in entries {
                        merged_cmds.push(PrefixedBotCommand {
                            prefix: e.prefix,
                            name: e.name,
                            description: e.description,
                            alias_for: None,
                        });
                    }
                }
                if !merged_cmds.is_empty() {
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::BotCommandsLoaded {
                            channel_key: channel_buffer_key(platform, &norm),
                            commands: merged_cmds,
                        },
                    );
                }
            }
        });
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
        let coord = Arc::clone(&self.coordinator);
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        let submitted = text.clone();
        self.tokio_rt.spawn(async move {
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

    pub fn upload_clipboard_png(&mut self, pane_id: String, png_bytes: Vec<u8>) {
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
        let image = crate::integrations::ClipboardUploadImage {
            mime_type,
            extension,
            bytes: png_bytes,
        };
        let uploader = self.image_uploader.clone();
        let db = self.db.clone();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let result = if settings.provider == ImageUploaderProvider::Twir {
                upload_clipboard_via_twir(&uploader, &db, &image, lang).await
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

    pub fn translate_message(&mut self, message: &NormalizedChatMessage) {
        let client = self.translation_client.clone();
        let settings = self.prefs.translation.clone();
        let api_key = self
            .db
            .get_encrypted_secret(Self::translation_key_secret_name(settings.provider))
            .ok()
            .flatten()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let identity_key = message.identity_key();
        let req = TranslationRequest {
            text: message.text.clone(),
            source_language: Some(settings.source_language.clone()),
            target_language: Some(settings.target_language.clone()),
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
        if let Ok(watched) = self.watched_store.find_all() {
            self.watched_channels = watched;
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

    pub fn has_translation_api_key(&self, provider: TranslationProvider) -> bool {
        self.db
            .get_encrypted_secret(Self::translation_key_secret_name(provider))
            .ok()
            .flatten()
            .is_some_and(|s| !s.trim().is_empty())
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
            DonationProvider::DonatePay => false,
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

    pub fn install_plugin_from_source(&mut self, source_input: &str) {
        let trimmed = source_input.trim();
        if trimmed.is_empty() {
            self.push_toast(
                "Enter a local plugin directory or manifest.json path".to_string(),
                true,
            );
            return;
        }
        let raw_path = std::path::PathBuf::from(trimmed);
        let dir = if raw_path.is_file() {
            raw_path
                .parent()
                .map(std::path::Path::to_path_buf)
                .unwrap_or(raw_path)
        } else {
            raw_path
        };
        let manifest = match PluginManifest::load_from_dir(&dir) {
            Ok(m) => m,
            Err(err) => {
                self.push_toast(format!("Plugin install failed: {err}"), true);
                return;
            }
        };
        let record = InstalledPluginRecord {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            version: manifest.version.clone(),
            source: dir.to_string_lossy().into_owned(),
            enabled: true,
            status: "starting".to_string(),
            error: None,
        };
        if let Some(existing) = self
            .installed_plugins
            .iter_mut()
            .find(|p| p.id == record.id)
        {
            *existing = record.clone();
        } else {
            self.installed_plugins.push(record.clone());
        }
        let _ = self
            .settings_store
            .save_json(KEY_INSTALLED_PLUGINS, &self.installed_plugins);
        self.start_installed_plugin(&record.id);
    }

    pub fn start_installed_plugin(&mut self, plugin_id: &str) {
        let Some(rec) = self
            .installed_plugins
            .iter_mut()
            .find(|p| p.id == plugin_id)
        else {
            return;
        };
        rec.enabled = true;
        rec.status = "starting".to_string();
        rec.error = None;
        let dir = std::path::PathBuf::from(&rec.source);
        let id = rec.id.clone();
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
                Ok(manifest) => {
                    let entry = dir.join(&manifest.entry);
                    let args = vec!["run".to_string(), entry.to_string_lossy().into_owned()];
                    host.start_plugin(manifest, "bun", &args, Some(&dir))
                        .await
                        .map(|_| ())
                        .map_err(|e| e.to_string())
                }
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
                rec.status = "disabled".to_string();
                rec.error = None;
            }
            let _ = self
                .settings_store
                .save_json(KEY_INSTALLED_PLUGINS, &self.installed_plugins);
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
        if let Some(host) = self.plugin_host.clone() {
            let id = plugin_id.to_string();
            self.tokio_rt.spawn(async move {
                let _ = host.stop_plugin(&id).await;
            });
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
                Platform::VkPlay => None,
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
) -> Result<ImageUploadResult, String> {
    let stored = load_twir_upload_tokens(db).ok_or_else(|| {
        tr(
            lang,
            "Twir image uploader is not connected (connect in Settings -> Image Uploader)",
            "Загрузчик изображений Twir не подключён (подключите в Настройках -> Загрузчик изображений)",
        )
        .to_string()
    })?;

    let mut access_token = stored.access_token;
    let mut refresh_token = stored.refresh_token;
    if stored.expires_at_ms <= now_unix_ms() + 60_000 {
        let refreshed = uploader
            .refresh_twir_tokens(&refresh_token)
            .await
            .map_err(|e| e.to_string())?;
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
                .map_err(|e| e.to_string())?;
            persist_twir_upload_tokens(db, &refreshed);
            uploader
                .upload_twir(image, &refreshed.access_token)
                .await
                .map_err(|e| e.to_string())
        }
        Err(err) => Err(err.to_string()),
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
