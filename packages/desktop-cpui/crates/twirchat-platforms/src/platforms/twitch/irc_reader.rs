use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::{Error as WsError, Message as WsMessage};
use tracing::{debug, info, warn};

use super::normalize::{
    MembershipBatcher, apply_roomstate, build_system_notice, normalize_clearchat,
    normalize_clearmsg, normalize_privmsg, normalize_usernotice,
};
use super::sender_pool::extract_irc_auth_failure;
use super::tags::{TwitchBadgeCatalog, parse_irc_line};
use crate::model::{
    ConnectionMode, NoticeKind, Platform, PlatformConnectionState, PlatformStatus, RoomState,
};
use crate::net::auth::TwitchAuth;
use crate::net::error::NetError;
use crate::net::http::{now_unix_ms, now_unix_secs};
use crate::platforms::events::PlatformRuntimeEvent;
use crate::store::AccountStore;

const MEMBERSHIP_WINDOW: Duration = Duration::from_secs(1);
const MEMBERSHIP_BATCH_SIZE: usize = 20;
const IDLE_PING_INTERVAL: Duration = Duration::from_secs(25);
const PONG_TIMEOUT: Duration = Duration::from_secs(10);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const JOIN_RATE_WINDOW: Duration = Duration::from_secs(10);
const JOIN_RATE_LIMIT: usize = 20;
const INITIAL_RECONNECT_DELAY: Duration = Duration::from_secs(2);
const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(30);
const HEALTHY_UPTIME_FOR_BACKOFF_RESET: Duration = Duration::from_secs(15);
const AUTH_WELCOME_TIMEOUT: Duration = Duration::from_secs(15);
const RECONNECT_JITTER_FRACTION: f64 = 0.25;

pub const DEFAULT_MAX_CHANNELS_PER_SOCKET: usize = 50;
pub const DEFAULT_JOIN_BATCH_SIZE: usize = 10;
pub const DEFAULT_JOIN_BATCH_INTERVAL: Duration = Duration::from_millis(600);

#[derive(Debug, Clone)]
pub struct TwitchIrcAuth {
    pub account_id: Option<String>,
    pub login: String,
    pub access_token: String,
}

#[derive(Debug, Clone)]
pub struct TwitchIrcReaderConfig {
    pub owner_id: String,
    pub channel_slug: String,
    pub ws_url: String,
    pub auth: Option<TwitchIrcAuth>,
    pub request_membership: bool,
    pub reconnect_delay: Duration,
}

#[derive(Debug, Clone)]
pub struct TwitchIrcReaderPoolConfig {
    pub ws_url: String,
    pub request_membership: bool,
    pub max_channels_per_socket: usize,
    pub join_batch_size: usize,
    pub join_batch_interval: Duration,
    pub initial_reconnect_delay: Duration,
    pub max_reconnect_delay: Duration,
    pub connect_timeout: Duration,
    pub write_timeout: Duration,
    pub idle_ping_interval: Duration,
    pub pong_timeout: Duration,
}

impl TwitchIrcReaderPoolConfig {
    pub fn new(ws_url: String) -> Self {
        Self {
            ws_url,
            request_membership: true,
            max_channels_per_socket: DEFAULT_MAX_CHANNELS_PER_SOCKET,
            join_batch_size: DEFAULT_JOIN_BATCH_SIZE,
            join_batch_interval: DEFAULT_JOIN_BATCH_INTERVAL,
            initial_reconnect_delay: INITIAL_RECONNECT_DELAY,
            max_reconnect_delay: MAX_RECONNECT_DELAY,
            connect_timeout: CONNECT_TIMEOUT,
            write_timeout: WRITE_TIMEOUT,
            idle_ping_interval: IDLE_PING_INTERVAL,
            pong_timeout: PONG_TIMEOUT,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum ReaderIdentityKey {
    Anonymous,
    Authenticated {
        account_id: Option<String>,
        login: String,
    },
}

impl ReaderIdentityKey {
    fn from_auth(auth: Option<&TwitchIrcAuth>) -> Self {
        match auth {
            Some(a) => Self::Authenticated {
                account_id: a.account_id.clone(),
                login: a.login.to_lowercase(),
            },
            None => Self::Anonymous,
        }
    }
}

enum ShardCommand {
    Subscribe {
        sub_id: u64,
        owner_id: String,
        channel: String,
    },
    Unsubscribe {
        sub_id: u64,
        owner_id: String,
        channel: String,
        close_if_empty: bool,
        ack: Option<oneshot::Sender<()>>,
    },
    ForceReconnect,
}

struct ShardEntry {
    identity: ReaderIdentityKey,
    cmd_tx: mpsc::UnboundedSender<ShardCommand>,
    shutdown_tx: watch::Sender<bool>,
    channels: HashMap<String, Vec<u64>>,
    task: Option<JoinHandle<()>>,
}

struct PoolInner {
    next_shard_id: u64,
    next_sub_id: u64,
    shards: HashMap<u64, ShardEntry>,
}

/// Multiplexed Twitch IRC reader pool that shards up to `max_channels_per_socket` (default 50)
/// distinct channels per WebSocket connection per identity, waits for IRC `001`/`376` welcome
/// before batching `JOIN` commands, and sends `PART` when the last subscriber for a channel leaves.
#[derive(Clone)]
pub struct TwitchIrcReaderPool {
    config: TwitchIrcReaderPoolConfig,
    badges: TwitchBadgeCatalog,
    accounts: Option<AccountStore>,
    twitch_auth: Option<TwitchAuth>,
    event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    show_join_part: Arc<AtomicBool>,
    inner: Arc<StdMutex<PoolInner>>,
}

impl TwitchIrcReaderPool {
    pub fn new(
        config: TwitchIrcReaderPoolConfig,
        badges: TwitchBadgeCatalog,
        accounts: Option<AccountStore>,
        twitch_auth: Option<TwitchAuth>,
        event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    ) -> Self {
        Self {
            config,
            badges,
            accounts,
            twitch_auth,
            event_tx,
            show_join_part: Arc::new(AtomicBool::new(true)),
            inner: Arc::new(StdMutex::new(PoolInner {
                next_shard_id: 1,
                next_sub_id: 1,
                shards: HashMap::new(),
            })),
        }
    }

    pub fn with_show_join_part(mut self, show_join_part: Arc<AtomicBool>) -> Self {
        self.show_join_part = show_join_part;
        self
    }

    pub fn set_show_join_part(&self, enabled: bool) {
        self.show_join_part.store(enabled, Ordering::Relaxed);
    }

    pub fn show_join_part_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.show_join_part)
    }

    pub fn subscribe(
        &self,
        owner_id: String,
        channel_slug: String,
        auth: Option<TwitchIrcAuth>,
    ) -> TwitchIrcSubscription {
        let channel = Platform::Twitch.normalize_channel_id(&channel_slug);
        let identity = ReaderIdentityKey::from_auth(auth.as_ref());
        let max_per_socket = self.config.max_channels_per_socket.max(1);

        let (shard_id, sub_id, cmd_tx) = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            // Prune any shard whose task has unexpectedly terminated so new subscriptions
            // never attach to a dead socket loop.
            inner.shards.retain(|_, shard| {
                !shard.cmd_tx.is_closed()
                    && !shard.task.as_ref().is_some_and(JoinHandle::is_finished)
            });
            let sub_id = inner.next_sub_id;
            inner.next_sub_id = inner.next_sub_id.wrapping_add(1).max(1);

            // 1. Prefer an existing shard for this identity that ALREADY tracks this channel
            //    (e.g. Home + watched tab for the same channel share one socket and one JOIN).
            let existing_with_channel = inner
                .shards
                .iter()
                .find(|(_, shard)| {
                    shard.identity == identity && shard.channels.contains_key(&channel)
                })
                .map(|(&id, _)| id);

            // 2. Otherwise pick an existing shard for this identity with spare capacity.
            let target_shard_id = existing_with_channel.or_else(|| {
                inner
                    .shards
                    .iter()
                    .filter(|(_, shard)| {
                        shard.identity == identity && shard.channels.len() < max_per_socket
                    })
                    .min_by_key(|(_, shard)| shard.channels.len())
                    .map(|(&id, _)| id)
            });

            if let Some(shard_id) = target_shard_id
                && let Some(shard) = inner.shards.get_mut(&shard_id)
            {
                shard
                    .channels
                    .entry(channel.clone())
                    .or_default()
                    .push(sub_id);
                (shard_id, sub_id, shard.cmd_tx.clone())
            } else {
                let shard_id = inner.next_shard_id;
                inner.next_shard_id = inner.next_shard_id.wrapping_add(1).max(1);

                let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
                let (shutdown_tx, shutdown_rx) = watch::channel(false);

                let task = tokio::spawn(run_pooled_irc_socket(
                    shard_id,
                    self.config.clone(),
                    auth,
                    self.badges.clone(),
                    self.accounts.clone(),
                    self.twitch_auth.clone(),
                    self.event_tx.clone(),
                    Arc::clone(&self.show_join_part),
                    cmd_rx,
                    shutdown_rx,
                ));

                let mut channels = HashMap::new();
                channels.insert(channel.clone(), vec![sub_id]);
                inner.shards.insert(
                    shard_id,
                    ShardEntry {
                        identity,
                        cmd_tx: cmd_tx.clone(),
                        shutdown_tx,
                        channels,
                        task: Some(task),
                    },
                );
                (shard_id, sub_id, cmd_tx)
            }
        };

        let _ = cmd_tx.send(ShardCommand::Subscribe {
            sub_id,
            owner_id: owner_id.clone(),
            channel: channel.clone(),
        });

        TwitchIrcSubscription {
            inner: Arc::clone(&self.inner),
            shard_id,
            sub_id,
            owner_id,
            channel,
            cmd_tx,
            released: AtomicBool::new(false),
        }
    }

    pub fn active_socket_count(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .shards
            .len()
    }

    pub fn subscribed_channel_count(&self) -> usize {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner.shards.values().map(|s| s.channels.len()).sum()
    }

    /// Forces an immediate WebSocket reconnect on every live shard tracking `channel_slug`,
    /// resetting reconnect backoff and anonymous fallback state.
    pub fn force_reconnect_channel(&self, channel_slug: &str) -> bool {
        let channel = Platform::Twitch.normalize_channel_id(channel_slug);
        let senders: Vec<mpsc::UnboundedSender<ShardCommand>> = {
            let inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner
                .shards
                .values()
                .filter(|shard| {
                    shard.channels.contains_key(&channel)
                        && !shard.cmd_tx.is_closed()
                        && !shard.task.as_ref().is_some_and(JoinHandle::is_finished)
                })
                .map(|shard| shard.cmd_tx.clone())
                .collect()
        };
        let mut signaled = false;
        for tx in senders {
            if tx.send(ShardCommand::ForceReconnect).is_ok() {
                signaled = true;
            }
        }
        signaled
    }

    pub fn stop_all_now(&self) {
        let shards: Vec<ShardEntry> = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.shards.drain().map(|(_, s)| s).collect()
        };
        for shard in shards {
            let _ = shard.shutdown_tx.send(true);
        }
    }

    pub async fn shutdown_all(&self) {
        let shards: Vec<ShardEntry> = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner.shards.drain().map(|(_, s)| s).collect()
        };
        for shard in shards {
            let _ = shard.shutdown_tx.send(true);
            if let Some(task) = shard.task {
                let _ = task.await;
            }
        }
    }
}

/// Handle representing a single channel subscription on a `TwitchIrcReaderPool`.
pub struct TwitchIrcSubscription {
    inner: Arc<StdMutex<PoolInner>>,
    shard_id: u64,
    sub_id: u64,
    owner_id: String,
    channel: String,
    cmd_tx: mpsc::UnboundedSender<ShardCommand>,
    released: AtomicBool,
}

impl TwitchIrcSubscription {
    fn detach_from_pool(&self) -> (bool, Option<watch::Sender<bool>>, Option<JoinHandle<()>>) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut became_empty = false;
        if let Some(shard) = inner.shards.get_mut(&self.shard_id) {
            if let Some(subs) = shard.channels.get_mut(&self.channel) {
                subs.retain(|&id| id != self.sub_id);
                if subs.is_empty() {
                    shard.channels.remove(&self.channel);
                }
            }
            became_empty = shard.channels.is_empty();
        }
        let (shutdown_tx, task) = if became_empty {
            match inner.shards.remove(&self.shard_id) {
                Some(mut s) => (Some(s.shutdown_tx), s.task.take()),
                None => (None, None),
            }
        } else {
            (None, None)
        };
        (became_empty, shutdown_tx, task)
    }

    pub fn stop_now(&self) {
        if self.released.swap(true, Ordering::SeqCst) {
            return;
        }
        let (close_if_empty, _shutdown_tx, _task) = self.detach_from_pool();
        let _ = self.cmd_tx.send(ShardCommand::Unsubscribe {
            sub_id: self.sub_id,
            owner_id: self.owner_id.clone(),
            channel: self.channel.clone(),
            close_if_empty,
            ack: None,
        });
    }

    pub async fn disconnect(self) {
        if self.released.swap(true, Ordering::SeqCst) {
            return;
        }
        let (close_if_empty, _shutdown_tx, task) = self.detach_from_pool();
        let (ack_tx, ack_rx) = oneshot::channel();
        let send_ok = self
            .cmd_tx
            .send(ShardCommand::Unsubscribe {
                sub_id: self.sub_id,
                owner_id: self.owner_id.clone(),
                channel: self.channel.clone(),
                close_if_empty,
                ack: Some(ack_tx),
            })
            .is_ok();
        if send_ok {
            let _ = tokio::time::timeout(Duration::from_secs(3), ack_rx).await;
        }
        if let Some(task) = task {
            let _ = tokio::time::timeout(Duration::from_secs(3), task).await;
        }
    }
}

impl Drop for TwitchIrcSubscription {
    fn drop(&mut self) {
        self.stop_now();
    }
}

/// Single-channel Twitch IRC reader wrapper backed by `TwitchIrcReaderPool`.
pub struct TwitchIrcReader {
    subscription: TwitchIrcSubscription,
}

impl TwitchIrcReader {
    pub fn spawn(
        config: TwitchIrcReaderConfig,
        badges: TwitchBadgeCatalog,
        event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    ) -> Self {
        Self::spawn_with_auth(config, badges, None, None, event_tx)
    }

    pub fn spawn_with_auth(
        config: TwitchIrcReaderConfig,
        badges: TwitchBadgeCatalog,
        accounts: Option<AccountStore>,
        twitch_auth: Option<TwitchAuth>,
        event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    ) -> Self {
        let initial_delay = if config.reconnect_delay.is_zero() {
            INITIAL_RECONNECT_DELAY
        } else {
            config.reconnect_delay
        };
        let pool_config = TwitchIrcReaderPoolConfig {
            ws_url: config.ws_url,
            request_membership: config.request_membership,
            max_channels_per_socket: 1,
            join_batch_size: 1,
            join_batch_interval: Duration::ZERO,
            initial_reconnect_delay: initial_delay,
            max_reconnect_delay: initial_delay.max(MAX_RECONNECT_DELAY),
            connect_timeout: CONNECT_TIMEOUT,
            write_timeout: WRITE_TIMEOUT,
            idle_ping_interval: IDLE_PING_INTERVAL,
            pong_timeout: PONG_TIMEOUT,
        };
        let pool = TwitchIrcReaderPool::new(pool_config, badges, accounts, twitch_auth, event_tx);
        let subscription = pool.subscribe(config.owner_id, config.channel_slug, config.auth);
        Self { subscription }
    }

    pub async fn disconnect(self) {
        self.subscription.disconnect().await;
    }

    pub fn stop_now(&self) {
        self.subscription.stop_now();
    }
}

struct ChannelMembershipBatcher {
    batcher: MembershipBatcher,
    join_deadline: Option<Instant>,
    part_deadline: Option<Instant>,
}

impl ChannelMembershipBatcher {
    fn new() -> Self {
        Self {
            batcher: MembershipBatcher::new(MEMBERSHIP_WINDOW, MEMBERSHIP_BATCH_SIZE),
            join_deadline: None,
            part_deadline: None,
        }
    }

    fn push_join(
        &mut self,
        channel: &str,
        username: String,
        now: Instant,
    ) -> Option<crate::model::NormalizedChatMessage> {
        if self.join_deadline.is_none() {
            self.join_deadline = Some(now + MEMBERSHIP_WINDOW);
        }
        let out = self.batcher.push_join(channel, username, now);
        if out.is_some() {
            self.join_deadline = None;
        }
        out
    }

    fn push_part(
        &mut self,
        channel: &str,
        username: String,
        now: Instant,
    ) -> Option<crate::model::NormalizedChatMessage> {
        if self.part_deadline.is_none() {
            self.part_deadline = Some(now + MEMBERSHIP_WINDOW);
        }
        let out = self.batcher.push_part(channel, username, now);
        if out.is_some() {
            self.part_deadline = None;
        }
        out
    }

    fn flush_expired(
        &mut self,
        channel: &str,
        now: Instant,
    ) -> Vec<crate::model::NormalizedChatMessage> {
        let out = self.batcher.flush_expired(channel, now);
        if self.join_deadline.is_some_and(|d| now >= d) {
            self.join_deadline = None;
        }
        if self.part_deadline.is_some_and(|d| now >= d) {
            self.part_deadline = None;
        }
        out
    }

    fn next_deadline(&self) -> Option<Instant> {
        match (self.join_deadline, self.part_deadline) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }
    }

    fn is_empty(&self) -> bool {
        self.join_deadline.is_none() && self.part_deadline.is_none()
    }
}

struct ShardLocalState {
    channel_subs: HashMap<String, Vec<(u64, String)>>,
    channel_order: VecDeque<String>,
    pending_joins: VecDeque<String>,
    pending_join_set: HashSet<String>,
    joined_channels: HashSet<String>,
    room_states: HashMap<String, RoomState>,
    membership_batchers: HashMap<String, ChannelMembershipBatcher>,
}

impl ShardLocalState {
    fn new() -> Self {
        Self {
            channel_subs: HashMap::new(),
            channel_order: VecDeque::new(),
            pending_joins: VecDeque::new(),
            pending_join_set: HashSet::new(),
            joined_channels: HashSet::new(),
            room_states: HashMap::new(),
            membership_batchers: HashMap::new(),
        }
    }

    fn add_subscription(&mut self, sub_id: u64, owner_id: String, channel: String) -> bool {
        let is_new_channel = !self.channel_subs.contains_key(&channel);
        self.channel_subs
            .entry(channel.clone())
            .or_default()
            .push((sub_id, owner_id));
        if is_new_channel {
            self.channel_order.push_back(channel.clone());
            if !self.joined_channels.contains(&channel)
                && self.pending_join_set.insert(channel.clone())
            {
                self.pending_joins.push_back(channel);
            }
        }
        is_new_channel
    }

    /// Removes `(sub_id, channel)`. Returns `true` if the channel was actively joined and now has
    /// zero remaining subscribers (caller should send `PART`).
    fn remove_subscription(&mut self, sub_id: u64, channel: &str) -> bool {
        let mut last_for_channel = false;
        if let Some(subs) = self.channel_subs.get_mut(channel) {
            subs.retain(|(id, _)| *id != sub_id);
            if subs.is_empty() {
                last_for_channel = true;
            }
        }
        if last_for_channel {
            self.channel_subs.remove(channel);
            self.channel_order.retain(|ch| ch != channel);
            self.pending_join_set.remove(channel);
            self.pending_joins.retain(|ch| ch != channel);
            self.room_states.remove(channel);
            self.membership_batchers.remove(channel);
            return self.joined_channels.remove(channel);
        }
        false
    }

    fn reset_for_reconnect(&mut self) {
        self.joined_channels.clear();
        self.pending_joins.clear();
        self.pending_join_set.clear();
        self.room_states.clear();
        self.membership_batchers.clear();
        for ch in &self.channel_order {
            if self.channel_subs.contains_key(ch) && self.pending_join_set.insert(ch.clone()) {
                self.pending_joins.push_back(ch.clone());
            }
        }
    }

    fn requeue_channel(&mut self, channel: &str) {
        self.joined_channels.remove(channel);
        self.room_states.remove(channel);
        if self.channel_subs.contains_key(channel)
            && self.pending_join_set.insert(channel.to_string())
        {
            self.pending_joins.push_back(channel.to_string());
        }
    }

    fn pop_join_batch(&mut self, max_batch: usize) -> Vec<String> {
        let mut batch = Vec::with_capacity(max_batch.min(self.pending_joins.len()));
        while batch.len() < max_batch {
            let Some(ch) = self.pending_joins.pop_front() else {
                break;
            };
            self.pending_join_set.remove(&ch);
            if self.channel_subs.contains_key(&ch) && !self.joined_channels.contains(&ch) {
                batch.push(ch);
            }
        }
        batch
    }

    fn all_subscribers(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for (channel, subs) in &self.channel_subs {
            for (_, owner_id) in subs {
                out.push((owner_id.clone(), channel.clone()));
            }
        }
        out
    }

    fn owners_for_channel(&self, channel: &str) -> Vec<String> {
        self.channel_subs
            .get(channel)
            .map(|subs| subs.iter().map(|(_, owner)| owner.clone()).collect())
            .unwrap_or_default()
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_pooled_irc_socket(
    shard_id: u64,
    config: TwitchIrcReaderPoolConfig,
    auth: Option<TwitchIrcAuth>,
    badges: TwitchBadgeCatalog,
    accounts: Option<AccountStore>,
    twitch_auth: Option<TwitchAuth>,
    event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    show_join_part: Arc<AtomicBool>,
    mut cmd_rx: mpsc::UnboundedReceiver<ShardCommand>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let initial_delay = if config.initial_reconnect_delay.is_zero() {
        INITIAL_RECONNECT_DELAY
    } else {
        config.initial_reconnect_delay
    };
    let max_delay = config.max_reconnect_delay.max(initial_delay);
    let join_batch_size = config.join_batch_size.max(1);
    let join_batch_interval = config.join_batch_interval;
    let connect_timeout = if config.connect_timeout.is_zero() {
        CONNECT_TIMEOUT
    } else {
        config.connect_timeout
    };
    let write_timeout = if config.write_timeout.is_zero() {
        WRITE_TIMEOUT
    } else {
        config.write_timeout
    };
    let idle_ping_interval = config.idle_ping_interval;
    let pong_timeout = if config.pong_timeout.is_zero() {
        PONG_TIMEOUT
    } else {
        config.pong_timeout
    };

    let mut state = ShardLocalState::new();
    let mut mode = if auth.is_some() {
        ConnectionMode::Authenticated
    } else {
        ConnectionMode::Anonymous
    };
    let mut backoff = initial_delay;
    let mut force_refresh_next = false;
    let mut auth_retried = false;
    let mut fallback_anonymous = false;
    let mut recent_join_times: VecDeque<Instant> = VecDeque::new();

    loop {
        // Drain any pending commands queued before connecting.
        match drain_offline_commands(&mut cmd_rx, &mut state, &event_tx, mode).await {
            OfflineCommandOutcome::Exit => break,
            OfflineCommandOutcome::ForceReconnect => {
                fallback_anonymous = false;
                auth_retried = false;
                backoff = initial_delay;
            }
            OfflineCommandOutcome::Continue => {}
        }
        if *shutdown_rx.borrow() {
            break;
        }
        if state.channel_subs.is_empty() {
            // Wait briefly for initial subscribe command or exit if channel closed/shutdown.
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        break;
                    }
                }
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(c) => {
                            match handle_offline_command(c, &mut state, &event_tx, mode).await {
                                OfflineCommandOutcome::Exit => break,
                                OfflineCommandOutcome::ForceReconnect => {
                                    fallback_anonymous = false;
                                    auth_retried = false;
                                    backoff = initial_delay;
                                }
                                OfflineCommandOutcome::Continue => {}
                            }
                        }
                        None => break,
                    }
                }
            }
            if state.channel_subs.is_empty() {
                continue;
            }
        }

        // Resolve fresh token from AccountStore before every connect/reconnect.
        let effective_auth = if fallback_anonymous {
            None
        } else {
            let auth_fut = resolve_reader_auth(
                auth.as_ref(),
                accounts.as_ref(),
                twitch_auth.as_ref(),
                force_refresh_next,
            );
            tokio::pin!(auth_fut);
            let resolution = tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        break;
                    }
                    continue;
                }
                res = &mut auth_fut => res,
            };
            match resolution {
                ReaderAuthResolution::Authenticated { login, token } => Some((login, token)),
                ReaderAuthResolution::AnonymousTemporary => None,
                ReaderAuthResolution::AnonymousPermanent => {
                    if force_refresh_next {
                        fallback_anonymous = true;
                    }
                    None
                }
            }
        };
        mode = if effective_auth.is_some() {
            ConnectionMode::Authenticated
        } else {
            ConnectionMode::Anonymous
        };
        force_refresh_next = false;

        state.reset_for_reconnect();
        for (owner_id, channel) in state.all_subscribers() {
            emit_connection_state(
                &event_tx,
                &owner_id,
                &channel,
                PlatformStatus::Connecting,
                mode,
                None,
            )
            .await;
        }

        let mut reconnect_immediately = false;
        let mut authenticated_at: Option<Instant> = None;
        let mut disconnect_reason: Option<String> = None;

        // Allow immediate exit or force-reconnect while TCP/TLS/WS connect is in flight,
        // and bound the handshake with `connect_timeout` so blackholed sockets cannot hang.
        let connect_result = {
            let connect_fut = tokio::time::timeout(connect_timeout, connect_async(&config.ws_url));
            tokio::pin!(connect_fut);
            let mut result = None;
            let mut exit_shard = false;
            let mut restart_connect = false;
            loop {
                tokio::select! {
                    res = &mut connect_fut => {
                        result = Some(res);
                        break;
                    }
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            exit_shard = true;
                            break;
                        }
                    }
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            Some(c) => {
                                match handle_offline_command(c, &mut state, &event_tx, mode).await {
                                    OfflineCommandOutcome::Exit => {
                                        exit_shard = true;
                                        break;
                                    }
                                    OfflineCommandOutcome::ForceReconnect => {
                                        fallback_anonymous = false;
                                        auth_retried = false;
                                        backoff = initial_delay;
                                        restart_connect = true;
                                        break;
                                    }
                                    OfflineCommandOutcome::Continue => {}
                                }
                            }
                            None => {
                                exit_shard = true;
                                break;
                            }
                        }
                    }
                }
            }
            if exit_shard {
                break;
            }
            if restart_connect {
                continue;
            }
            result
        };

        let mut connected_socket = false;

        match connect_result {
            Some(Ok(Ok((ws_stream, _)))) => {
                connected_socket = true;
                info!(
                    shard_id,
                    channels = state.channel_subs.len(),
                    url = %config.ws_url,
                    ?mode,
                    "Twitch IRC reader pool WebSocket connected"
                );
                let (mut writer, mut reader) = ws_stream.split();

                let caps = if config.request_membership {
                    "CAP REQ :twitch.tv/tags twitch.tv/commands twitch.tv/membership\r\n"
                } else {
                    "CAP REQ :twitch.tv/tags twitch.tv/commands\r\n"
                };
                let (pass_line, active_nick) = match &effective_auth {
                    Some((login, token)) => {
                        (format!("PASS oauth:{token}\r\n"), login.to_lowercase())
                    }
                    None => {
                        let suffix: u32 = rand::thread_rng().gen_range(10_000..=99_999);
                        (
                            "PASS SCHMOOPIIE\r\n".to_string(),
                            format!("justinfan{suffix}"),
                        )
                    }
                };
                let nick_line = format!("NICK {active_nick}\r\n");

                // Send CAP/PASS/NICK only — WAIT for IRC 001/376 Welcome before any JOIN!
                let handshake_ok = send_ws_text_with_timeout(&mut writer, caps, write_timeout)
                    .await
                    && send_ws_text_with_timeout(&mut writer, pass_line, write_timeout).await
                    && send_ws_text_with_timeout(&mut writer, nick_line, write_timeout).await;

                if !handshake_ok {
                    warn!(shard_id, "failed sending Twitch IRC handshake");
                    disconnect_reason = Some("IRC handshake write failed".to_string());
                } else {
                    let mut authenticated = false;
                    let auth_deadline = Instant::now() + AUTH_WELCOME_TIMEOUT;
                    let mut last_inbound_at = Instant::now();
                    let mut pong_deadline: Option<Instant> = None;
                    let mut last_join_batch_at: Option<Instant> = None;

                    'conn: loop {
                        let now = Instant::now();
                        prune_join_window(&mut recent_join_times, now);
                        let next_deadline = compute_next_irc_deadline(
                            now,
                            authenticated,
                            auth_deadline,
                            last_inbound_at,
                            idle_ping_interval,
                            pong_deadline,
                            !state.pending_joins.is_empty(),
                            last_join_batch_at,
                            join_batch_interval,
                            &recent_join_times,
                            &state.membership_batchers,
                        );
                        let deadline_sleep = async {
                            match next_deadline {
                                Some(deadline) => {
                                    tokio::time::sleep_until(tokio::time::Instant::from_std(
                                        deadline,
                                    ))
                                    .await;
                                }
                                None => std::future::pending::<()>().await,
                            }
                        };

                        tokio::select! {
                            changed = shutdown_rx.changed() => {
                                if changed.is_err() || *shutdown_rx.borrow() {
                                    if authenticated {
                                        let joined: Vec<String> = state.joined_channels.iter().cloned().collect();
                                        for ch in joined {
                                            if !send_ws_text_with_timeout(
                                                &mut writer,
                                                format!("PART #{ch}\r\n"),
                                                CLOSE_TIMEOUT,
                                            )
                                            .await
                                            {
                                                break;
                                            }
                                        }
                                    }
                                    close_ws_with_timeout(&mut writer, CLOSE_TIMEOUT).await;
                                    emit_all_disconnected(&event_tx, &state, mode).await;
                                    return;
                                }
                            }
                            cmd = cmd_rx.recv() => {
                                match cmd {
                                    Some(ShardCommand::Subscribe { sub_id, owner_id, channel }) => {
                                        let already_joined = state.joined_channels.contains(&channel);
                                        state.add_subscription(sub_id, owner_id.clone(), channel.clone());
                                        if authenticated && already_joined {
                                            emit_connection_state(
                                                &event_tx,
                                                &owner_id,
                                                &channel,
                                                PlatformStatus::Connected,
                                                mode,
                                                None,
                                            ).await;
                                        } else {
                                            emit_connection_state(
                                                &event_tx,
                                                &owner_id,
                                                &channel,
                                                PlatformStatus::Connecting,
                                                mode,
                                                None,
                                            ).await;
                                            let now = Instant::now();
                                            if authenticated
                                                && can_send_join_batch(
                                                    now,
                                                    last_join_batch_at,
                                                    join_batch_interval,
                                                    &mut recent_join_times,
                                                )
                                                && !send_next_join_batch(
                                                    &mut writer,
                                                    &mut state,
                                                    &event_tx,
                                                    mode,
                                                    join_batch_size,
                                                    write_timeout,
                                                    &mut last_join_batch_at,
                                                    &mut recent_join_times,
                                                ).await
                                            {
                                                disconnect_reason = Some("JOIN write failed".to_string());
                                                break 'conn;
                                            }
                                        }
                                    }
                                    Some(ShardCommand::Unsubscribe {
                                        sub_id,
                                        owner_id,
                                        channel,
                                        close_if_empty,
                                        ack,
                                    }) => {
                                        let should_part = state.remove_subscription(sub_id, &channel);
                                        if should_part && authenticated {
                                            let _ = send_ws_text_with_timeout(
                                                &mut writer,
                                                format!("PART #{channel}\r\n"),
                                                CLOSE_TIMEOUT,
                                            )
                                            .await;
                                        }
                                        emit_connection_state(
                                            &event_tx,
                                            &owner_id,
                                            &channel,
                                            PlatformStatus::Disconnected,
                                            mode,
                                            None,
                                        ).await;
                                        if let Some(ack_tx) = ack {
                                            let _ = ack_tx.send(());
                                        }
                                        if close_if_empty && state.channel_subs.is_empty() {
                                            close_ws_with_timeout(&mut writer, CLOSE_TIMEOUT).await;
                                            return;
                                        }
                                    }
                                    Some(ShardCommand::ForceReconnect) => {
                                        info!(shard_id, "Twitch IRC reader forced reconnect requested");
                                        fallback_anonymous = false;
                                        auth_retried = false;
                                        backoff = initial_delay;
                                        reconnect_immediately = true;
                                        close_ws_with_timeout(&mut writer, CLOSE_TIMEOUT).await;
                                        break 'conn;
                                    }
                                    None => {
                                        close_ws_with_timeout(&mut writer, CLOSE_TIMEOUT).await;
                                        emit_all_disconnected(&event_tx, &state, mode).await;
                                        return;
                                    }
                                }
                            }
                            _ = deadline_sleep => {
                                let now = Instant::now();
                                if !authenticated && now >= auth_deadline {
                                    warn!(shard_id, "Twitch IRC reader timed out waiting for 001 welcome");
                                    disconnect_reason = Some("Timed out waiting for Twitch IRC welcome".to_string());
                                    break 'conn;
                                }
                                if pong_deadline.is_some_and(|d| now >= d) {
                                    warn!(shard_id, "Twitch IRC reader PONG timeout; reconnecting");
                                    disconnect_reason = Some("Connection timed out (PONG)".to_string());
                                    break 'conn;
                                }
                                if authenticated
                                    && pong_deadline.is_none()
                                    && !idle_ping_interval.is_zero()
                                    && now >= last_inbound_at + idle_ping_interval
                                {
                                    if !send_ws_text_with_timeout(
                                        &mut writer,
                                        "PING :tmi.twitch.tv\r\n",
                                        write_timeout,
                                    )
                                    .await
                                    {
                                        warn!(shard_id, "Twitch IRC reader failed sending PING; reconnecting");
                                        disconnect_reason = Some("PING write failed".to_string());
                                        break 'conn;
                                    }
                                    pong_deadline = Some(Instant::now() + pong_timeout);
                                }
                                if authenticated
                                    && !state.pending_joins.is_empty()
                                    && can_send_join_batch(
                                        now,
                                        last_join_batch_at,
                                        join_batch_interval,
                                        &mut recent_join_times,
                                    )
                                    && !send_next_join_batch(
                                        &mut writer,
                                        &mut state,
                                        &event_tx,
                                        mode,
                                        join_batch_size,
                                        write_timeout,
                                        &mut last_join_batch_at,
                                        &mut recent_join_times,
                                    ).await
                                {
                                    disconnect_reason = Some("JOIN write failed".to_string());
                                    break 'conn;
                                }
                                if !show_join_part.load(Ordering::Relaxed) {
                                    state.membership_batchers.clear();
                                } else {
                                    let expired_notices: Vec<crate::model::NormalizedChatMessage> = state
                                        .membership_batchers
                                        .iter_mut()
                                        .flat_map(|(ch, batcher)| batcher.flush_expired(ch, now))
                                        .collect();
                                    state.membership_batchers.retain(|_, b| !b.is_empty());
                                    for notice in expired_notices {
                                        let _ = event_tx
                                            .send(PlatformRuntimeEvent::Notice(Box::new(notice)))
                                            .await;
                                    }
                                }
                            }
                            frame = reader.next() => {
                                match frame {
                                    Some(Ok(WsMessage::Text(payload))) => {
                                        last_inbound_at = Instant::now();
                                        pong_deadline = None;
                                        for raw_line in payload.split("\r\n") {
                                            let trimmed = raw_line.trim_end_matches('\n');
                                            if trimmed.is_empty() {
                                                continue;
                                            }
                                            let Some(parsed) = parse_irc_line(trimmed) else {
                                                continue;
                                            };
                                            match parsed.command.as_str() {
                                                "PING" => {
                                                    let token = parsed
                                                        .params
                                                        .first()
                                                        .map(String::as_str)
                                                        .unwrap_or("tmi.twitch.tv");
                                                    let pong = format!("PONG :{token}\r\n");
                                                    if !send_ws_text_with_timeout(
                                                        &mut writer,
                                                        pong,
                                                        write_timeout,
                                                    )
                                                    .await
                                                    {
                                                        warn!(shard_id, "Twitch IRC reader failed sending PONG; reconnecting");
                                                        disconnect_reason = Some("PONG write failed".to_string());
                                                        break 'conn;
                                                    }
                                                }
                                                "PONG" => {
                                                    pong_deadline = None;
                                                }
                                                "001" | "376" if !authenticated => {
                                                    authenticated = true;
                                                    auth_retried = false;
                                                    authenticated_at = Some(Instant::now());
                                                    // Coalesce any queued subscriptions into the first JOIN batch.
                                                    while let Ok(cmd) = cmd_rx.try_recv() {
                                                        match cmd {
                                                            ShardCommand::Subscribe { sub_id, owner_id, channel } => {
                                                                state.add_subscription(sub_id, owner_id, channel);
                                                            }
                                                            ShardCommand::Unsubscribe {
                                                                sub_id,
                                                                owner_id,
                                                                channel,
                                                                close_if_empty,
                                                                ack,
                                                            } => {
                                                                let _ = state.remove_subscription(sub_id, &channel);
                                                                emit_connection_state(
                                                                    &event_tx,
                                                                    &owner_id,
                                                                    &channel,
                                                                    PlatformStatus::Disconnected,
                                                                    mode,
                                                                    None,
                                                                ).await;
                                                                if let Some(ack_tx) = ack {
                                                                    let _ = ack_tx.send(());
                                                                }
                                                                if close_if_empty && state.channel_subs.is_empty() {
                                                                    close_ws_with_timeout(&mut writer, CLOSE_TIMEOUT).await;
                                                                    return;
                                                                }
                                                            }
                                                            ShardCommand::ForceReconnect => {
                                                                fallback_anonymous = false;
                                                                auth_retried = false;
                                                                backoff = initial_delay;
                                                                reconnect_immediately = true;
                                                                close_ws_with_timeout(&mut writer, CLOSE_TIMEOUT).await;
                                                                break 'conn;
                                                            }
                                                        }
                                                    }
                                                    let now = Instant::now();
                                                    if !state.pending_joins.is_empty()
                                                        && can_send_join_batch(
                                                            now,
                                                            last_join_batch_at,
                                                            join_batch_interval,
                                                            &mut recent_join_times,
                                                        )
                                                        && !send_next_join_batch(
                                                            &mut writer,
                                                            &mut state,
                                                            &event_tx,
                                                            mode,
                                                            join_batch_size,
                                                            write_timeout,
                                                            &mut last_join_batch_at,
                                                            &mut recent_join_times,
                                                        ).await
                                                    {
                                                        disconnect_reason = Some("JOIN write failed".to_string());
                                                        break 'conn;
                                                    }
                                                }
                                                "RECONNECT" => {
                                                    info!(shard_id, "received Twitch IRC RECONNECT");
                                                    reconnect_immediately = true;
                                                    break 'conn;
                                                }
                                                "NOTICE" => {
                                                    if let Some(reason) = extract_irc_auth_failure(&parsed) {
                                                        warn!(
                                                            shard_id,
                                                            reason = %reason,
                                                            auth_retried,
                                                            "Twitch IRC reader authentication failed; refreshing"
                                                        );
                                                        disconnect_reason = Some(reason);
                                                        if effective_auth.is_some() {
                                                            force_refresh_next = true;
                                                            if !auth_retried {
                                                                auth_retried = true;
                                                                reconnect_immediately = true;
                                                            }
                                                        }
                                                        break 'conn;
                                                    }
                                                    if let Some(ch_raw) = parsed.channel() {
                                                        let ch = Platform::Twitch.normalize_channel_id(ch_raw);
                                                        if state.channel_subs.contains_key(&ch) {
                                                            debug!(
                                                                shard_id,
                                                                channel = %ch,
                                                                msg_id = ?parsed.tag("msg-id"),
                                                                text = ?parsed.trailing(),
                                                                "Twitch IRC channel NOTICE"
                                                            );
                                                        }
                                                    }
                                                }
                                                "PRIVMSG" => {
                                                    if let Some(ch_raw) = parsed.channel() {
                                                        let ch = Platform::Twitch.normalize_channel_id(ch_raw);
                                                        if state.channel_subs.contains_key(&ch)
                                                            && let Some(norm) = normalize_privmsg(&parsed, &badges)
                                                        {
                                                            let _ = event_tx
                                                                .send(PlatformRuntimeEvent::ChatMessage(Box::new(norm.message)))
                                                                .await;
                                                            if let Some(ev) = norm.bits_event {
                                                                let _ = event_tx
                                                                    .send(PlatformRuntimeEvent::ChatEvent(Box::new(ev)))
                                                                    .await;
                                                            }
                                                        }
                                                    }
                                                }
                                                "USERNOTICE" => {
                                                    if let Some(ch_raw) = parsed.channel() {
                                                        let ch = Platform::Twitch.normalize_channel_id(ch_raw);
                                                        if state.channel_subs.contains_key(&ch)
                                                            && let Some(norm) = normalize_usernotice(&parsed, &badges)
                                                        {
                                                            if let Some(msg) = norm.message {
                                                                let _ = event_tx
                                                                    .send(PlatformRuntimeEvent::ChatMessage(Box::new(msg)))
                                                                    .await;
                                                            }
                                                            if let Some(notice) = norm.notice {
                                                                let _ = event_tx
                                                                    .send(PlatformRuntimeEvent::Notice(Box::new(notice)))
                                                                    .await;
                                                            }
                                                            if let Some(ev) = norm.event {
                                                                let _ = event_tx
                                                                    .send(PlatformRuntimeEvent::ChatEvent(Box::new(ev)))
                                                                    .await;
                                                            }
                                                        }
                                                    }
                                                }
                                                "CLEARCHAT" => {
                                                    if let Some(ch_raw) = parsed.channel() {
                                                        let ch = Platform::Twitch.normalize_channel_id(ch_raw);
                                                        if state.channel_subs.contains_key(&ch)
                                                            && let Some(cc) = normalize_clearchat(&parsed)
                                                        {
                                                            if let Some(mod_outcome) = cc.moderation {
                                                                let _ = event_tx
                                                                    .send(PlatformRuntimeEvent::Moderation(mod_outcome))
                                                                    .await;
                                                            }
                                                            let _ = event_tx
                                                                .send(PlatformRuntimeEvent::Notice(Box::new(cc.notice)))
                                                                .await;
                                                        }
                                                    }
                                                }
                                                "CLEARMSG" => {
                                                    if let Some(ch_raw) = parsed.channel() {
                                                        let ch = Platform::Twitch.normalize_channel_id(ch_raw);
                                                        if state.channel_subs.contains_key(&ch)
                                                            && let Some(cm) = normalize_clearmsg(&parsed)
                                                        {
                                                            let _ = event_tx
                                                                .send(PlatformRuntimeEvent::Moderation(cm.moderation))
                                                                .await;
                                                            let _ = event_tx
                                                                .send(PlatformRuntimeEvent::Notice(Box::new(cm.notice)))
                                                                .await;
                                                        }
                                                    }
                                                }
                                                "ROOMSTATE" => {
                                                    if let Some(ch_raw) = parsed.channel() {
                                                        let ch = Platform::Twitch.normalize_channel_id(ch_raw);
                                                        if state.channel_subs.contains_key(&ch) {
                                                            let room_state = state.room_states.entry(ch.clone()).or_default();
                                                            if let Some(notices) = apply_roomstate(&parsed, room_state) {
                                                                let snapshot = room_state.clone();
                                                                let _ = event_tx
                                                                    .send(PlatformRuntimeEvent::RoomState {
                                                                        platform: Platform::Twitch,
                                                                        channel_id: ch.clone(),
                                                                        state: snapshot,
                                                                    })
                                                                    .await;
                                                                for text in notices {
                                                                    let notice = build_system_notice(
                                                                        &ch,
                                                                        NoticeKind::Moderation,
                                                                        text,
                                                                        None,
                                                                        now_unix_ms(),
                                                                    );
                                                                    let _ = event_tx
                                                                        .send(PlatformRuntimeEvent::Notice(Box::new(notice)))
                                                                        .await;
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                "JOIN" => {
                                                    if !show_join_part.load(Ordering::Relaxed) {
                                                        if !state.membership_batchers.is_empty() {
                                                            state.membership_batchers.clear();
                                                        }
                                                        continue;
                                                    }
                                                    if let Some(ch_raw) = parsed.channel()
                                                        && let Some(nick) = parsed.prefix_nick()
                                                        && !nick.starts_with("justinfan")
                                                    {
                                                        let ch = Platform::Twitch.normalize_channel_id(ch_raw);
                                                        if state.channel_subs.contains_key(&ch) {
                                                            let batcher = state
                                                                .membership_batchers
                                                                .entry(ch.clone())
                                                                .or_insert_with(ChannelMembershipBatcher::new);
                                                            if let Some(notice) = batcher.push_join(
                                                                &ch,
                                                                nick.to_string(),
                                                                Instant::now(),
                                                            ) {
                                                                if batcher.is_empty() {
                                                                    state.membership_batchers.remove(&ch);
                                                                }
                                                                let _ = event_tx
                                                                    .send(PlatformRuntimeEvent::Notice(Box::new(notice)))
                                                                    .await;
                                                            }
                                                        }
                                                    }
                                                }
                                                "PART" => {
                                                    if let Some(ch_raw) = parsed.channel()
                                                        && let Some(nick) = parsed.prefix_nick()
                                                    {
                                                        let ch = Platform::Twitch.normalize_channel_id(ch_raw);
                                                        if nick.eq_ignore_ascii_case(&active_nick)
                                                            && state.channel_subs.contains_key(&ch)
                                                        {
                                                            warn!(
                                                                shard_id,
                                                                channel = %ch,
                                                                "Twitch IRC unexpectedly parted active channel; rejoining"
                                                            );
                                                            state.requeue_channel(&ch);
                                                            for owner_id in state.owners_for_channel(&ch) {
                                                                emit_connection_state(
                                                                    &event_tx,
                                                                    &owner_id,
                                                                    &ch,
                                                                    PlatformStatus::Connecting,
                                                                    mode,
                                                                    None,
                                                                )
                                                                .await;
                                                            }
                                                            let now = Instant::now();
                                                            if authenticated
                                                                && can_send_join_batch(
                                                                    now,
                                                                    last_join_batch_at,
                                                                    join_batch_interval,
                                                                    &mut recent_join_times,
                                                                )
                                                                && !send_next_join_batch(
                                                                    &mut writer,
                                                                    &mut state,
                                                                    &event_tx,
                                                                    mode,
                                                                    join_batch_size,
                                                                    write_timeout,
                                                                    &mut last_join_batch_at,
                                                                    &mut recent_join_times,
                                                                )
                                                                .await
                                                            {
                                                                disconnect_reason = Some("JOIN write failed".to_string());
                                                                break 'conn;
                                                            }
                                                            continue;
                                                        }
                                                        if !show_join_part.load(Ordering::Relaxed) {
                                                            if !state.membership_batchers.is_empty() {
                                                                state.membership_batchers.clear();
                                                            }
                                                            continue;
                                                        }
                                                        if !nick.starts_with("justinfan")
                                                            && state.channel_subs.contains_key(&ch)
                                                        {
                                                            let batcher = state
                                                                .membership_batchers
                                                                .entry(ch.clone())
                                                                .or_insert_with(ChannelMembershipBatcher::new);
                                                            if let Some(notice) = batcher.push_part(
                                                                &ch,
                                                                nick.to_string(),
                                                                Instant::now(),
                                                            ) {
                                                                if batcher.is_empty() {
                                                                    state.membership_batchers.remove(&ch);
                                                                }
                                                                let _ = event_tx
                                                                    .send(PlatformRuntimeEvent::Notice(Box::new(notice)))
                                                                    .await;
                                                            }
                                                        }
                                                    } else if !show_join_part.load(Ordering::Relaxed)
                                                        && !state.membership_batchers.is_empty()
                                                    {
                                                        state.membership_batchers.clear();
                                                    }
                                                }
                                                _ => {}
                                            }
                                        }
                                    }
                                    Some(Ok(WsMessage::Ping(_))) => {
                                        last_inbound_at = Instant::now();
                                        pong_deadline = None;
                                        // tokio-tungstenite automatically queues a Pong on Ping read;
                                        // flushing delivers it without emitting a duplicate Pong.
                                        if !flush_ws_with_timeout(&mut writer, write_timeout).await {
                                            warn!(shard_id, "Twitch IRC WebSocket Pong flush failed; reconnecting");
                                            disconnect_reason = Some("WebSocket Pong flush failed".to_string());
                                            break 'conn;
                                        }
                                    }
                                    Some(Ok(WsMessage::Pong(_))) => {
                                        last_inbound_at = Instant::now();
                                        pong_deadline = None;
                                    }
                                    Some(Ok(WsMessage::Close(frame))) => {
                                        info!(
                                            shard_id,
                                            close_frame = ?frame,
                                            "Twitch IRC WebSocket closed by server; reconnecting"
                                        );
                                        disconnect_reason = Some("Connection closed by server".to_string());
                                        break 'conn;
                                    }
                                    None => {
                                        info!(shard_id, "Twitch IRC WebSocket stream ended; reconnecting");
                                        disconnect_reason = Some("Connection closed".to_string());
                                        break 'conn;
                                    }
                                    Some(Err(err)) => {
                                        if is_routine_ws_eof(&err) {
                                            info!(
                                                shard_id,
                                                error = %err,
                                                "Twitch IRC WebSocket closed by peer; reconnecting"
                                            );
                                        } else {
                                            warn!(
                                                shard_id,
                                                error = %err,
                                                "Twitch IRC WebSocket error; reconnecting"
                                            );
                                        }
                                        disconnect_reason = Some(err.to_string());
                                        break 'conn;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
            Some(Ok(Err(err))) => {
                warn!(shard_id, error = %err, "Twitch IRC connect failed");
                let err_str = err.to_string();
                for (owner_id, channel) in state.all_subscribers() {
                    emit_connection_state(
                        &event_tx,
                        &owner_id,
                        &channel,
                        PlatformStatus::Error,
                        mode,
                        Some(err_str.clone()),
                    )
                    .await;
                }
            }
            Some(Err(_elapsed)) => {
                warn!(
                    shard_id,
                    timeout_secs = connect_timeout.as_secs(),
                    "Twitch IRC connect timed out"
                );
                let err_str = "Connection timed out".to_string();
                for (owner_id, channel) in state.all_subscribers() {
                    emit_connection_state(
                        &event_tx,
                        &owner_id,
                        &channel,
                        PlatformStatus::Error,
                        mode,
                        Some(err_str.clone()),
                    )
                    .await;
                }
            }
            None => break,
        }

        if authenticated_at.is_some_and(|t| t.elapsed() >= HEALTHY_UPTIME_FOR_BACKOFF_RESET) {
            backoff = initial_delay;
        }

        if reconnect_immediately {
            continue;
        }

        if connected_socket {
            for (owner_id, channel) in state.all_subscribers() {
                emit_connection_state(
                    &event_tx,
                    &owner_id,
                    &channel,
                    PlatformStatus::Connecting,
                    mode,
                    disconnect_reason.clone(),
                )
                .await;
            }
        }

        let sleep_dur = jittered_duration(backoff, RECONNECT_JITTER_FRACTION);
        backoff = (backoff * 2).min(max_delay);
        info!(
            shard_id,
            delay_ms = sleep_dur.as_millis() as u64,
            "Twitch IRC reader scheduling reconnect"
        );

        let sleep = tokio::time::sleep(sleep_dur);
        tokio::pin!(sleep);
        let mut exit_during_backoff = false;
        loop {
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        exit_during_backoff = true;
                        break;
                    }
                }
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(c) => {
                            match handle_offline_command(c, &mut state, &event_tx, mode).await {
                                OfflineCommandOutcome::Exit => {
                                    exit_during_backoff = true;
                                    break;
                                }
                                OfflineCommandOutcome::ForceReconnect => {
                                    fallback_anonymous = false;
                                    auth_retried = false;
                                    backoff = initial_delay;
                                    break;
                                }
                                OfflineCommandOutcome::Continue => {}
                            }
                        }
                        None => {
                            exit_during_backoff = true;
                            break;
                        }
                    }
                }
                _ = &mut sleep => {
                    break;
                }
            }
        }
        if exit_during_backoff {
            break;
        }
    }

    emit_all_disconnected(&event_tx, &state, mode).await;
}

enum OfflineCommandOutcome {
    Continue,
    ForceReconnect,
    Exit,
}

enum ReaderAuthResolution {
    Authenticated { login: String, token: String },
    AnonymousTemporary,
    AnonymousPermanent,
}

async fn drain_offline_commands(
    cmd_rx: &mut mpsc::UnboundedReceiver<ShardCommand>,
    state: &mut ShardLocalState,
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
    mode: ConnectionMode,
) -> OfflineCommandOutcome {
    let mut forced = false;
    while let Ok(cmd) = cmd_rx.try_recv() {
        match handle_offline_command(cmd, state, event_tx, mode).await {
            OfflineCommandOutcome::Exit => return OfflineCommandOutcome::Exit,
            OfflineCommandOutcome::ForceReconnect => forced = true,
            OfflineCommandOutcome::Continue => {}
        }
    }
    if forced {
        OfflineCommandOutcome::ForceReconnect
    } else {
        OfflineCommandOutcome::Continue
    }
}

async fn handle_offline_command(
    cmd: ShardCommand,
    state: &mut ShardLocalState,
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
    mode: ConnectionMode,
) -> OfflineCommandOutcome {
    match cmd {
        ShardCommand::Subscribe {
            sub_id,
            owner_id,
            channel,
        } => {
            state.add_subscription(sub_id, owner_id, channel);
            OfflineCommandOutcome::Continue
        }
        ShardCommand::Unsubscribe {
            sub_id,
            owner_id,
            channel,
            close_if_empty,
            ack,
        } => {
            let _ = state.remove_subscription(sub_id, &channel);
            emit_connection_state(
                event_tx,
                &owner_id,
                &channel,
                PlatformStatus::Disconnected,
                mode,
                None,
            )
            .await;
            if let Some(ack_tx) = ack {
                let _ = ack_tx.send(());
            }
            if close_if_empty && state.channel_subs.is_empty() {
                OfflineCommandOutcome::Exit
            } else {
                OfflineCommandOutcome::Continue
            }
        }
        ShardCommand::ForceReconnect => OfflineCommandOutcome::ForceReconnect,
    }
}

fn prune_join_window(recent_join_times: &mut VecDeque<Instant>, now: Instant) {
    while let Some(&front) = recent_join_times.front() {
        if now.saturating_duration_since(front) >= JOIN_RATE_WINDOW {
            recent_join_times.pop_front();
        } else {
            break;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_next_irc_deadline(
    now: Instant,
    authenticated: bool,
    auth_deadline: Instant,
    last_inbound_at: Instant,
    idle_ping_interval: Duration,
    pong_deadline: Option<Instant>,
    has_pending_joins: bool,
    last_join_batch_at: Option<Instant>,
    join_batch_interval: Duration,
    recent_join_times: &VecDeque<Instant>,
    membership_batchers: &HashMap<String, ChannelMembershipBatcher>,
) -> Option<Instant> {
    if !authenticated {
        return Some(auth_deadline);
    }
    let mut earliest: Option<Instant> = None;
    let mut consider = |due: Instant| {
        earliest = Some(match earliest {
            Some(prev) => prev.min(due),
            None => due,
        });
    };

    if let Some(pd) = pong_deadline {
        consider(pd);
    } else if !idle_ping_interval.is_zero() {
        consider(last_inbound_at + idle_ping_interval);
    }

    if has_pending_joins {
        let join_due = if recent_join_times.len() >= JOIN_RATE_LIMIT {
            recent_join_times
                .front()
                .map(|&oldest| oldest + JOIN_RATE_WINDOW)
                .unwrap_or(now)
        } else {
            match last_join_batch_at {
                Some(last) if !join_batch_interval.is_zero() => last + join_batch_interval,
                _ => now,
            }
        };
        consider(join_due);
    }
    for batcher in membership_batchers.values() {
        if let Some(due) = batcher.next_deadline() {
            consider(due);
        }
    }
    earliest
}

fn can_send_join_batch(
    now: Instant,
    last_sent: Option<Instant>,
    interval: Duration,
    recent_join_times: &mut VecDeque<Instant>,
) -> bool {
    prune_join_window(recent_join_times, now);
    if recent_join_times.len() >= JOIN_RATE_LIMIT {
        return false;
    }
    if interval.is_zero() {
        return true;
    }
    match last_sent {
        Some(ts) => now.saturating_duration_since(ts) >= interval,
        None => true,
    }
}

#[allow(clippy::too_many_arguments)]
async fn send_next_join_batch<S>(
    writer: &mut S,
    state: &mut ShardLocalState,
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
    mode: ConnectionMode,
    batch_size: usize,
    write_timeout: Duration,
    last_join_batch_at: &mut Option<Instant>,
    recent_join_times: &mut VecDeque<Instant>,
) -> bool
where
    S: futures_util::Sink<WsMessage> + Unpin,
{
    let now = Instant::now();
    prune_join_window(recent_join_times, now);
    let available = JOIN_RATE_LIMIT.saturating_sub(recent_join_times.len());
    if available == 0 {
        return true;
    }
    let batch = state.pop_join_batch(batch_size.min(available));
    if batch.is_empty() {
        return true;
    }
    let channels_arg = batch
        .iter()
        .map(|ch| format!("#{ch}"))
        .collect::<Vec<_>>()
        .join(",");
    let join_line = format!("JOIN {channels_arg}\r\n");
    if !send_ws_text_with_timeout(writer, join_line, write_timeout).await {
        // Re-queue so a future reconnect joins them.
        for ch in batch.into_iter().rev() {
            if state.pending_join_set.insert(ch.clone()) {
                state.pending_joins.push_front(ch);
            }
        }
        return false;
    }
    let sent_at = Instant::now();
    *last_join_batch_at = Some(sent_at);
    for ch in batch {
        recent_join_times.push_back(sent_at);
        state.joined_channels.insert(ch.clone());
        for owner_id in state.owners_for_channel(&ch) {
            emit_connection_state(
                event_tx,
                &owner_id,
                &ch,
                PlatformStatus::Connected,
                mode,
                None,
            )
            .await;
        }
    }
    true
}

pub(crate) async fn send_ws_text_with_timeout<S, T>(
    writer: &mut S,
    payload: T,
    timeout: Duration,
) -> bool
where
    S: futures_util::Sink<WsMessage> + Unpin,
    T: Into<tokio_tungstenite::tungstenite::Utf8Bytes>,
{
    matches!(
        tokio::time::timeout(timeout, writer.send(WsMessage::Text(payload.into()))).await,
        Ok(Ok(()))
    )
}

pub(crate) async fn flush_ws_with_timeout<S>(writer: &mut S, timeout: Duration) -> bool
where
    S: futures_util::Sink<WsMessage> + Unpin,
{
    matches!(
        tokio::time::timeout(timeout, writer.flush()).await,
        Ok(Ok(()))
    )
}

pub(crate) async fn close_ws_with_timeout<S>(writer: &mut S, timeout: Duration)
where
    S: futures_util::Sink<WsMessage> + Unpin,
{
    let _ = tokio::time::timeout(timeout, writer.close()).await;
}

pub(crate) fn jittered_duration(base: Duration, fraction: f64) -> Duration {
    let low = (1.0 - fraction).max(0.0);
    let high = 1.0 + fraction;
    let factor: f64 = rand::thread_rng().gen_range(low..=high);
    Duration::from_secs_f64((base.as_secs_f64() * factor).max(0.05))
}

pub(crate) fn is_routine_ws_eof(err: &WsError) -> bool {
    match err {
        WsError::Protocol(ProtocolError::ResetWithoutClosingHandshake) => true,
        WsError::Io(io_err) => {
            io_err.kind() == std::io::ErrorKind::UnexpectedEof
                || io_err.to_string().contains("close_notify")
        }
        WsError::Tls(tls_err) => tls_err.to_string().contains("close_notify"),
        _ => false,
    }
}

async fn emit_all_disconnected(
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
    state: &ShardLocalState,
    mode: ConnectionMode,
) {
    for (owner_id, channel) in state.all_subscribers() {
        emit_connection_state(
            event_tx,
            &owner_id,
            &channel,
            PlatformStatus::Disconnected,
            mode,
            None,
        )
        .await;
    }
}

async fn resolve_reader_auth(
    auth: Option<&TwitchIrcAuth>,
    accounts: Option<&AccountStore>,
    twitch_auth: Option<&TwitchAuth>,
    force_refresh: bool,
) -> ReaderAuthResolution {
    let Some(auth) = auth else {
        return ReaderAuthResolution::AnonymousPermanent;
    };
    if let (Some(account_id), Some(store)) = (auth.account_id.as_deref(), accounts) {
        let tokens = match store.get_tokens(account_id) {
            Ok(Some(tokens)) if !tokens.access_token.is_empty() => tokens,
            Ok(_) => return ReaderAuthResolution::AnonymousPermanent,
            Err(err) => {
                warn!(account_id, error = %err, "failed reading Twitch tokens for reader; using anonymous temporarily");
                return ReaderAuthResolution::AnonymousTemporary;
            }
        };
        let expiring_soon = tokens
            .expires_at
            .is_some_and(|exp| exp <= now_unix_secs() + 300);
        if force_refresh || expiring_soon {
            if let Some(ta) = twitch_auth {
                match ta.refresh_token(account_id).await {
                    Ok(fresh) => {
                        return ReaderAuthResolution::Authenticated {
                            login: auth.login.clone(),
                            token: fresh,
                        };
                    }
                    Err(
                        err @ (NetError::InvalidRefreshToken { .. } | NetError::AuthRequired(_)),
                    ) if force_refresh => {
                        warn!(account_id, error = %err, "Twitch reader refresh token invalid; falling back to anonymous");
                        return ReaderAuthResolution::AnonymousPermanent;
                    }
                    Err(err) if force_refresh => {
                        warn!(account_id, error = %err, "Twitch reader token refresh failed transiently; using anonymous for this attempt");
                        return ReaderAuthResolution::AnonymousTemporary;
                    }
                    Err(err) => {
                        warn!(account_id, error = %err, "proactive Twitch reader refresh failed; using stored token");
                    }
                }
            } else if force_refresh {
                return ReaderAuthResolution::AnonymousPermanent;
            }
        }
        return ReaderAuthResolution::Authenticated {
            login: auth.login.clone(),
            token: tokens.access_token,
        };
    }
    if force_refresh {
        return ReaderAuthResolution::AnonymousPermanent;
    }
    ReaderAuthResolution::Authenticated {
        login: auth.login.clone(),
        token: auth.access_token.clone(),
    }
}

async fn emit_connection_state(
    tx: &mpsc::Sender<PlatformRuntimeEvent>,
    owner_id: &str,
    channel: &str,
    status: PlatformStatus,
    mode: ConnectionMode,
    error: Option<String>,
) {
    let _ = tx
        .send(PlatformRuntimeEvent::ConnectionState {
            owner_id: owner_id.to_string(),
            platform: Platform::Twitch,
            channel_slug: channel.to_string(),
            state: PlatformConnectionState {
                platform: Platform::Twitch,
                status,
                error,
                mode,
                channel_login: Some(channel.to_string()),
                channel_id: None,
            },
        })
        .await;
}
