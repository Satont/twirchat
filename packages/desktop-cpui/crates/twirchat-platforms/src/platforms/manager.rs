use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, RwLock as StdRwLock};
use std::time::Duration;

use tokio::sync::{Mutex, RwLock, Semaphore, broadcast, mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{debug, info};

use crate::config::AppConfig;
use crate::model::{
    Account, ModerationAction, NormalizedChatMessage, Platform, PlatformConnectionState,
    WatchedChannel, chat_message_identity,
};
use crate::net::auth::{
    KickAuth, TwitchAuth, YouTubeAuth, load_persisted_twitch_client_id, persist_twitch_client_id,
};
use crate::net::backend_ws::BackendClient;
use crate::net::error::NetError;
use crate::net::http::now_unix_secs;
use crate::platforms::events::PlatformRuntimeEvent;
use crate::platforms::kick::{KickAdapter, KickAdapterConfig, KickApiClient, KickChannelResolver};
use crate::platforms::status_poller::{StatusPoller, StatusPollerDeps};
use crate::platforms::twitch::{
    CommandExecutionResult, TwitchBadgeCatalog, TwitchCommandDispatcher, TwitchHelixClient,
    TwitchHelixCredentials, TwitchHistoryClient, TwitchHistoryQuery, TwitchIrcAuth,
    TwitchIrcReaderPool, TwitchIrcReaderPoolConfig, TwitchIrcSubscription, TwitchSendOutcome,
    TwitchSenderPool,
};
use crate::platforms::vkplay::{VkPlayAdapter, VkPlayAdapterConfig};
use crate::platforms::youtube::{YouTubeActionHandle, YouTubeAdapter, YouTubeAdapterConfig};
use crate::store::{AccountStore, Database, WatchedChannelStore};

pub const HOME_BUFFER_CAPACITY: usize = 500;
pub const WATCHED_BUFFER_CAPACITY: usize = 200;
const MAX_CONCURRENT_ACTIVATIONS: usize = 4;

/// Bounded ring buffer with identity-based deduplication.
#[derive(Debug, Clone)]
pub struct MessageRingBuffer {
    capacity: usize,
    items: VecDeque<NormalizedChatMessage>,
    identities: HashSet<String>,
}

impl MessageRingBuffer {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            items: VecDeque::with_capacity(cap),
            identities: HashSet::with_capacity(cap),
        }
    }

    pub fn push(&mut self, message: NormalizedChatMessage) -> bool {
        let key = chat_message_identity(message.platform, &message.channel_id, &message.id);
        if !self.identities.insert(key) {
            return false;
        }
        while self.items.len() >= self.capacity {
            if let Some(evicted) = self.items.pop_front() {
                let evicted_key =
                    chat_message_identity(evicted.platform, &evicted.channel_id, &evicted.id);
                self.identities.remove(&evicted_key);
            }
        }
        self.items.push_back(message);
        true
    }

    pub fn prepend_history(&mut self, history: Vec<NormalizedChatMessage>) {
        if history.is_empty() {
            return;
        }
        let existing: Vec<NormalizedChatMessage> = self.items.drain(..).collect();
        self.identities.clear();
        for msg in history {
            self.push(msg);
        }
        for msg in existing {
            self.push(msg);
        }
    }

    pub fn snapshot(&self) -> Vec<NormalizedChatMessage> {
        self.items.iter().cloned().collect()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

enum ActiveAdapter {
    Twitch(TwitchIrcSubscription),
    Kick(KickAdapter),
    YouTube(YouTubeAdapter),
    VkPlay(VkPlayAdapter),
}

impl ActiveAdapter {
    fn stop_now(&self) {
        match self {
            ActiveAdapter::Twitch(a) => a.stop_now(),
            ActiveAdapter::Kick(a) => a.stop_now(),
            ActiveAdapter::YouTube(a) => a.stop_now(),
            ActiveAdapter::VkPlay(a) => a.stop_now(),
        }
    }

    async fn disconnect(self) {
        match self {
            ActiveAdapter::Twitch(a) => a.disconnect().await,
            ActiveAdapter::Kick(a) => a.disconnect().await,
            ActiveAdapter::YouTube(a) => a.disconnect().await,
            ActiveAdapter::VkPlay(a) => a.disconnect().await,
        }
    }
}

struct ActiveWatchedEntry {
    channel: WatchedChannel,
    adapter: ActiveAdapter,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendChatOutcome {
    TwitchSent(TwitchSendOutcome),
    TwitchCommandHandled(String),
    KickSent { message_id: Option<String> },
    YouTubeSent { message_id: String },
    VkPlaySent,
}

/// Unified Home aggregator (500-msg buffer) + WatchedChannelManager (lazy activation,
/// 200-msg buffers, history preload, per-pane -> per-watched -> default sender routing).
pub struct PlatformCoordinator {
    config: AppConfig,
    db: Database,
    twitch_client_id: Arc<StdRwLock<Option<String>>>,
    twitch_auth: Option<TwitchAuth>,
    accounts: AccountStore,
    watched_store: WatchedChannelStore,
    badges: TwitchBadgeCatalog,
    backend: Option<BackendClient>,
    twitch_reader_pool: TwitchIrcReaderPool,
    twitch_sender_pool: TwitchSenderPool,
    twitch_history: TwitchHistoryClient,
    twitch_helix: TwitchHelixClient,
    twitch_commands: TwitchCommandDispatcher,
    kick_resolver: KickChannelResolver,
    kick_auth: Option<KickAuth>,
    kick_api: KickApiClient,
    youtube_auth: Option<YouTubeAuth>,
    status_poller: Arc<Mutex<StatusPoller>>,
    home_sync_lock: Arc<Mutex<()>>,
    home_adapters: Arc<Mutex<HashMap<Platform, (String, ActiveAdapter)>>>,
    watched_sync_lock: Arc<Mutex<()>>,
    watched_active: Arc<Mutex<HashMap<String, ActiveWatchedEntry>>>,
    activation_sem: Arc<Semaphore>,
    connection_states: Arc<RwLock<HashMap<String, PlatformConnectionState>>>,
    internal_tx: mpsc::Sender<PlatformRuntimeEvent>,
    broadcast_tx: broadcast::Sender<PlatformRuntimeEvent>,
    pump_shutdown: watch::Sender<bool>,
    pump_task: Option<JoinHandle<()>>,
    preload_history: bool,
}

impl PlatformCoordinator {
    pub fn new(
        config: AppConfig,
        db: Database,
        backend: Option<BackendClient>,
    ) -> Result<Self, NetError> {
        let accounts = AccountStore::new(db.clone());
        let watched_store = WatchedChannelStore::new(db.clone());
        let badges = TwitchBadgeCatalog::new();
        let initial_twitch_client_id = config
            .oauth_clients
            .twitch_client_id
            .clone()
            .or_else(|| load_persisted_twitch_client_id(&db));
        let twitch_client_id = Arc::new(StdRwLock::new(initial_twitch_client_id));
        let twitch_auth =
            TwitchAuth::with_shared_client_id(&config, db.clone(), Arc::clone(&twitch_client_id))
                .ok();
        let twitch_sender_pool =
            TwitchSenderPool::new(config.endpoints.twitch_irc_ws_url.clone(), accounts.clone())
                .with_twitch_auth(twitch_auth.clone())
                .with_badges(badges.clone());
        let twitch_history = TwitchHistoryClient::new(backend.clone(), badges.clone())?;
        let twitch_helix = TwitchHelixClient::new(config.endpoints.twitch_helix_url.clone())?
            .with_auth(accounts.clone(), twitch_auth.clone());
        let twitch_commands = TwitchCommandDispatcher::new(twitch_helix.clone());
        let kick_resolver =
            KickChannelResolver::new(config.endpoints.kick_api_url.clone(), backend.clone())?;
        let kick_auth = match &backend {
            Some(b) => KickAuth::new(&config, db.clone(), b.clone()).ok(),
            None => None,
        };
        let kick_api = KickApiClient::new(
            config.endpoints.kick_public_api_url.clone(),
            accounts.clone(),
            kick_auth.clone(),
        )?;
        let youtube_auth = YouTubeAuth::new(&config, db.clone()).ok();

        let status_poller = StatusPoller::new(StatusPollerDeps {
            backend: backend.clone(),
            helix: twitch_helix.clone(),
            kick_resolver: kick_resolver.clone(),
            accounts: accounts.clone(),
            twitch_client_id: Arc::clone(&twitch_client_id),
        });

        let (internal_tx, internal_rx) = mpsc::channel(1024);
        let (broadcast_tx, _) = broadcast::channel(1024);
        let (pump_shutdown, pump_shutdown_rx) = watch::channel(false);

        let twitch_reader_pool = TwitchIrcReaderPool::new(
            TwitchIrcReaderPoolConfig::new(config.endpoints.twitch_irc_ws_url.clone()),
            badges.clone(),
            Some(accounts.clone()),
            twitch_auth.clone(),
            internal_tx.clone(),
        );

        let connection_states = Arc::new(RwLock::new(HashMap::new()));

        let pump_task = tokio::spawn(run_event_pump(
            internal_rx,
            broadcast_tx.clone(),
            connection_states.clone(),
            pump_shutdown_rx,
        ));

        Ok(Self {
            config,
            db,
            twitch_client_id,
            twitch_auth,
            accounts,
            watched_store,
            badges,
            backend,
            twitch_reader_pool,
            twitch_sender_pool,
            twitch_history,
            twitch_helix,
            twitch_commands,
            kick_resolver,
            kick_auth,
            kick_api,
            youtube_auth,
            status_poller: Arc::new(Mutex::new(status_poller)),
            home_sync_lock: Arc::new(Mutex::new(())),
            home_adapters: Arc::new(Mutex::new(HashMap::new())),
            watched_sync_lock: Arc::new(Mutex::new(())),
            watched_active: Arc::new(Mutex::new(HashMap::new())),
            activation_sem: Arc::new(Semaphore::new(MAX_CONCURRENT_ACTIVATIONS)),
            connection_states,
            internal_tx,
            broadcast_tx,
            pump_shutdown,
            pump_task: Some(pump_task),
            preload_history: true,
        })
    }

    pub fn with_show_twitch_join_part(mut self, show_join_part: Arc<AtomicBool>) -> Self {
        self.twitch_reader_pool = self
            .twitch_reader_pool
            .clone()
            .with_show_join_part(show_join_part);
        self
    }

    pub fn set_show_twitch_join_part(&self, enabled: bool) {
        self.twitch_reader_pool.set_show_join_part(enabled);
    }

    pub fn show_twitch_join_part_flag(&self) -> Arc<AtomicBool> {
        self.twitch_reader_pool.show_join_part_flag()
    }

    pub fn with_history_client(mut self, history: TwitchHistoryClient) -> Self {
        self.twitch_history = history;
        self
    }

    pub fn with_preload_history(mut self, enabled: bool) -> Self {
        self.preload_history = enabled;
        self
    }

    pub fn with_sender_outcome_timeout(mut self, timeout: Duration) -> Self {
        self.twitch_sender_pool = self
            .twitch_sender_pool
            .clone()
            .with_outcome_timeout(timeout);
        self
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<PlatformRuntimeEvent> {
        self.broadcast_tx.subscribe()
    }

    pub fn badges(&self) -> &TwitchBadgeCatalog {
        &self.badges
    }

    pub fn sender_pool(&self) -> &TwitchSenderPool {
        &self.twitch_sender_pool
    }

    pub fn twitch_reader_pool(&self) -> &TwitchIrcReaderPool {
        &self.twitch_reader_pool
    }

    pub fn helix(&self) -> &TwitchHelixClient {
        &self.twitch_helix
    }

    pub fn kick_api(&self) -> &KickApiClient {
        &self.kick_api
    }

    pub fn kick_resolver(&self) -> &KickChannelResolver {
        &self.kick_resolver
    }

    pub fn history_client(&self) -> &TwitchHistoryClient {
        &self.twitch_history
    }

    pub fn kick_auth(&self) -> Option<KickAuth> {
        self.kick_auth.clone()
    }

    pub fn youtube_auth(&self) -> Option<YouTubeAuth> {
        self.youtube_auth.clone()
    }

    pub fn twitch_auth(&self) -> Option<TwitchAuth> {
        self.twitch_auth.clone()
    }

    pub fn twitch_client_id_lock(&self) -> Arc<StdRwLock<Option<String>>> {
        Arc::clone(&self.twitch_client_id)
    }

    pub fn current_twitch_client_id(&self) -> Option<String> {
        self.twitch_client_id
            .read()
            .ok()
            .and_then(|guard| guard.clone())
    }

    pub fn set_twitch_client_id(&self, client_id: String) {
        let trimmed = client_id.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Ok(mut guard) = self.twitch_client_id.write() {
            *guard = Some(trimmed.to_string());
        }
        persist_twitch_client_id(&self.db, trimmed);
    }

    pub async fn retain_twitch_sender_channel(
        &self,
        account_id: &str,
        channel: &str,
    ) -> Result<(), NetError> {
        self.twitch_sender_pool
            .retain_channel(account_id, channel)
            .await
    }

    pub async fn invalidate_twitch_sender(&self, account_id: &str) {
        self.twitch_sender_pool.invalidate_account(account_id).await;
    }

    /// Forces an immediate WebSocket reconnect on the Twitch IRC reader shard(s) tracking
    /// `channel_slug` and tears down/re-retains the corresponding Twitch sender socket so both
    /// reading and sending recover cleanly. Returns `true` if a live reader shard was signaled.
    pub async fn force_reconnect_twitch_channel(
        &self,
        channel_slug: &str,
        watched_channel_id: Option<&str>,
    ) -> bool {
        let norm_slug = Platform::Twitch.normalize_channel_id(channel_slug);
        let signaled = self.twitch_reader_pool.force_reconnect_channel(&norm_slug);
        if let Ok(Some(sender)) =
            self.resolve_sender_account(Platform::Twitch, None, watched_channel_id)
        {
            self.twitch_sender_pool.invalidate_account(&sender.id).await;
            let _ = self
                .twitch_sender_pool
                .retain_channel(&sender.id, &norm_slug)
                .await;
        }
        signaled
    }

    pub async fn resolve_valid_twitch_token(
        &self,
        account_id: &str,
        force_refresh: bool,
    ) -> Result<String, NetError> {
        let tokens = self.accounts.get_tokens(account_id)?.ok_or_else(|| {
            NetError::AuthRequired(format!("missing Twitch tokens for {account_id}"))
        })?;
        let expiring_soon = tokens
            .expires_at
            .is_some_and(|exp| exp <= now_unix_secs() + 300);
        if (force_refresh || expiring_soon)
            && let Some(auth) = &self.twitch_auth
        {
            match auth.refresh_token(account_id).await {
                Ok(fresh) => return Ok(fresh),
                Err(err) if force_refresh => return Err(err),
                Err(_) => {}
            }
        }
        Ok(tokens.access_token)
    }

    pub async fn start_status_poller(&self, interval: Duration) {
        self.status_poller
            .lock()
            .await
            .start(interval, self.internal_tx.clone());
    }

    pub async fn set_status_targets(
        &self,
        targets: Vec<crate::net::backend_ws::ChannelStatusQuery>,
    ) {
        self.status_poller.lock().await.set_targets(targets).await;
    }

    pub async fn poll_statuses_now(&self, targets: &[crate::net::backend_ws::ChannelStatusQuery]) {
        let statuses = self.status_poller.lock().await.poll_once(targets).await;
        if !statuses.is_empty() {
            let _ = self
                .internal_tx
                .send(PlatformRuntimeEvent::StreamStatuses(statuses))
                .await;
        }
    }

    // ============================================================
    // Home Aggregator (500-msg ring buffer)
    // ============================================================

    pub async fn connect_home_channel(
        &self,
        platform: Platform,
        channel_slug: &str,
    ) -> Result<(), NetError> {
        let _sync_guard = self.home_sync_lock.lock().await;
        let norm_slug = platform.normalize_channel_slug(channel_slug);
        let owner_id = format!("home:{}", platform.as_str());
        let account = self.accounts.find_by_platform(platform)?;

        // Disconnect any previous home adapter BEFORE spawning the replacement so pooled
        // transports (Twitch IRC) don't attach the new subscription to the old shard first.
        let previous = self.home_adapters.lock().await.remove(&platform);
        if let Some((_, old)) = previous {
            old.disconnect().await;
        }

        let adapter = self.spawn_adapter(platform, &owner_id, &norm_slug, account.as_ref())?;
        self.home_adapters
            .lock()
            .await
            .insert(platform, (norm_slug, adapter));
        Ok(())
    }

    pub async fn disconnect_home_channel(&self, platform: Platform) {
        let _sync_guard = self.home_sync_lock.lock().await;
        if let Some((_, old)) = self.home_adapters.lock().await.remove(&platform) {
            old.disconnect().await;
        }
    }

    // ============================================================
    // WatchedChannelManager (lazy activation + history preload)
    // ============================================================

    /// Synchronizes active watched channel connections to match the currently open tab/split IDs.
    /// Channels no longer referenced disconnect cleanly; newly referenced channels activate lazily
    /// (up to 4 concurrently) and preload recent Twitch history.
    pub async fn set_active_watched_channels(
        &self,
        active_ids: &[String],
    ) -> Result<Vec<String>, NetError> {
        let _sync_guard = self.watched_sync_lock.lock().await;
        let wanted: HashSet<String> = active_ids.iter().cloned().collect();

        // 1. Disconnect channels no longer referenced.
        let to_disconnect: Vec<(String, ActiveWatchedEntry)> = {
            let mut active = self.watched_active.lock().await;
            let remove_keys: Vec<String> = active
                .keys()
                .filter(|id| !wanted.contains(*id))
                .cloned()
                .collect();
            let mut removed = Vec::with_capacity(remove_keys.len());
            for key in remove_keys {
                if let Some(entry) = active.remove(&key) {
                    removed.push((key, entry));
                }
            }
            removed
        };

        let removed_count = to_disconnect.len();
        for (id, entry) in to_disconnect {
            if entry.channel.platform == Platform::Twitch
                && let Ok(Some(sender)) =
                    self.resolve_sender_account(Platform::Twitch, None, Some(&id))
            {
                self.twitch_sender_pool
                    .release_channel(&sender.id, &entry.channel.channel_slug)
                    .await;
            }
            entry.adapter.disconnect().await;
        }

        // 2. Identify newly requested channels not yet active, preserving priority order
        //    from `active_ids` (active tab first).
        let missing_ids: Vec<String> = {
            let active = self.watched_active.lock().await;
            let mut seen_missing = HashSet::new();
            active_ids
                .iter()
                .filter(|id| !active.contains_key(*id) && seen_missing.insert((*id).clone()))
                .cloned()
                .collect()
        };

        let mut newly_activated = Vec::new();

        for wid in missing_ids {
            let Some(channel) = self.watched_store.find_by_id(&wid)? else {
                continue;
            };

            let sender_account =
                self.resolve_sender_account(channel.platform, None, Some(&channel.id))?;
            let adapter = self.spawn_adapter(
                channel.platform,
                &channel.id,
                &channel.channel_slug,
                sender_account.as_ref(),
            )?;

            if channel.platform == Platform::Twitch
                && let Some(acc) = &sender_account
            {
                let _ = self
                    .twitch_sender_pool
                    .retain_channel(&acc.id, &channel.channel_slug)
                    .await;
            }

            self.watched_active.lock().await.insert(
                channel.id.clone(),
                ActiveWatchedEntry {
                    channel: channel.clone(),
                    adapter,
                },
            );
            newly_activated.push(channel.id);

            if self.preload_history && channel.platform == Platform::Twitch {
                let history_client = self.twitch_history.clone();
                let slug = channel.channel_slug.clone();
                let event_tx = self.internal_tx.clone();
                let sem = Arc::clone(&self.activation_sem);
                tokio::spawn(async move {
                    // Throttle ONLY async HTTP history preloads via `activation_sem` so live IRC
                    // readers connect immediately without blocking behind HTTP timeouts.
                    let Ok(_permit) = sem.acquire_owned().await else {
                        return;
                    };
                    let query = TwitchHistoryQuery {
                        channel: slug.clone(),
                        limit: WATCHED_BUFFER_CAPACITY,
                        ..TwitchHistoryQuery::default()
                    };
                    match history_client.fetch(&query).await {
                        Ok(msgs) if !msgs.is_empty() => {
                            let _ = event_tx.send(PlatformRuntimeEvent::ChatBatch(msgs)).await;
                        }
                        Ok(_) => {}
                        Err(err) => {
                            debug!(channel = %slug, error = %err, "recent history preload skipped");
                        }
                    }
                });
            }
        }

        if !newly_activated.is_empty() || removed_count > 0 {
            let total_active = self.watched_active.lock().await.len();
            info!(
                active = total_active,
                added = newly_activated.len(),
                removed = removed_count,
                "synchronized active watched channels"
            );
        }
        Ok(newly_activated)
    }

    pub async fn active_watched_channel_ids(&self) -> Vec<String> {
        self.watched_active.lock().await.keys().cloned().collect()
    }

    pub async fn connection_state(&self, owner_id: &str) -> Option<PlatformConnectionState> {
        self.connection_states.read().await.get(owner_id).cloned()
    }

    // ============================================================
    // Per-pane -> per-watched-channel -> platform-default sender routing
    // ============================================================

    pub fn resolve_sender_account(
        &self,
        platform: Platform,
        pane_account_id: Option<&str>,
        watched_channel_id: Option<&str>,
    ) -> Result<Option<Account>, NetError> {
        // 1. Per-pane override
        if let Some(pid) = pane_account_id.filter(|s| !s.is_empty()) {
            let found = self.accounts.find_by_id(pid)?;
            match found {
                Some(acc) if acc.platform == platform => return Ok(Some(acc)),
                _ => {
                    return Err(NetError::AuthRequired(format!(
                        "pane account '{pid}' not found for platform {platform}"
                    )));
                }
            }
        }

        // 2. Per-watched-channel override
        if let Some(wid) = watched_channel_id.filter(|s| !s.is_empty())
            && let Some(watched) = self.watched_store.find_by_id(wid)?
            && let Some(watched_acc_id) = watched.account_id.as_deref().filter(|s| !s.is_empty())
            && let Some(acc) = self.accounts.find_by_id(watched_acc_id)?
            && acc.platform == platform
        {
            return Ok(Some(acc));
        }

        // 3. Platform default active account (None when anonymous)
        Ok(self.accounts.find_by_platform(platform)?)
    }

    /// Sends a message or executes a Twitch slash command using `pane -> watched -> default` routing.
    pub async fn send_message(
        &self,
        platform: Platform,
        channel_slug: &str,
        text: &str,
        reply_to_message_id: Option<&str>,
        pane_account_id: Option<&str>,
        watched_channel_id: Option<&str>,
    ) -> Result<SendChatOutcome, NetError> {
        let sender = self
            .resolve_sender_account(platform, pane_account_id, watched_channel_id)?
            .ok_or_else(|| {
                NetError::AuthRequired(format!(
                    "sign in to {} before sending messages",
                    platform.display_name()
                ))
            })?;

        match platform {
            Platform::Twitch => {
                let norm_channel = Platform::Twitch.normalize_channel_id(channel_slug);
                let trimmed = text.trim();
                // Handle `/me` directly as an IRC CTCP ACTION even without a Helix client ID.
                if let Some(after_me) = trimmed
                    .strip_prefix("/me")
                    .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
                {
                    let action_text = after_me.trim();
                    if action_text.is_empty() {
                        return Err(NetError::InvalidArgument(
                            "Usage: /me <message>".to_string(),
                        ));
                    }
                    let outcome = self
                        .twitch_sender_pool
                        .send_message(
                            &sender.id,
                            &norm_channel,
                            action_text,
                            reply_to_message_id,
                            true,
                        )
                        .await?;
                    return Ok(SendChatOutcome::TwitchSent(outcome));
                }

                // Dispatch recognized Helix slash commands via Helix ONLY — never fall through
                // to IRC PRIVMSG when `twitch_client_id` is missing!
                if TwitchCommandDispatcher::is_helix_slash_command(trimmed) {
                    let client_id = self.current_twitch_client_id().ok_or_else(|| {
                        NetError::OAuth(
                            "Twitch client ID is required for slash commands (set TWIRCHAT_TWITCH_CLIENT_ID)".to_string(),
                        )
                    })?;
                    let access_token = self.resolve_valid_twitch_token(&sender.id, false).await?;
                    let creds = TwitchHelixCredentials {
                        access_token,
                        client_id,
                        user_id: sender.platform_user_id.clone(),
                    };
                    let broadcaster_id = self
                        .twitch_helix
                        .resolve_user_id(&creds, &norm_channel)
                        .await?;
                    return match self
                        .twitch_commands
                        .execute(&creds, &broadcaster_id, trimmed)
                        .await?
                    {
                        CommandExecutionResult::Handled { feedback } => {
                            Ok(SendChatOutcome::TwitchCommandHandled(feedback))
                        }
                        CommandExecutionResult::PassThrough {
                            text: pass_text,
                            is_action,
                        } => {
                            let outcome = self
                                .twitch_sender_pool
                                .send_message(
                                    &sender.id,
                                    &norm_channel,
                                    &pass_text,
                                    reply_to_message_id,
                                    is_action,
                                )
                                .await?;
                            Ok(SendChatOutcome::TwitchSent(outcome))
                        }
                    };
                }

                let outcome = self
                    .twitch_sender_pool
                    .send_message(&sender.id, &norm_channel, text, reply_to_message_id, false)
                    .await?;
                Ok(SendChatOutcome::TwitchSent(outcome))
            }
            Platform::Kick => {
                let norm_slug = Platform::Kick.normalize_channel_id(channel_slug);
                let broadcaster_id = self
                    .resolve_kick_broadcaster_id(&norm_slug, watched_channel_id)
                    .await?;
                let receipt = self
                    .kick_api
                    .send_message(&sender.id, broadcaster_id, text, reply_to_message_id)
                    .await?;
                Ok(SendChatOutcome::KickSent {
                    message_id: receipt.message_id,
                })
            }
            Platform::YouTube => {
                let handle = self
                    .find_youtube_action_handle(channel_slug, watched_channel_id)
                    .await?;
                let msg_id = handle.send_message(&sender.id, text).await?;
                Ok(SendChatOutcome::YouTubeSent { message_id: msg_id })
            }
            Platform::VkPlay => {
                let active = self.watched_active.lock().await;
                if let Some(wid) = watched_channel_id
                    && let Some(ActiveWatchedEntry {
                        adapter: ActiveAdapter::VkPlay(vk),
                        ..
                    }) = active.get(wid)
                {
                    vk.send_message(&sender.id, text).await?;
                    return Ok(SendChatOutcome::VkPlaySent);
                }
                drop(active);

                let home = self.home_adapters.lock().await;
                if let Some((_, ActiveAdapter::VkPlay(vk))) = home.get(&Platform::VkPlay) {
                    vk.send_message(&sender.id, text).await?;
                    return Ok(SendChatOutcome::VkPlaySent);
                }
                Err(NetError::NotFound(
                    "no active VK Play Live chat session for sending".to_string(),
                ))
            }
            Platform::Plugin => Err(NetError::NotFound(
                "plugin channels are sent through PluginHost".to_string(),
            )),
        }
    }

    /// Executes a moderation action (delete, timeout, ban) on Twitch or Kick.
    #[allow(clippy::too_many_arguments)]
    pub async fn moderate(
        &self,
        platform: Platform,
        channel_slug: &str,
        action: ModerationAction,
        target_user_id: Option<&str>,
        message_id: Option<&str>,
        duration_seconds: Option<u32>,
        reason: Option<&str>,
        pane_account_id: Option<&str>,
        watched_channel_id: Option<&str>,
    ) -> Result<(), NetError> {
        let sender = self
            .resolve_sender_account(platform, pane_account_id, watched_channel_id)?
            .ok_or_else(|| {
                NetError::AuthRequired(format!(
                    "sign in to {} before moderating",
                    platform.display_name()
                ))
            })?;

        match platform {
            Platform::Twitch => {
                let client_id = self
                    .current_twitch_client_id()
                    .ok_or_else(|| NetError::OAuth("missing Twitch client_id".to_string()))?;
                let access_token = self.resolve_valid_twitch_token(&sender.id, false).await?;
                let creds = TwitchHelixCredentials {
                    access_token,
                    client_id,
                    user_id: sender.platform_user_id,
                };
                let broadcaster_id = self
                    .twitch_helix
                    .resolve_user_id(&creds, channel_slug)
                    .await?;
                match action {
                    ModerationAction::DeleteMessage => {
                        let mid = message_id.ok_or_else(|| {
                            NetError::InvalidArgument("message_id required for delete".to_string())
                        })?;
                        self.twitch_helix
                            .delete_message(&creds, &broadcaster_id, mid)
                            .await
                    }
                    ModerationAction::Timeout => {
                        let uid = target_user_id.ok_or_else(|| {
                            NetError::InvalidArgument(
                                "target_user_id required for timeout".to_string(),
                            )
                        })?;
                        self.twitch_helix
                            .timeout_user(
                                &creds,
                                &broadcaster_id,
                                uid,
                                duration_seconds.unwrap_or(600),
                                reason,
                            )
                            .await
                    }
                    ModerationAction::Ban => {
                        let uid = target_user_id.ok_or_else(|| {
                            NetError::InvalidArgument("target_user_id required for ban".to_string())
                        })?;
                        self.twitch_helix
                            .ban_user(&creds, &broadcaster_id, uid, reason)
                            .await
                    }
                }
            }
            Platform::Kick => {
                let norm_slug = Platform::Kick.normalize_channel_id(channel_slug);
                let broadcaster_id = self
                    .resolve_kick_broadcaster_id(&norm_slug, watched_channel_id)
                    .await?;
                match action {
                    ModerationAction::DeleteMessage => {
                        let mid = message_id.ok_or_else(|| {
                            NetError::InvalidArgument("message_id required for delete".to_string())
                        })?;
                        self.kick_api.delete_message(&sender.id, mid).await
                    }
                    ModerationAction::Timeout => {
                        let uid: u64 =
                            target_user_id.and_then(|s| s.parse().ok()).ok_or_else(|| {
                                NetError::InvalidArgument(
                                    "numeric target_user_id required for Kick timeout".to_string(),
                                )
                            })?;
                        let mins = duration_seconds.unwrap_or(600).div_ceil(60).max(1);
                        self.kick_api
                            .ban_or_timeout_user(
                                &sender.id,
                                broadcaster_id,
                                uid,
                                Some(mins),
                                reason,
                            )
                            .await
                    }
                    ModerationAction::Ban => {
                        let uid: u64 =
                            target_user_id.and_then(|s| s.parse().ok()).ok_or_else(|| {
                                NetError::InvalidArgument(
                                    "numeric target_user_id required for Kick ban".to_string(),
                                )
                            })?;
                        self.kick_api
                            .ban_or_timeout_user(&sender.id, broadcaster_id, uid, None, reason)
                            .await
                    }
                }
            }
            Platform::YouTube => {
                let handle = self
                    .find_youtube_action_handle(channel_slug, watched_channel_id)
                    .await?;
                match action {
                    ModerationAction::DeleteMessage => {
                        let mid = message_id.ok_or_else(|| {
                            NetError::InvalidArgument("message_id required for delete".to_string())
                        })?;
                        handle.delete_message(&sender.id, mid).await
                    }
                    ModerationAction::Timeout => {
                        let uid = target_user_id.ok_or_else(|| {
                            NetError::InvalidArgument(
                                "target_user_id required for YouTube timeout".to_string(),
                            )
                        })?;
                        handle
                            .ban_user(&sender.id, uid, Some(duration_seconds.unwrap_or(600)))
                            .await?;
                        Ok(())
                    }
                    ModerationAction::Ban => {
                        let uid = target_user_id.ok_or_else(|| {
                            NetError::InvalidArgument(
                                "target_user_id required for YouTube ban".to_string(),
                            )
                        })?;
                        handle.ban_user(&sender.id, uid, None).await?;
                        Ok(())
                    }
                }
            }
            _ => Err(NetError::InvalidArgument(format!(
                "moderation is not supported on {platform}"
            ))),
        }
    }

    async fn find_youtube_action_handle(
        &self,
        channel_slug: &str,
        watched_channel_id: Option<&str>,
    ) -> Result<YouTubeActionHandle, NetError> {
        let norm_slug = Platform::YouTube.normalize_channel_slug(channel_slug);
        {
            let active = self.watched_active.lock().await;
            if let Some(wid) = watched_channel_id
                && let Some(ActiveWatchedEntry {
                    adapter: ActiveAdapter::YouTube(yt),
                    ..
                }) = active.get(wid)
            {
                return Ok(yt.action_handle());
            }
            if !norm_slug.is_empty() {
                for entry in active.values() {
                    if let ActiveAdapter::YouTube(yt) = &entry.adapter
                        && Platform::YouTube.normalize_channel_slug(&entry.channel.channel_slug)
                            == norm_slug
                    {
                        return Ok(yt.action_handle());
                    }
                }
            }
        }

        let home = self.home_adapters.lock().await;
        if let Some((_, ActiveAdapter::YouTube(yt))) = home.get(&Platform::YouTube) {
            return Ok(yt.action_handle());
        }
        Err(NetError::NotFound(
            "no active YouTube chat session for sending".to_string(),
        ))
    }

    pub async fn shutdown(mut self) {
        self.status_poller.lock().await.stop().await;
        let home_list: Vec<ActiveAdapter> = self
            .home_adapters
            .lock()
            .await
            .drain()
            .map(|(_, (_, a))| a)
            .collect();
        for adapter in home_list {
            adapter.disconnect().await;
        }
        let watched_list: Vec<ActiveAdapter> = self
            .watched_active
            .lock()
            .await
            .drain()
            .map(|(_, e)| e.adapter)
            .collect();
        for adapter in watched_list {
            adapter.disconnect().await;
        }
        self.twitch_reader_pool.shutdown_all().await;
        self.twitch_sender_pool.shutdown_all().await;
        let _ = self.pump_shutdown.send(true);
        if let Some(task) = self.pump_task.take() {
            let _ = task.await;
        }
    }

    pub async fn resolve_kick_broadcaster_id(
        &self,
        slug: &str,
        watched_channel_id: Option<&str>,
    ) -> Result<u64, NetError> {
        let norm_slug = Platform::Kick.normalize_channel_id(slug);
        if let Some(wid) = watched_channel_id {
            let active = self.watched_active.lock().await;
            if let Some(ActiveWatchedEntry {
                adapter: ActiveAdapter::Kick(ka),
                ..
            }) = active.get(wid)
                && let Some(bid) = ka.broadcaster_user_id().await
            {
                return Ok(bid);
            }
        }
        {
            let active = self.watched_active.lock().await;
            for entry in active.values() {
                if entry.channel.platform == Platform::Kick
                    && Platform::Kick.normalize_channel_id(&entry.channel.channel_slug) == norm_slug
                    && let ActiveAdapter::Kick(ka) = &entry.adapter
                    && let Some(bid) = ka.broadcaster_user_id().await
                {
                    return Ok(bid);
                }
            }
        }
        {
            let home = self.home_adapters.lock().await;
            if let Some((home_slug, ActiveAdapter::Kick(ka))) = home.get(&Platform::Kick)
                && Platform::Kick.normalize_channel_id(home_slug) == norm_slug
                && let Some(bid) = ka.broadcaster_user_id().await
            {
                return Ok(bid);
            }
        }
        let resolved = self.kick_resolver.resolve(&norm_slug).await?;
        Ok(resolved.broadcaster_user_id)
    }

    fn spawn_adapter(
        &self,
        platform: Platform,
        owner_id: &str,
        channel_slug: &str,
        account: Option<&Account>,
    ) -> Result<ActiveAdapter, NetError> {
        match platform {
            Platform::Twitch => {
                let auth = account.and_then(|acc| {
                    self.accounts
                        .get_tokens(&acc.id)
                        .ok()
                        .flatten()
                        .map(|tok| TwitchIrcAuth {
                            account_id: Some(acc.id.clone()),
                            login: acc.username.clone(),
                            access_token: tok.access_token,
                        })
                });
                let sub = self.twitch_reader_pool.subscribe(
                    owner_id.to_string(),
                    channel_slug.to_string(),
                    auth,
                );
                Ok(ActiveAdapter::Twitch(sub))
            }
            Platform::Kick => {
                let adapter = KickAdapter::spawn(
                    KickAdapterConfig {
                        owner_id: owner_id.to_string(),
                        channel_slug: channel_slug.to_string(),
                        realtime_url: self.config.endpoints.kick_realtime_url.clone(),
                        authenticated: account.is_some(),
                    },
                    self.kick_resolver.clone(),
                    self.internal_tx.clone(),
                );
                Ok(ActiveAdapter::Kick(adapter))
            }
            Platform::YouTube => {
                let adapter = YouTubeAdapter::spawn(
                    YouTubeAdapterConfig::new(
                        owner_id.to_string(),
                        channel_slug.to_string(),
                        account.map(|a| a.id.clone()),
                    ),
                    self.accounts.clone(),
                    self.youtube_auth.clone(),
                    self.backend.clone(),
                    self.internal_tx.clone(),
                )?;
                Ok(ActiveAdapter::YouTube(adapter))
            }
            Platform::VkPlay => {
                let adapter = VkPlayAdapter::spawn(
                    VkPlayAdapterConfig::new(
                        owner_id.to_string(),
                        channel_slug.to_string(),
                        account.map(|a| a.id.clone()),
                    ),
                    self.accounts.clone(),
                    self.internal_tx.clone(),
                )?;
                Ok(ActiveAdapter::VkPlay(adapter))
            }
            Platform::Plugin => Err(NetError::NotFound(
                "plugin transports are managed by PluginHost".to_string(),
            )),
        }
    }
}

impl Drop for PlatformCoordinator {
    fn drop(&mut self) {
        let _ = self.pump_shutdown.send(true);
        if let Ok(home) = self.home_adapters.try_lock() {
            for (_, adapter) in home.values() {
                adapter.stop_now();
            }
        }
        if let Ok(watched) = self.watched_active.try_lock() {
            for entry in watched.values() {
                entry.adapter.stop_now();
            }
        }
        self.twitch_reader_pool.stop_all_now();
    }
}

async fn run_event_pump(
    mut rx: mpsc::Receiver<PlatformRuntimeEvent>,
    broadcast_tx: broadcast::Sender<PlatformRuntimeEvent>,
    connection_states: Arc<RwLock<HashMap<String, PlatformConnectionState>>>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            event = rx.recv() => {
                let Some(ev) = event else {
                    break;
                };
                if let PlatformRuntimeEvent::ConnectionState { owner_id, state, .. } = &ev {
                    connection_states
                        .write()
                        .await
                        .insert(owner_id.clone(), state.clone());
                }
                let _ = broadcast_tx.send(ev);
            }
        }
    }
}
