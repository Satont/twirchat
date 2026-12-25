use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use cpui::Waker;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::assets::{IconCache, build_font_set};
use crate::config::AppConfig;
use crate::cosmetics::{
    AvatarResolver, CosmeticsRegistry, EmoteProvidersClient, ImageCache, PaintCache, SevenTvClient,
    SevenTvEventHandle, SevenTvEventOutput, SevenTvUserCosmetics, TwitchAuthContext,
    spawn_seventv_event_client,
};
use crate::domain::{
    CompiledRulesEngine, FilterContext, MessageClassification, MessageSimilarityClassifier,
    MessageSimilarityFlags, PrefixedBotCommand, RenderToken, TokenizeOptions, build_message_tokens,
};
use crate::integrations::{
    BotIntegrationsClient, BotProvider, ImageUploadResult, ImageUploaderClient,
    NotificationContext, NotificationDispatcher, ObsRemoteClient, ObsRemoteSnapshot,
    OverlayServerHandle, PluginHost, TranslationClient, TranslationRequest, TranslationResult,
    TwirNowPlayingTrack, detect_raster_image, open_external_url, start_overlay_server,
};
use crate::model::{
    Account, ChatBadge, ClosedTabEntry, EmoteCatalogEntry, EmoteProvider, IgnoreAction, IgnoreRule,
    IgnoreTarget, LayoutNode, MessageKind, ModerationAction, ModerationOutcome,
    NormalizedChatMessage, PanelContent, Platform, PlatformConnectionState, RoomState,
    SplitDirection, StreamStatus, WatchedChannel, WatchedChannelsLayout, chat_message_identity,
};
use crate::net::auth::{
    AuthSignInEvent, DeviceCodePrompt, KickAuth, TwitchAuth, VkPlayAuth, YouTubeAuth,
};
use crate::net::auth_server::{AuthServerHandle, start_auth_server};
use crate::net::backend_ws::{BackendClient, ChannelStatusQuery};
use crate::platforms::events::{AutoModHeldEvent, PlatformRuntimeEvent, TwitchWhisperEvent};
use crate::platforms::manager::{
    HOME_BUFFER_CAPACITY, PlatformCoordinator, SendChatOutcome, WATCHED_BUFFER_CAPACITY,
};
use crate::platforms::status_poller::DEFAULT_STATUS_POLL_INTERVAL;
use crate::platforms::twitch::TwitchHelixCredentials;
use crate::store::{
    AccountStore, AllPreferences, ChannelStore, ChatFileLogger, ChatHistoryQuery, Database,
    HistoryRetention, MessageBatchWriter, MessageStore, SettingsStore, TwitchBadgeCatalogStore,
    UserAliasStore, UserNotesStore, WatchedChannelStore,
};
use crate::theme::{ResolvedTheme, clamp_app_font_size, resolve_theme_from_settings};

pub const HOME_TAB_ID: &str = "home";
const FLUSH_INTERVAL: Duration = Duration::from_secs(2);
const MAX_SIGNALS_PER_TICK: usize = 512;

/// A single message row ready for O(1) virtualized rendering — pre-enriched and pre-tokenized
/// ONCE at ingestion time so `ui.list` never re-tokenizes per frame.
#[derive(Debug, Clone)]
pub struct EnrichedChatRow {
    pub row_key: u64,
    pub message: NormalizedChatMessage,
    pub tokens: Vec<RenderToken>,
    pub classification: MessageClassification,
    pub similarity: MessageSimilarityFlags,
    pub moderation: Option<ModerationOutcome>,
    pub translated_text: Option<String>,
    pub automod_held: Option<AutoModHeldEvent>,
}

#[derive(Debug, Clone)]
pub struct ToastNotice {
    pub text: String,
    pub is_error: bool,
    pub expires_at: Instant,
}

#[derive(Debug)]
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
    GlobalEmotesLoaded {
        provider: EmoteProvider,
        emotes: Vec<EmoteCatalogEntry>,
    },
    ChannelEmotesLoaded {
        platform: Platform,
        channel_id: String,
        provider: EmoteProvider,
        emotes: Vec<EmoteCatalogEntry>,
        seven_tv_user_id: Option<String>,
        emote_set_id: Option<String>,
        emote_set_name: Option<String>,
    },
    BotCommandsLoaded {
        channel_key: String,
        commands: Vec<PrefixedBotCommand>,
    },
    NowPlayingLoaded {
        channel_key: String,
        track: Option<TwirNowPlayingTrack>,
    },
    AuthSignedIn(AuthSignInEvent),
    DeviceCodePrompt(DeviceCodePrompt),
    DeviceCodeFinished(Result<AuthSignInEvent, String>),
    SendFinished {
        pane_id: String,
        submitted: String,
        keep_input: bool,
        result: Result<SendChatOutcome, String>,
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
    last_flush_at: Instant,

    // Live UI state & preferences
    pub prefs: AllPreferences,
    pub resolved_theme: ResolvedTheme,
    pub chat_font_kind: Option<cpui::FontKind>,
    pub accounts: Vec<Account>,
    pub active_accounts: HashMap<Platform, Account>,
    pub saved_home_channels: HashMap<Platform, Vec<String>>,
    pub watched_channels: Vec<WatchedChannel>,
    pub user_aliases: HashMap<(Platform, String), String>,
    pub tab_layouts: HashMap<String, WatchedChannelsLayout>,
    pub active_tab_id: String,
    pub tab_unread: HashMap<String, usize>,
    pub tab_mentions: HashMap<String, usize>,
    pub tab_history: Vec<String>,
    pub tab_history_pos: usize,

    // Message buffers & live channel metadata
    pub channel_messages: HashMap<String, VecDeque<EnrichedChatRow>>,
    channel_identities: HashMap<String, HashSet<String>>,
    pub room_states: HashMap<(Platform, String), RoomState>,
    pub stream_statuses: HashMap<(Platform, String), StreamStatus>,
    pub connection_states: HashMap<String, PlatformConnectionState>,
    pub automod_held: Vec<AutoModHeldEvent>,
    pub whispers: Vec<TwitchWhisperEvent>,
    pub pinned_messages: HashMap<String, String>,
    pub now_playing: HashMap<String, TwirNowPlayingTrack>,
    pub bot_commands: HashMap<String, Vec<PrefixedBotCommand>>,
    pub recent_authors: HashMap<String, Vec<AuthorEntry>>,
    pub resolved_avatars: HashMap<(Platform, String), String>,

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
    pub backend: Option<BackendClient>,
    pub twitch_auth: Option<TwitchAuth>,
    pub youtube_auth: Option<YouTubeAuth>,
    pub kick_auth: Option<KickAuth>,
    pub vkplay_auth: Option<VkPlayAuth>,
    pub auth_server: Option<AuthServerHandle>,
    pub overlay_server: Option<OverlayServerHandle>,
    pub obs_client: Option<Arc<ObsRemoteClient>>,
    pub obs_snapshot: Option<ObsRemoteSnapshot>,
    pub image_uploader: ImageUploaderClient,
    pub translation_client: TranslationClient,
    pub bot_client: BotIntegrationsClient,
    pub notifications: Arc<NotificationDispatcher>,
    pub plugin_host: Option<Arc<PluginHost>>,

    // Async -> UI bridge
    ui_tx: mpsc::UnboundedSender<RuntimeSignal>,
    ui_rx: mpsc::UnboundedReceiver<RuntimeSignal>,
    waker: Arc<StdMutex<Option<Waker>>>,
    inflight_user_lookups: HashSet<(Platform, String)>,
    inflight_avatar_lookups: HashSet<(Platform, String)>,
    loaded_emote_channels: HashSet<(Platform, String)>,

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
        let tokio_rt = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .thread_name("twirchat-rt")
                .build()?,
        );

        let db = Database::open(&config.db_path)?;
        let _ = db.get_or_create_client_secret()?;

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
        let user_aliases: HashMap<(Platform, String), String> = alias_store
            .find_all()
            .unwrap_or_default()
            .into_iter()
            .map(|a| ((a.platform, a.platform_user_id), a.alias))
            .collect();

        let retention = HistoryRetention {
            max_messages: prefs.chat_logging.max_messages.max(100),
            max_age_days: prefs.chat_logging.max_age_days,
        };
        let batch_writer = MessageBatchWriter::new(message_store.clone(), retention);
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
        let emote_providers = EmoteProvidersClient::default_client(Some(badge_store.clone()));
        let avatar_resolver = AvatarResolver::default_resolver();
        let image_cache = ImageCache::new(config.image_cache_dir.clone());
        let paint_cache = PaintCache::default();
        let icon_cache = IconCache::default();

        let rules_engine = CompiledRulesEngine::compile(&prefs.chat_rules, &accounts)
            .or_else(|_| CompiledRulesEngine::compile(&Default::default(), &accounts))?;
        let similarity =
            MessageSimilarityClassifier::new(prefs.message_similarity.clone(), &accounts);

        let backend = BackendClient::new(&config, &db).ok();
        let coordinator = {
            let _guard = tokio_rt.enter();
            Arc::new(
                PlatformCoordinator::new(config.clone(), db.clone(), backend.clone())?
                    .with_preload_history(prefs.chat_logging.twitch_history_enabled),
            )
        };

        let twitch_auth = TwitchAuth::new(&config, db.clone()).ok();
        let youtube_auth = YouTubeAuth::new(&config, db.clone()).ok();
        let kick_auth = backend
            .as_ref()
            .and_then(|b| KickAuth::new(&config, db.clone(), b.clone()).ok());
        let vkplay_auth = VkPlayAuth::new(&config, db.clone()).ok();

        let (ui_tx, ui_rx) = mpsc::unbounded_channel();
        let waker = Arc::new(StdMutex::new(None));

        let image_uploader = ImageUploaderClient::new();
        let translation_client = TranslationClient::new();
        let bot_client = BotIntegrationsClient::new();
        let notifications = Arc::new(NotificationDispatcher::new());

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
            last_flush_at: Instant::now(),
            prefs,
            resolved_theme,
            chat_font_kind,
            accounts,
            active_accounts,
            saved_home_channels,
            watched_channels,
            user_aliases,
            tab_layouts,
            active_tab_id: HOME_TAB_ID.to_string(),
            tab_unread: HashMap::new(),
            tab_mentions: HashMap::new(),
            tab_history: vec![HOME_TAB_ID.to_string()],
            tab_history_pos: 0,
            channel_messages: HashMap::new(),
            channel_identities: HashMap::new(),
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
            backend,
            twitch_auth,
            youtube_auth,
            kick_auth,
            vkplay_auth,
            auth_server: None,
            overlay_server: None,
            obs_client: None,
            obs_snapshot: None,
            image_uploader,
            translation_client,
            bot_client,
            notifications,
            plugin_host: None,
            ui_tx,
            ui_rx,
            waker,
            inflight_user_lookups: HashSet::new(),
            inflight_avatar_lookups: HashSet::new(),
            loaded_emote_channels: HashSet::new(),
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

        // Load persisted SQLite messages into channel buffers immediately so chat has content on frame 1.
        runtime.load_persisted_messages_on_startup();

        if enable_network_services {
            runtime.start_background_services();
        }

        Ok(runtime)
    }

    pub fn set_waker(&self, waker: Waker) {
        self.image_cache.set_waker(waker.clone());
        if let Ok(mut guard) = self.waker.lock() {
            *guard = Some(waker);
        }
    }

    fn wake_ui(&self) {
        if let Ok(guard) = self.waker.lock()
            && let Some(w) = guard.as_ref()
        {
            w.wake();
        }
    }

    fn emit_signal_from_task(
        tx: &mpsc::UnboundedSender<RuntimeSignal>,
        waker: &Arc<StdMutex<Option<Waker>>>,
        signal: RuntimeSignal,
    ) {
        let _ = tx.send(signal);
        if let Ok(guard) = waker.lock()
            && let Some(w) = guard.as_ref()
        {
            w.wake();
        }
    }

    fn load_persisted_messages_on_startup(&mut self) {
        // 1. Load recent messages for each watched channel.
        let watched_list = self.watched_channels.clone();
        for wc in &watched_list {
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

        // 2. Load recent messages for Home / saved channels.
        let home_query = ChatHistoryQuery {
            limit: Some(HOME_BUFFER_CAPACITY.min(200)),
            ..ChatHistoryQuery::default()
        };
        if let Ok(page) = self.message_store.search(&home_query, false) {
            for msg in page.messages {
                self.ingest_message(msg, false);
            }
        }
    }

    fn start_background_services(&mut self) {
        let handle = self.tokio_rt.handle().clone();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);

        // 1. Bridge PlatformCoordinator broadcast events -> UI channel + Waker.
        let mut platform_rx = self.coordinator.subscribe_events();
        let tx_plat = tx.clone();
        let waker_plat = Arc::clone(&waker);
        handle.spawn(async move {
            loop {
                match platform_rx.recv().await {
                    Ok(ev) => {
                        Self::emit_signal_from_task(
                            &tx_plat,
                            &waker_plat,
                            RuntimeSignal::PlatformEvent(ev),
                        );
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        debug!(skipped, "platform event receiver lagged");
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        // 2. Start 7TV EventAPI v3 client + bridge events.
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
                Self::emit_signal_from_task(&tx_stv, &waker_stv, RuntimeSignal::SevenTvEvent(ev));
            }
        });

        // 3. Start local OAuth callback server (gracefully warn if port busy).
        if let (Some(yt), Some(kick), Some(vk)) = (
            self.youtube_auth.clone(),
            self.kick_auth.clone(),
            self.vkplay_auth.clone(),
        ) {
            let port = self.config.auth_server_port;
            match self
                .tokio_rt
                .block_on(start_auth_server(port, yt, kick, vk))
            {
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

        // 6. Connect saved home channels & active watched channels.
        let saved_home = self.saved_home_channels.clone();
        let active_accounts = self.active_accounts.clone();
        let coord_home = Arc::clone(&self.coordinator);
        handle.spawn(async move {
            for (platform, slugs) in saved_home {
                if let Some(slug) = slugs.first() {
                    let _ = coord_home.connect_home_channel(platform, slug).await;
                }
            }
            // Also connect each active authenticated account's own channel if none saved for that platform.
            for (platform, acc) in active_accounts {
                if !acc.username.is_empty() {
                    let _ = coord_home
                        .connect_home_channel(platform, &acc.username)
                        .await;
                }
            }
        });

        self.sync_active_watched_connections();

        // 7. Prefetch global 7TV/BTTV/FFZ emotes & global Twitch badges in background.
        let stv_client = self.seventv_client.clone();
        let providers = self.emote_providers.clone();
        let badges = self.coordinator.badges().clone();
        let tx_em = tx.clone();
        let waker_em = Arc::clone(&waker);
        handle.spawn(async move {
            let (stv_res, bttv_res, ffz_res) = tokio::join!(
                stv_client.fetch_global_emotes(),
                providers.fetch_bttv_global(),
                providers.fetch_ffz_global(),
            );
            if let Ok(emotes) = stv_res {
                Self::emit_signal_from_task(
                    &tx_em,
                    &waker_em,
                    RuntimeSignal::GlobalEmotesLoaded {
                        provider: EmoteProvider::SevenTv,
                        emotes,
                    },
                );
            }
            if let Ok(emotes) = bttv_res {
                Self::emit_signal_from_task(
                    &tx_em,
                    &waker_em,
                    RuntimeSignal::GlobalEmotesLoaded {
                        provider: EmoteProvider::Bttv,
                        emotes,
                    },
                );
            }
            if let Ok(emotes) = ffz_res {
                Self::emit_signal_from_task(
                    &tx_em,
                    &waker_em,
                    RuntimeSignal::GlobalEmotesLoaded {
                        provider: EmoteProvider::Ffz,
                        emotes,
                    },
                );
            }
            if let Ok(global_badges) = providers.fetch_twitch_global_badges(None).await {
                badges.set_global_badges(global_badges);
            }
        });

        // 8. Prefetch channel cosmetics for already-known watched channels.
        let channels_to_load: Vec<(Platform, String)> = self
            .watched_channels
            .iter()
            .map(|wc| (wc.platform, wc.channel_slug.clone()))
            .collect();
        for (platform, slug) in channels_to_load {
            self.load_channel_cosmetics(platform, &slug);
        }
    }

    pub fn collect_status_targets(&self) -> Vec<ChannelStatusQuery> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for wc in &self.watched_channels {
            let norm = wc.platform.normalize_channel_slug(&wc.channel_slug);
            if seen.insert((wc.platform, norm.clone())) {
                out.push(ChannelStatusQuery {
                    platform: wc.platform,
                    channel_login: norm,
                    channel_id: None,
                });
            }
        }
        for (platform, slugs) in &self.saved_home_channels {
            for slug in slugs {
                let norm = platform.normalize_channel_slug(slug);
                if seen.insert((*platform, norm.clone())) {
                    out.push(ChannelStatusQuery {
                        platform: *platform,
                        channel_login: norm,
                        channel_id: None,
                    });
                }
            }
        }
        out
    }

    /// Drains pending background events and image completions without blocking the UI thread.
    pub fn poll(&mut self) -> bool {
        let mut had_updates = self.image_cache.poll_completed() > 0;

        for _ in 0..MAX_SIGNALS_PER_TICK {
            match self.ui_rx.try_recv() {
                Ok(signal) => {
                    had_updates = true;
                    self.handle_signal(signal);
                }
                Err(_) => break,
            }
        }

        // Expire ephemeral toast notice if elapsed.
        if let Some(toast) = &self.toast_notice
            && Instant::now() >= toast.expires_at
        {
            self.toast_notice = None;
            had_updates = true;
        }

        // Periodic batched SQLite & log flush.
        if self.last_flush_at.elapsed() >= FLUSH_INTERVAL {
            self.flush_persistence();
            self.last_flush_at = Instant::now();
        }

        had_updates
    }

    pub fn flush_persistence(&mut self) {
        if self.batch_writer.pending_len() > 0 {
            let _ = self.batch_writer.flush(true);
        }
        let _ = self.file_logger.flush();
    }

    fn handle_signal(&mut self, signal: RuntimeSignal) {
        match signal {
            RuntimeSignal::PlatformEvent(ev) => self.handle_platform_event(ev),
            RuntimeSignal::SevenTvEvent(ev) => self.handle_seventv_event(ev),
            RuntimeSignal::AvatarResolved {
                platform,
                user_id,
                url,
            } => {
                self.inflight_avatar_lookups
                    .remove(&(platform, user_id.clone()));
                if !url.is_empty() {
                    self.resolved_avatars
                        .insert((platform, user_id.clone()), url.clone());
                    // Backfill existing buffered messages from this author so avatars appear live.
                    for deque in self.channel_messages.values_mut() {
                        for row in deque.iter_mut() {
                            if row.message.platform == platform
                                && row.message.author.id == user_id
                                && row.message.author.avatar_url.is_none()
                            {
                                row.message.author.avatar_url = Some(url.clone());
                            }
                        }
                    }
                    // Prefetch 28px and 18px circular bitmaps immediately.
                    let rt_handle = self.tokio_rt.handle();
                    let _ = self
                        .image_cache
                        .get_or_request_avatar(&url, 56, Some(rt_handle));
                }
            }
            RuntimeSignal::UserCosmeticsLoaded {
                platform,
                user_id,
                cosmetics,
            } => {
                self.inflight_user_lookups
                    .remove(&(platform, user_id.clone()));
                self.cosmetics
                    .set_user_cosmetics(platform, &user_id, cosmetics);
            }
            RuntimeSignal::UserProviderBadgesLoaded {
                platform,
                user_id,
                badges,
            } => {
                self.cosmetics
                    .set_user_provider_badges(platform, &user_id, badges);
            }
            RuntimeSignal::GlobalEmotesLoaded { provider, emotes } => {
                self.cosmetics.set_global_emotes(provider, emotes);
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
                self.cosmetics
                    .set_channel_emotes(platform, &channel_id, provider, emotes.clone());
                if provider == EmoteProvider::SevenTv
                    && let (Some(stv_events), Some(set_id)) = (&self.seventv_events, emote_set_id)
                {
                    stv_events.track_channel(
                        platform,
                        &channel_id,
                        seven_tv_user_id,
                        set_id,
                        emote_set_name.unwrap_or_else(|| channel_id.clone()),
                        emotes,
                    );
                }
            }
            RuntimeSignal::BotCommandsLoaded {
                channel_key,
                commands,
            } => {
                self.bot_commands.insert(channel_key, commands);
            }
            RuntimeSignal::NowPlayingLoaded { channel_key, track } => {
                if let Some(t) = track {
                    self.now_playing.insert(channel_key, t);
                } else {
                    self.now_playing.remove(&channel_key);
                }
            }
            RuntimeSignal::AuthSignedIn(ev) => {
                self.reload_accounts();
                self.pending_device_code = None;
                self.pending_callbacks
                    .push_back(UiRuntimeCallback::DeviceCodeClosed);
                let _ = self.channel_store.save(ev.platform, &ev.channel_slug);
                self.saved_home_channels = self.channel_store.find_all().unwrap_or_default();
                if self.network_enabled {
                    let coord = Arc::clone(&self.coordinator);
                    let platform = ev.platform;
                    let slug = ev.channel_slug.clone();
                    self.tokio_rt.spawn(async move {
                        let _ = coord.connect_home_channel(platform, &slug).await;
                    });
                }
                self.push_toast(
                    format!(
                        "Signed in to {} as {}",
                        ev.platform.display_name(),
                        ev.display_name
                    ),
                    false,
                );
            }
            RuntimeSignal::DeviceCodePrompt(prompt) => {
                self.pending_device_code = Some(prompt.clone());
                self.pending_callbacks
                    .push_back(UiRuntimeCallback::DeviceCodeOpened(prompt));
            }
            RuntimeSignal::DeviceCodeFinished(res) => match res {
                Ok(ev) => self.handle_signal(RuntimeSignal::AuthSignedIn(ev)),
                Err(err) => {
                    self.pending_device_code = None;
                    self.pending_callbacks
                        .push_back(UiRuntimeCallback::DeviceCodeClosed);
                    self.push_toast(format!("Twitch sign-in failed: {err}"), true);
                }
            },
            RuntimeSignal::SendFinished {
                pane_id,
                submitted,
                keep_input,
                result,
            } => match result {
                Ok(outcome) => {
                    if let SendChatOutcome::TwitchCommandHandled(feedback) = outcome
                        && !feedback.is_empty()
                    {
                        self.push_toast(feedback, false);
                    }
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
            },
            RuntimeSignal::ImageUploaded { pane_id, result } => match result {
                Ok(upload) => {
                    self.pending_callbacks
                        .push_back(UiRuntimeCallback::ImageUploaded {
                            pane_id,
                            image_url: upload.image_url,
                        });
                    self.push_toast("Image uploaded and link inserted".to_string(), false);
                }
                Err(err) => {
                    self.push_toast(format!("Image upload failed: {err}"), true);
                }
            },
            RuntimeSignal::TranslationFinished {
                identity_key,
                result,
            } => match result {
                Ok(tr) => {
                    for deque in self.channel_messages.values_mut() {
                        for row in deque.iter_mut() {
                            if row.message.identity_key() == identity_key {
                                row.translated_text = Some(tr.text.clone());
                            }
                        }
                    }
                }
                Err(err) => {
                    self.push_toast(format!("Translation failed: {err}"), true);
                }
            },
            RuntimeSignal::Notice { text, is_error } => {
                self.push_toast(text, is_error);
            }
        }
    }

    fn handle_platform_event(&mut self, event: PlatformRuntimeEvent) {
        match event {
            PlatformRuntimeEvent::ChatMessage(msg) | PlatformRuntimeEvent::Notice(msg) => {
                self.ingest_message(*msg, true);
            }
            PlatformRuntimeEvent::ChatBatch(batch) => {
                for msg in batch {
                    self.ingest_message(msg, false);
                }
            }
            PlatformRuntimeEvent::ChatEvent(ev) => {
                if let Some(overlay) = &self.overlay_server {
                    overlay.push_event(*ev);
                }
            }
            PlatformRuntimeEvent::RoomState {
                platform,
                channel_id,
                state,
            } => {
                let norm = platform.normalize_channel_id(&channel_id);
                self.room_states.insert((platform, norm), state);
            }
            PlatformRuntimeEvent::Moderation(outcome) => {
                self.apply_moderation_outcome(outcome);
            }
            PlatformRuntimeEvent::ConnectionState {
                owner_id, state, ..
            } => {
                self.connection_states.insert(owner_id, state);
            }
            PlatformRuntimeEvent::StreamStatuses(statuses) => {
                for status in statuses {
                    let norm = status.platform.normalize_channel_id(&status.channel_id);
                    self.stream_statuses.insert((status.platform, norm), status);
                }
            }
            PlatformRuntimeEvent::DeviceCode(prompt) => {
                self.pending_device_code = Some(prompt.clone());
                self.pending_callbacks
                    .push_back(UiRuntimeCallback::DeviceCodeOpened(prompt));
            }
            PlatformRuntimeEvent::AutoModHeld(held) => {
                self.ingest_automod_held(*held);
            }
            PlatformRuntimeEvent::Whisper(whisper) => {
                self.whispers.push(*whisper);
                if self.whispers.len() > 200 {
                    let excess = self.whispers.len() - 200;
                    self.whispers.drain(0..excess);
                }
            }
        }
    }

    fn handle_seventv_event(&mut self, event: SevenTvEventOutput) {
        match event {
            SevenTvEventOutput::CatalogUpdated {
                platform,
                channel_id,
                emotes,
            } => {
                self.cosmetics.set_channel_emotes(
                    platform,
                    &channel_id,
                    EmoteProvider::SevenTv,
                    emotes,
                );
            }
            SevenTvEventOutput::Notice(notice) => {
                let msg = notice.to_chat_message(
                    format!("7tv-{}", Uuid::new_v4()),
                    Utc::now().timestamp_millis(),
                );
                self.ingest_message(msg, false);
            }
            SevenTvEventOutput::Connected { .. } | SevenTvEventOutput::Disconnected => {}
        }
    }

    /// Full ingestion pipeline: Cosmetics enrichment -> RulesEngine -> Similarity (R9K) ->
    /// Pre-tokenization ONCE -> Bounded channel & Home buffers -> Unread/Mentions -> Persistence/Overlay/Notifications.
    pub fn ingest_message(&mut self, mut raw: NormalizedChatMessage, is_live: bool) {
        raw.channel_id = raw.platform.normalize_channel_id(&raw.channel_id);

        // Apply cached avatar URL if incoming message didn't provide one.
        if raw.author.avatar_url.is_none()
            && !raw.author.id.is_empty()
            && let Some(url) = self
                .resolved_avatars
                .get(&(raw.platform, raw.author.id.clone()))
        {
            raw.author.avatar_url = Some(url.clone());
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

        // 3. R9K similarity classification.
        let similarity = self.similarity.classify_incoming(&classification.message);
        if similarity.similar && self.prefs.message_similarity.hide_similar {
            return;
        }

        // 4. Pre-tokenize ONCE at ingestion time (never re-tokenized per frame).
        let tok_opts = TokenizeOptions {
            zero_width: self.prefs.emote_preferences.zero_width,
            modifiers: self.prefs.emote_preferences.modifiers,
        };
        let tokens = build_message_tokens(&classification.message, tok_opts);

        let row = EnrichedChatRow {
            row_key: self.alloc_row_key(),
            message: classification.message.clone(),
            tokens,
            classification: classification.clone(),
            similarity,
            moderation: None,
            translated_text: None,
            automod_held: None,
        };

        let chan_key = channel_buffer_key(row.message.platform, &row.message.channel_id);
        let inserted_channel =
            self.push_row_to_buffer(&chan_key, row.clone(), WATCHED_BUFFER_CAPACITY);

        // Also mirror into Home buffer if this is a saved home channel or active account's channel.
        let is_home_channel = self.is_home_channel(row.message.platform, &row.message.channel_id);
        let inserted_home = if is_home_channel {
            let mut home_row = row.clone();
            home_row.row_key = self.alloc_row_key();
            self.push_row_to_buffer(HOME_TAB_ID, home_row, HOME_BUFFER_CAPACITY)
        } else {
            false
        };

        if !inserted_channel && !inserted_home {
            return;
        }

        // Record recent author for `@mention` autocomplete and avatar lookup.
        if row.message.kind != MessageKind::System && !row.message.author.display_name.is_empty() {
            self.record_recent_author(&chan_key, &row.message);
            if is_home_channel {
                self.record_recent_author(HOME_TAB_ID, &row.message);
            }
        }

        // Trigger async cosmetic/avatar lookups & image prefetches when network is enabled.
        if self.network_enabled {
            self.schedule_message_media_prefetch(&row.message);
        }

        if is_live {
            // Update tab unread / mention counters for non-active tabs.
            self.update_tab_counters(&row);

            // Persist to SQLite batch writer & file logger.
            self.batch_writer.enqueue(row.message.clone());
            self.file_logger
                .enqueue(&row.message, &self.prefs.chat_logging);

            // Broadcast to OBS browser overlay.
            if let Some(overlay) = &self.overlay_server {
                overlay.push_message(row.message.clone());
            }

            // Dispatch desktop/sound notification if highlight/mention triggered.
            if (classification.mention || classification.sound)
                && similarity.trigger_highlights
                && self.network_enabled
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
        let classification = MessageClassification {
            message: synthetic.clone(),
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
        let row = EnrichedChatRow {
            row_key: self.alloc_row_key(),
            message: synthetic.clone(),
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
        };
        let chan_key = channel_buffer_key(Platform::Twitch, &synthetic.channel_id);
        self.push_row_to_buffer(&chan_key, row, WATCHED_BUFFER_CAPACITY);
    }

    fn apply_moderation_outcome(&mut self, outcome: ModerationOutcome) {
        let norm_channel = outcome.platform.normalize_channel_id(&outcome.channel_id);
        let chan_key = channel_buffer_key(outcome.platform, &norm_channel);
        for key in [chan_key.as_str(), HOME_TAB_ID] {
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
                        row.moderation = Some(outcome.clone());
                    }
                }
            }
        }
    }

    fn push_row_to_buffer(
        &mut self,
        buffer_key: &str,
        row: EnrichedChatRow,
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
        if !identities.insert(identity) {
            return false;
        }
        let deque = self
            .channel_messages
            .entry(buffer_key.to_string())
            .or_insert_with(|| VecDeque::with_capacity(capacity));
        while deque.len() >= capacity {
            if let Some(evicted) = deque.pop_front() {
                let evicted_key = chat_message_identity(
                    evicted.message.platform,
                    &evicted.message.channel_id,
                    &evicted.message.id,
                );
                identities.remove(&evicted_key);
            }
        }
        deque.push_back(row);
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

    fn schedule_message_media_prefetch(&mut self, message: &NormalizedChatMessage) {
        let rt_handle = self.tokio_rt.handle();

        // Prefetch emote & badge images.
        for emote in &message.emotes {
            let _ =
                self.image_cache
                    .get_or_request(&emote.image_url, self.frame_no, Some(rt_handle));
        }
        for badge in &message.author.badges {
            if let Some(url) = &badge.image_url {
                let _ = self
                    .image_cache
                    .get_or_request(url, self.frame_no, Some(rt_handle));
            }
        }
        if let Some(url) = &message.author.avatar_url {
            let _ = self
                .image_cache
                .get_or_request_avatar(url, 56, Some(rt_handle));
        } else if !message.author.id.is_empty()
            && matches!(message.platform, Platform::Twitch | Platform::Kick)
        {
            let key = (message.platform, message.author.id.clone());
            if !self.resolved_avatars.contains_key(&key) && self.inflight_avatar_lookups.insert(key)
            {
                let resolver = self.avatar_resolver.clone();
                let platform = message.platform;
                let user_id = message.author.id.clone();
                let _username = message.author.username.clone();
                let tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                let twitch_auth = self.twitch_auth_context();
                self.tokio_rt.spawn(async move {
                    let resolved = resolver
                        .resolve(platform, &user_id, twitch_auth.as_ref())
                        .await;
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::AvatarResolved {
                            platform,
                            user_id,
                            url: resolved.unwrap_or_default(),
                        },
                    );
                });
            }
        }

        // Schedule 7TV user cosmetics lookup (paints & active badge) for Twitch/Kick authors.
        if !message.author.id.is_empty()
            && matches!(message.platform, Platform::Twitch | Platform::Kick)
            && self
                .cosmetics
                .get_user_cosmetics(message.platform, &message.author.id)
                .is_none()
        {
            let key = (message.platform, message.author.id.clone());
            if self.inflight_user_lookups.insert(key) {
                let stv = self.seventv_client.clone();
                let providers = self.emote_providers.clone();
                let community_prefs = self.prefs.emote_preferences.community_badges.clone();
                let platform = message.platform;
                let user_id = message.author.id.clone();
                let username = message.author.username.clone();
                let badges_enabled = self.prefs.emote_preferences.badges;
                let tx = self.ui_tx.clone();
                let waker = Arc::clone(&self.waker);
                self.tokio_rt.spawn(async move {
                    if let Some(cosmetics) =
                        stv.cached_user_cosmetics(platform, &user_id, false).await
                    {
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::UserCosmeticsLoaded {
                                platform,
                                user_id: user_id.clone(),
                                cosmetics,
                            },
                        );
                    }
                    if platform == Platform::Twitch {
                        let badges = providers
                            .get_provider_and_community_badges(
                                platform,
                                &user_id,
                                username.as_deref(),
                                &community_prefs,
                                badges_enabled,
                            )
                            .await;
                        if !badges.is_empty() {
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::UserProviderBadgesLoaded {
                                    platform,
                                    user_id,
                                    badges,
                                },
                            );
                        }
                    }
                });
            }
        }
    }

    fn update_tab_counters(&mut self, row: &EnrichedChatRow) {
        if row.message.kind == MessageKind::System {
            return;
        }
        let msg_norm = row
            .message
            .platform
            .normalize_channel_id(&row.message.channel_id);
        let matching_watched_ids: Vec<String> = self
            .watched_channels
            .iter()
            .filter(|w| {
                w.platform == row.message.platform
                    && w.platform.normalize_channel_id(&w.channel_slug) == msg_norm
            })
            .map(|w| w.id.clone())
            .collect();

        let tab_ids: Vec<String> = self.all_open_tab_ids();
        for tab_id in tab_ids {
            if tab_id == self.active_tab_id {
                continue;
            }
            let belongs = if tab_id == HOME_TAB_ID {
                self.is_home_channel(row.message.platform, &msg_norm)
            } else if let Some(layout) = self.tab_layouts.get(&tab_id) {
                let ids = layout.active_watched_channel_ids();
                matching_watched_ids.iter().any(|wid| ids.contains(wid))
            } else {
                matching_watched_ids.contains(&tab_id)
            };
            if belongs {
                *self.tab_unread.entry(tab_id.clone()).or_insert(0) += 1;
                if row.classification.mention {
                    *self.tab_mentions.entry(tab_id).or_insert(0) += 1;
                }
            }
        }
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
        self.rebuild_rules_engine();
    }

    pub fn rebuild_rules_engine(&mut self) {
        if let Ok(engine) = CompiledRulesEngine::compile(&self.prefs.chat_rules, &self.accounts) {
            self.rules_engine = engine;
        }
        self.similarity
            .configure(self.prefs.message_similarity.clone(), Some(&self.accounts));
    }

    pub fn twitch_auth_context(&self) -> Option<TwitchAuthContext> {
        let client_id = self.config.oauth_clients.twitch_client_id.clone()?;
        let acc = self.active_accounts.get(&Platform::Twitch)?;
        let tok = self.account_store.get_tokens(&acc.id).ok().flatten()?;
        Some(TwitchAuthContext {
            access_token: tok.access_token,
            client_id,
        })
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
        self.watched_channels.iter().find(|w| w.id == id)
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

        // Update tab navigation history.
        if self.tab_history_pos + 1 < self.tab_history.len() {
            self.tab_history.truncate(self.tab_history_pos + 1);
        }
        self.tab_history.push(tab_id.to_string());
        if self.tab_history.len() > 64 {
            self.tab_history.remove(0);
        }
        self.tab_history_pos = self.tab_history.len().saturating_sub(1);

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
            self.select_tab(&wc.id);
        }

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
            self.push_toast(
                "Tab is locked. Unlock it before closing.".to_string(),
                false,
            );
            return;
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
        self.sync_active_watched_connections();
        Ok(new_id)
    }

    pub fn close_pane(&mut self, panel_id: &str) -> Result<(), String> {
        self.active_layout_mut()
            .root
            .close_panel(panel_id)
            .map_err(|e| e.to_string())?;
        self.persist_active_layout();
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

    pub fn sync_active_watched_connections(&self) {
        if !self.network_enabled {
            return;
        }
        let mut wanted = HashSet::new();
        for tab_id in self.all_open_tab_ids() {
            if let Some(layout) = self.tab_layouts.get(&tab_id) {
                for wid in layout.active_watched_channel_ids() {
                    wanted.insert(wid);
                }
            }
        }
        let ids: Vec<String> = wanted.into_iter().collect();
        let coord = Arc::clone(&self.coordinator);
        self.tokio_rt.spawn(async move {
            let _ = coord.set_active_watched_channels(&ids).await;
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
        let coord = Arc::clone(&self.coordinator);
        let twitch_auth = self.twitch_auth_context();
        let backend = self.backend.clone();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        let bot_client = self.bot_client.clone();
        let twir_enabled = self.prefs.app_settings.twir_integration_enabled;
        let twir_np = self.prefs.app_settings.twir_now_playing_enabled;
        let jeetbot_enabled = self.prefs.app_settings.jeetbot_integration_enabled;

        self.tokio_rt.spawn(async move {
            // Resolve Twitch numeric broadcaster ID when possible for 7TV / BTTV / FFZ / Helix badges.
            let mut broadcaster_id: Option<String> = None;
            if platform == Platform::Twitch {
                if let Some(auth) = &twitch_auth {
                    let creds = TwitchHelixCredentials {
                        access_token: auth.access_token.clone(),
                        client_id: auth.client_id.clone(),
                        user_id: String::new(),
                    };
                    if let Ok(uid) = coord.helix().resolve_user_id(&creds, &norm).await {
                        broadcaster_id = Some(uid);
                    }
                }
                if broadcaster_id.is_none()
                    && let Some(b) = &backend
                    && let Ok(u) = b.fetch_twitch_user(&norm, false).await
                {
                    broadcaster_id = Some(u.id);
                }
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
                        emotes: found.emotes,
                        seven_tv_user_id: found.seven_tv_user_id,
                        emote_set_id: found.active_emote_set_id,
                        emote_set_name: found.active_emote_set_name,
                    },
                );
            }

            // BTTV & FFZ & Twitch channel badges / emotes (Twitch only)
            if platform == Platform::Twitch {
                if let Some(bid) = broadcaster_id.as_deref() {
                    if let Ok(emotes) = providers.fetch_bttv_channel(bid).await {
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::ChannelEmotesLoaded {
                                platform,
                                channel_id: norm.clone(),
                                provider: EmoteProvider::Bttv,
                                emotes,
                                seven_tv_user_id: None,
                                emote_set_id: None,
                                emote_set_name: None,
                            },
                        );
                    }
                    if let Ok((emotes, _room_badges)) = providers.fetch_ffz_room(bid).await {
                        Self::emit_signal_from_task(
                            &tx,
                            &waker,
                            RuntimeSignal::ChannelEmotesLoaded {
                                platform,
                                channel_id: norm.clone(),
                                provider: EmoteProvider::Ffz,
                                emotes,
                                seven_tv_user_id: None,
                                emote_set_id: None,
                                emote_set_name: None,
                            },
                        );
                    }
                    if let Ok(ch_badges) = providers
                        .fetch_twitch_channel_badges(&norm, Some(bid), twitch_auth.as_ref())
                        .await
                    {
                        coord.badges().set_channel_badges(&norm, ch_badges);
                    }
                    if let Some(auth) = &twitch_auth
                        && let Ok((ch_emotes, _sub_emotes, global_emotes)) = providers
                            .fetch_twitch_helix_emotes(auth, Some(bid), None)
                            .await
                    {
                        if !global_emotes.is_empty() {
                            Self::emit_signal_from_task(
                                &tx,
                                &waker,
                                RuntimeSignal::GlobalEmotesLoaded {
                                    provider: EmoteProvider::Twitch,
                                    emotes: global_emotes,
                                },
                            );
                        }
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

                if twir_np && let Some(bid) = broadcaster_id.as_deref() {
                    let track = bot_client.fetch_twir_now_playing(platform, bid).await;
                    Self::emit_signal_from_task(
                        &tx,
                        &waker,
                        RuntimeSignal::NowPlayingLoaded {
                            channel_key: channel_buffer_key(platform, &norm),
                            track,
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
            Self::emit_signal_from_task(
                &tx,
                &waker,
                RuntimeSignal::SendFinished {
                    pane_id,
                    submitted,
                    keep_input,
                    result,
                },
            );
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
        let Some(client_id) = self.config.oauth_clients.twitch_client_id.clone() else {
            self.push_toast("Twitch client ID is not configured".to_string(), true);
            return;
        };
        let Some(acc) = self.active_accounts.get(&Platform::Twitch).cloned() else {
            self.push_toast("Sign in to Twitch to manage AutoMod".to_string(), true);
            return;
        };
        let Ok(Some(tokens)) = self.account_store.get_tokens(&acc.id) else {
            self.push_toast("Missing Twitch credentials".to_string(), true);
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
        let settings = self.prefs.image_uploader.clone();
        if !settings.enabled {
            self.push_toast(
                "Clipboard image upload is disabled (enable in Settings -> Image Uploader)"
                    .to_string(),
                false,
            );
            return;
        }
        let (mime_type, extension) = match detect_raster_image(&png_bytes) {
            Ok((m, e)) => (m.to_string(), e.to_string()),
            Err(err) => {
                self.push_toast(format!("Clipboard image error: {err}"), true);
                return;
            }
        };
        let image = crate::integrations::ClipboardUploadImage {
            mime_type,
            extension,
            bytes: png_bytes,
        };
        let uploader = self.image_uploader.clone();
        let tx = self.ui_tx.clone();
        let waker = Arc::clone(&self.waker);
        self.tokio_rt.spawn(async move {
            let result = uploader
                .upload_custom(&image, &settings)
                .await
                .map_err(|e| e.to_string());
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
                .translate(&req, &settings, None)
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
        self.tokio_rt.spawn(async move {
            if let Err(err) = open_external_url(&url).await {
                warn!(url = %url, error = %err, "failed to open external URL");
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
        self.push_toast(format!("Ignored user {username}"), false);
    }

    pub fn clear_buffer(&mut self, buffer_key: &str) {
        if let Some(deque) = self.channel_messages.get_mut(buffer_key) {
            deque.clear();
        }
        if let Some(ids) = self.channel_identities.get_mut(buffer_key) {
            ids.clear();
        }
    }

    pub fn save_app_settings(&mut self) {
        if let Ok(saved) = self
            .settings_store
            .save_app_settings(&self.prefs.app_settings)
        {
            self.prefs.app_settings = saved;
        }
        self.resolved_theme = resolve_theme_from_settings(&self.prefs.app_settings);
        self.theme_dirty = true;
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
                    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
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
        if let Err(err) = self.account_store.set_active(platform, account_id) {
            self.push_toast(format!("Account switch failed: {err}"), true);
            return;
        }
        self.reload_accounts();
    }

    pub fn remove_account(&mut self, account_id: &str) {
        if let Err(err) = self.account_store.delete(account_id) {
            self.push_toast(format!("Failed to remove account: {err}"), true);
            return;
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

    pub fn shutdown(&mut self) {
        self.flush_persistence();
        if let Some(stv) = self.seventv_events.take() {
            stv.shutdown();
        }
        if let Some(auth) = self.auth_server.take() {
            auth.shutdown();
        }
        if let Some(overlay) = self.overlay_server.take() {
            overlay.stop();
        }
    }
}

impl Drop for AppRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}
