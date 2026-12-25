use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tokio::sync::{Mutex, mpsc, oneshot, watch};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::{debug, warn};
use uuid::Uuid;

use super::tags::{IrcMessage, TwitchBadgeCatalog, parse_irc_line};
use crate::model::{
    Account, ChatAuthor, ChatBadge, MessageDelivery, MessageDeliveryState, MessageKind,
    NormalizedChatMessage, Platform,
};
use crate::net::auth::TwitchAuth;
use crate::net::error::NetError;
use crate::net::http::{now_unix_ms, now_unix_secs};
use crate::store::AccountStore;

const WINDOW_DURATION: Duration = Duration::from_secs(30);
const NORMAL_WINDOW_LIMIT: usize = 20;
const PRIVILEGED_WINDOW_LIMIT: usize = 100;
const NORMAL_CHANNEL_SPACING: Duration = Duration::from_millis(1_200);
const DEFAULT_OUTCOME_TIMEOUT: Duration = Duration::from_millis(2_500);
const DEFAULT_AUTH_TIMEOUT: Duration = Duration::from_secs(10);

const HOLD_MSG_IDS: [&str; 2] = ["msg_automod_held", "msg_rejected"];
const REJECT_MSG_IDS: [(&str, &str); 15] = [
    (
        "msg_ratelimit",
        "Your message was not sent because you are sending messages too quickly.",
    ),
    (
        "msg_duplicate",
        "Your message was not sent because it is identical to the previous one.",
    ),
    ("msg_subsonly", "This room is in subscribers-only mode."),
    ("msg_followersonly", "This room is in followers-only mode."),
    (
        "msg_followersonly_followed",
        "You have not followed long enough to chat in this room.",
    ),
    (
        "msg_followersonly_zero",
        "This room is in followers-only mode.",
    ),
    ("msg_emoteonly", "This room is in emote-only mode."),
    (
        "msg_slowmode",
        "This room is in slow mode and you are sending messages too quickly.",
    ),
    (
        "msg_r9k",
        "This room is in unique-chat mode and your message is not unique.",
    ),
    ("msg_timedout", "You are timed out in this channel."),
    (
        "msg_banned",
        "You are permanently banned from talking in this channel.",
    ),
    (
        "msg_verified_email",
        "This room requires a verified email address to chat.",
    ),
    (
        "msg_channel_blocked",
        "Your message was blocked by channel moderation settings.",
    ),
    (
        "msg_rejected_mandatory",
        "Your message was blocked by channel moderation settings.",
    ),
    (
        "no_permission",
        "You do not have permission to perform that action.",
    ),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TwitchSendOutcome {
    Sent { message_id: Option<String> },
    Held,
    Rejected { code: String, reason: String },
    Disconnected,
}

/// Sliding-window Twitch IRC send rate limiter (`20/30s` + `1200ms` per-channel spacing normal,
/// `100/30s` + `0ms` spacing when broadcaster/mod/vip).
#[derive(Debug, Default)]
pub struct TwitchSendLimiter {
    timestamps: VecDeque<Instant>,
    last_channel_send: HashMap<String, Instant>,
    privileged_channels: HashSet<String>,
}

impl TwitchSendLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_privileged(&mut self, channel: &str, privileged: bool) {
        let ch = Platform::Twitch.normalize_channel_id(channel);
        if privileged {
            self.privileged_channels.insert(ch);
        } else {
            self.privileged_channels.remove(&ch);
        }
    }

    pub fn is_privileged(&self, channel: &str) -> bool {
        let ch = Platform::Twitch.normalize_channel_id(channel);
        self.privileged_channels.contains(&ch)
    }

    /// Computes how long the caller must wait before sending to `channel` at `now`,
    /// or `Duration::ZERO` if sending is immediately permitted.
    pub fn check_wait(&mut self, channel: &str, now: Instant) -> Duration {
        let ch = Platform::Twitch.normalize_channel_id(channel);
        while let Some(&front) = self.timestamps.front() {
            if now.duration_since(front) >= WINDOW_DURATION {
                self.timestamps.pop_front();
            } else {
                break;
            }
        }

        let privileged = self.privileged_channels.contains(&ch);
        let limit = if privileged {
            PRIVILEGED_WINDOW_LIMIT
        } else {
            NORMAL_WINDOW_LIMIT
        };

        let mut wait = Duration::ZERO;
        if self.timestamps.len() >= limit
            && let Some(&oldest) = self.timestamps.front()
        {
            let window_wait = WINDOW_DURATION.saturating_sub(now.duration_since(oldest));
            wait = wait.max(window_wait);
        }

        if !privileged && let Some(&last) = self.last_channel_send.get(&ch) {
            let spacing_wait = NORMAL_CHANNEL_SPACING.saturating_sub(now.duration_since(last));
            wait = wait.max(spacing_wait);
        }

        wait
    }

    pub fn record_send(&mut self, channel: &str, now: Instant) {
        let ch = Platform::Twitch.normalize_channel_id(channel);
        self.timestamps.push_back(now);
        self.last_channel_send.insert(ch, now);
    }
}

struct OutboundSendRequest {
    channel: String,
    line: String,
    outcome_tx: oneshot::Sender<TwitchSendOutcome>,
}

enum SenderCommand {
    Join(String),
    Part(String),
    Send(OutboundSendRequest),
}

struct AccountSenderHandle {
    cmd_tx: mpsc::Sender<SenderCommand>,
    shutdown_tx: watch::Sender<bool>,
    limiter: Arc<Mutex<TwitchSendLimiter>>,
    channel_refs: HashMap<String, usize>,
}

#[derive(Debug, Clone, Default)]
struct SenderChannelState {
    color: Option<String>,
    display_name: Option<String>,
    badges_raw: Option<String>,
}

/// Dedicated per-account Twitch IRC sender pool.
/// Twitch IRC does not echo `PRIVMSG` on the sending socket, so sending uses a separate
/// authenticated connection per account, ref-counted per channel, with rate limiting,
/// IRC `001` welcome barrier, automatic token refresh, and `USERSTATE`/`NOTICE` outcome confirmation.
#[derive(Clone)]
pub struct TwitchSenderPool {
    ws_url: String,
    accounts: AccountStore,
    twitch_auth: Option<TwitchAuth>,
    badges: TwitchBadgeCatalog,
    outcome_timeout: Duration,
    auth_timeout: Duration,
    senders: Arc<Mutex<HashMap<String, AccountSenderHandle>>>,
    channel_states: Arc<Mutex<HashMap<(String, String), SenderChannelState>>>,
}

impl TwitchSenderPool {
    pub fn new(ws_url: String, accounts: AccountStore) -> Self {
        Self {
            ws_url,
            accounts,
            twitch_auth: None,
            badges: TwitchBadgeCatalog::new(),
            outcome_timeout: DEFAULT_OUTCOME_TIMEOUT,
            auth_timeout: DEFAULT_AUTH_TIMEOUT,
            senders: Arc::new(Mutex::new(HashMap::new())),
            channel_states: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn with_twitch_auth(mut self, auth: Option<TwitchAuth>) -> Self {
        self.twitch_auth = auth;
        self
    }

    pub fn with_badges(mut self, badges: TwitchBadgeCatalog) -> Self {
        self.badges = badges;
        self
    }

    pub fn with_outcome_timeout(mut self, timeout: Duration) -> Self {
        self.outcome_timeout = timeout;
        self
    }

    pub fn with_auth_timeout(mut self, timeout: Duration) -> Self {
        self.auth_timeout = timeout;
        self
    }

    /// Tears down the cached sender socket for `account_id` so the next send/retain
    /// connects fresh with the latest credentials.
    pub async fn invalidate_account(&self, account_id: &str) {
        let removed = self.senders.lock().await.remove(account_id);
        if let Some(handle) = removed {
            let _ = handle.shutdown_tx.send(true);
        }
        self.channel_states
            .lock()
            .await
            .retain(|(acc_id, _), _| acc_id != account_id);
    }

    pub async fn retain_channel(&self, account_id: &str, channel: &str) -> Result<(), NetError> {
        let ch = Platform::Twitch.normalize_channel_id(channel);
        let cmd_tx = self.ensure_sender(account_id, Some(&ch)).await?;
        let _ = cmd_tx.send(SenderCommand::Join(ch)).await;
        Ok(())
    }

    pub async fn release_channel(&self, account_id: &str, channel: &str) {
        let ch = Platform::Twitch.normalize_channel_id(channel);
        let mut senders = self.senders.lock().await;
        let mut remove_account = false;
        let mut part_tx: Option<mpsc::Sender<SenderCommand>> = None;

        if let Some(handle) = senders.get_mut(account_id) {
            if let Some(count) = handle.channel_refs.get_mut(&ch) {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    handle.channel_refs.remove(&ch);
                    part_tx = Some(handle.cmd_tx.clone());
                }
            }
            if handle.channel_refs.is_empty() {
                let _ = handle.shutdown_tx.send(true);
                remove_account = true;
            }
        }
        if remove_account {
            senders.remove(account_id);
        }
        drop(senders);

        if let Some(tx) = part_tx {
            let _ = tx.send(SenderCommand::Part(ch)).await;
        }
    }

    pub async fn prepare_send(&self, account_id: &str, channel: &str) -> Result<(), NetError> {
        let ch = Platform::Twitch.normalize_channel_id(channel);
        let _ = self.ensure_sender(account_id, Some(&ch)).await?;
        Ok(())
    }

    /// Sends a Twitch chat message (or `/me` action) via the account's dedicated writer socket,
    /// enforcing sliding-window rate limits and awaiting `USERSTATE`/`NOTICE` confirmation.
    pub async fn send_message(
        &self,
        account_id: &str,
        channel: &str,
        text: &str,
        reply_parent_msg_id: Option<&str>,
        is_action: bool,
    ) -> Result<TwitchSendOutcome, NetError> {
        let ch = Platform::Twitch.normalize_channel_id(channel);
        if text.trim().is_empty() {
            return Err(NetError::InvalidArgument(
                "message text cannot be empty".to_string(),
            ));
        }

        let (cmd_tx, limiter) = {
            let cmd_tx = self.ensure_sender(account_id, None).await?;
            let senders = self.senders.lock().await;
            let limiter = senders
                .get(account_id)
                .map(|s| s.limiter.clone())
                .ok_or_else(|| NetError::Disconnected("sender closed".to_string()))?;
            (cmd_tx, limiter)
        };

        // Respect per-account sliding window and per-channel spacing.
        loop {
            let wait = {
                let mut lim = limiter.lock().await;
                let now = Instant::now();
                let w = lim.check_wait(&ch, now);
                if w.is_zero() {
                    lim.record_send(&ch, now);
                }
                w
            };
            if wait.is_zero() {
                break;
            }
            tokio::time::sleep(wait).await;
        }

        let payload_text = if is_action {
            format!("\u{0001}ACTION {text}\u{0001}")
        } else {
            text.to_string()
        };
        let line = match reply_parent_msg_id.filter(|s| !s.is_empty()) {
            Some(parent_id) => {
                format!("@reply-parent-msg-id={parent_id} PRIVMSG #{ch} :{payload_text}\r\n")
            }
            None => format!("PRIVMSG #{ch} :{payload_text}\r\n"),
        };

        let (outcome_tx, outcome_rx) = oneshot::channel();
        cmd_tx
            .send(SenderCommand::Send(OutboundSendRequest {
                channel: ch,
                line,
                outcome_tx,
            }))
            .await
            .map_err(|_| NetError::Disconnected("Twitch sender task exited".to_string()))?;

        outcome_rx
            .await
            .map_err(|_| NetError::Disconnected("Twitch sender dropped outcome".to_string()))
    }

    /// Builds a local echo `NormalizedChatMessage` for optimistic/confirmed UI display when
    /// sending on a channel without a separate reader echoing back.
    pub fn build_local_echo(
        account: &Account,
        channel: &str,
        text: &str,
        is_action: bool,
        outcome: &TwitchSendOutcome,
    ) -> NormalizedChatMessage {
        build_local_echo_inner(account, channel, text, is_action, outcome, None, None)
    }

    /// Builds a local echo `NormalizedChatMessage` enriched with the latest `USERSTATE` color,
    /// display name, and resolved badges observed for `(account, channel)`.
    pub async fn build_local_echo_with_state(
        &self,
        account: &Account,
        channel: &str,
        text: &str,
        is_action: bool,
        outcome: &TwitchSendOutcome,
    ) -> NormalizedChatMessage {
        let ch = Platform::Twitch.normalize_channel_id(channel);
        let state = self
            .channel_states
            .lock()
            .await
            .get(&(account.id.clone(), ch))
            .cloned();
        build_local_echo_inner(
            account,
            channel,
            text,
            is_action,
            outcome,
            state.as_ref(),
            Some(&self.badges),
        )
    }

    pub async fn shutdown_all(&self) {
        let mut senders = self.senders.lock().await;
        for (_, handle) in senders.drain() {
            let _ = handle.shutdown_tx.send(true);
        }
    }

    async fn ensure_sender(
        &self,
        account_id: &str,
        retain_channel: Option<&str>,
    ) -> Result<mpsc::Sender<SenderCommand>, NetError> {
        let mut senders = self.senders.lock().await;
        if let Some(existing) = senders.get_mut(account_id) {
            if let Some(ch) = retain_channel {
                *existing.channel_refs.entry(ch.to_string()).or_insert(0) += 1;
            }
            return Ok(existing.cmd_tx.clone());
        }

        let account = self
            .accounts
            .find_by_id(account_id)?
            .ok_or_else(|| NetError::AuthRequired(format!("account {account_id} not found")))?;
        if self.accounts.get_tokens(account_id)?.is_none() {
            return Err(NetError::AuthRequired(format!(
                "no tokens stored for account {account_id}"
            )));
        }

        let (cmd_tx, cmd_rx) = mpsc::channel(64);
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let limiter = Arc::new(Mutex::new(TwitchSendLimiter::new()));

        let mut channel_refs = HashMap::new();
        if let Some(ch) = retain_channel {
            channel_refs.insert(ch.to_string(), 1);
        }

        let ws_url = self.ws_url.clone();
        let acc_id = account_id.to_string();
        let login = account.username.to_lowercase();
        let accounts = self.accounts.clone();
        let twitch_auth = self.twitch_auth.clone();
        let outcome_timeout = self.outcome_timeout;
        let auth_timeout = self.auth_timeout;
        let limiter_clone = limiter.clone();
        let channel_states = self.channel_states.clone();

        tokio::spawn(run_sender_socket(
            ws_url,
            acc_id,
            login,
            accounts,
            twitch_auth,
            outcome_timeout,
            auth_timeout,
            limiter_clone,
            channel_states,
            cmd_rx,
            shutdown_rx,
        ));

        senders.insert(
            account_id.to_string(),
            AccountSenderHandle {
                cmd_tx: cmd_tx.clone(),
                shutdown_tx,
                limiter,
                channel_refs,
            },
        );
        Ok(cmd_tx)
    }
}

fn build_local_echo_inner(
    account: &Account,
    channel: &str,
    text: &str,
    is_action: bool,
    outcome: &TwitchSendOutcome,
    userstate: Option<&SenderChannelState>,
    badges_catalog: Option<&TwitchBadgeCatalog>,
) -> NormalizedChatMessage {
    let ch = Platform::Twitch.normalize_channel_id(channel);
    let echo_uuid = Uuid::new_v4().to_string();
    let synthetic_id = format!("local-echo-{echo_uuid}");
    let (msg_id, delivery) = match outcome {
        TwitchSendOutcome::Sent { message_id } => (
            message_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| synthetic_id.clone()),
            MessageDelivery {
                state: MessageDeliveryState::Confirmed,
                error: None,
            },
        ),
        TwitchSendOutcome::Held => (
            synthetic_id.clone(),
            MessageDelivery {
                state: MessageDeliveryState::Pending,
                error: Some("Held by AutoMod for review.".to_string()),
            },
        ),
        TwitchSendOutcome::Rejected { reason, .. } => (
            synthetic_id.clone(),
            MessageDelivery {
                state: MessageDeliveryState::Failed,
                error: Some(reason.clone()),
            },
        ),
        TwitchSendOutcome::Disconnected => (
            synthetic_id.clone(),
            MessageDelivery {
                state: MessageDeliveryState::Failed,
                error: Some("Disconnected before send completed.".to_string()),
            },
        ),
    };

    let badges: Vec<ChatBadge> = userstate
        .and_then(|st| st.badges_raw.as_deref())
        .map(|raw| {
            raw.split(',')
                .filter(|entry| !entry.is_empty())
                .filter_map(|entry| {
                    let (badge_type, _ver) = entry.split_once('/')?;
                    Some(match badges_catalog {
                        Some(cat) => cat.resolve(&ch, entry, badge_type),
                        None => ChatBadge {
                            id: entry.to_string(),
                            badge_type: badge_type.to_string(),
                            text: badge_type.to_string(),
                            description: None,
                            image_url: None,
                        },
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let display_name = userstate
        .and_then(|st| st.display_name.as_deref())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| account.display_name.clone());
    let color = userstate.and_then(|st| st.color.clone());

    NormalizedChatMessage {
        id: msg_id,
        local_twitch_echo_id: Some(echo_uuid),
        platform: Platform::Twitch,
        channel_id: ch,
        author: ChatAuthor {
            id: account.platform_user_id.clone(),
            username: Some(account.username.clone()),
            display_name,
            color,
            avatar_url: account.avatar_url.clone(),
            badges,
        },
        text: text.to_string(),
        emotes: Vec::new(),
        timestamp_ms: now_unix_ms(),
        kind: if is_action {
            MessageKind::Action
        } else {
            MessageKind::Message
        },
        metadata: None,
        reply: None,
        delivery: Some(delivery),
    }
}

struct PendingOutcome {
    channel: String,
    deadline: Instant,
    tx: oneshot::Sender<TwitchSendOutcome>,
}

#[allow(clippy::too_many_arguments)]
async fn run_sender_socket(
    ws_url: String,
    account_id: String,
    login: String,
    accounts: AccountStore,
    twitch_auth: Option<TwitchAuth>,
    outcome_timeout: Duration,
    auth_timeout: Duration,
    limiter: Arc<Mutex<TwitchSendLimiter>>,
    channel_states: Arc<Mutex<HashMap<(String, String), SenderChannelState>>>,
    mut cmd_rx: mpsc::Receiver<SenderCommand>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let mut joined_channels: HashSet<String> = HashSet::new();
    let mut buffered_sends: VecDeque<OutboundSendRequest> = VecDeque::new();
    let mut force_refresh_next = false;
    let mut auth_retried = false;

    loop {
        if *shutdown_rx.borrow() {
            fail_all_buffered(&mut buffered_sends, TwitchSendOutcome::Disconnected);
            return;
        }

        // Resolve fresh token from AccountStore before every connect/reconnect, refreshing if
        // expiring within 5 minutes or if the previous attempt saw an IRC auth failure.
        let access_token = match resolve_sender_access_token(
            &accounts,
            twitch_auth.as_ref(),
            &account_id,
            force_refresh_next,
        )
        .await
        {
            Ok(tok) => {
                force_refresh_next = false;
                tok
            }
            Err(err) => {
                let reason = err.to_string();
                warn!(account_id = %account_id, error = %reason, "Twitch sender failed to obtain valid token");
                force_refresh_next = false;
                auth_retried = false;
                fail_all_buffered(
                    &mut buffered_sends,
                    TwitchSendOutcome::Rejected {
                        code: "auth_failed".to_string(),
                        reason,
                    },
                );
                tokio::select! {
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            return;
                        }
                    }
                    _ = tokio::time::sleep(Duration::from_secs(3)) => {}
                }
                continue;
            }
        };

        let mut reconnect_immediately = false;

        match connect_async(&ws_url).await {
            Ok((ws_stream, _)) => {
                let (mut writer, mut reader) = ws_stream.split();
                let handshake_ok = writer
                    .send(WsMessage::Text(
                        "CAP REQ :twitch.tv/tags twitch.tv/commands\r\n".into(),
                    ))
                    .await
                    .is_ok()
                    && writer
                        .send(WsMessage::Text(
                            format!("PASS oauth:{access_token}\r\n").into(),
                        ))
                        .await
                        .is_ok()
                    && writer
                        .send(WsMessage::Text(format!("NICK {login}\r\n").into()))
                        .await
                        .is_ok();

                if !handshake_ok {
                    warn!(login = %login, "Twitch sender handshake failed");
                    fail_all_buffered(&mut buffered_sends, TwitchSendOutcome::Disconnected);
                } else {
                    let mut authenticated = false;
                    let auth_deadline = Instant::now() + auth_timeout;
                    let mut pending: VecDeque<PendingOutcome> = VecDeque::new();

                    'conn: loop {
                        let next_deadline = if !authenticated {
                            Some(auth_deadline)
                        } else {
                            pending.iter().map(|entry| entry.deadline).min()
                        };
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
                                    fail_all_pending(&mut pending);
                                    fail_all_buffered(&mut buffered_sends, TwitchSendOutcome::Disconnected);
                                    let _ = writer.close().await;
                                    return;
                                }
                            }
                            _ = deadline_sleep => {
                                let now = Instant::now();
                                if !authenticated && now >= auth_deadline {
                                    warn!(login = %login, "Twitch sender timed out waiting for IRC 001 welcome");
                                    fail_all_buffered(
                                        &mut buffered_sends,
                                        TwitchSendOutcome::Rejected {
                                            code: "auth_timeout".to_string(),
                                            reason: "Timed out waiting for Twitch IRC authentication.".to_string(),
                                        },
                                    );
                                    auth_retried = false;
                                    break 'conn;
                                }
                                let mut remaining = VecDeque::with_capacity(pending.len());
                                while let Some(entry) = pending.pop_front() {
                                    if now >= entry.deadline {
                                        let _ = entry.tx.send(TwitchSendOutcome::Sent { message_id: None });
                                    } else {
                                        remaining.push_back(entry);
                                    }
                                }
                                pending = remaining;
                            }
                            cmd = cmd_rx.recv() => {
                                match cmd {
                                    Some(SenderCommand::Join(ch)) => {
                                        if joined_channels.insert(ch.clone()) && authenticated {
                                            let _ = writer.send(WsMessage::Text(format!("JOIN #{ch}\r\n").into())).await;
                                        }
                                    }
                                    Some(SenderCommand::Part(ch)) => {
                                        if joined_channels.remove(&ch) && authenticated {
                                            let _ = writer.send(WsMessage::Text(format!("PART #{ch}\r\n").into())).await;
                                        }
                                    }
                                    Some(SenderCommand::Send(req)) => {
                                        if !authenticated {
                                            buffered_sends.push_back(req);
                                        } else {
                                            if !joined_channels.contains(&req.channel) {
                                                joined_channels.insert(req.channel.clone());
                                                let _ = writer.send(WsMessage::Text(format!("JOIN #{}\r\n", req.channel).into())).await;
                                            }
                                            if writer.send(WsMessage::Text(req.line.into())).await.is_err() {
                                                let _ = req.outcome_tx.send(TwitchSendOutcome::Disconnected);
                                                break 'conn;
                                            }
                                            pending.push_back(PendingOutcome {
                                                channel: req.channel,
                                                deadline: Instant::now() + outcome_timeout,
                                                tx: req.outcome_tx,
                                            });
                                        }
                                    }
                                    None => {
                                        fail_all_pending(&mut pending);
                                        fail_all_buffered(&mut buffered_sends, TwitchSendOutcome::Disconnected);
                                        let _ = writer.close().await;
                                        return;
                                    }
                                }
                            }
                            frame = reader.next() => {
                                match frame {
                                    Some(Ok(WsMessage::Text(payload))) => {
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
                                                    let token = parsed.params.first().map(String::as_str).unwrap_or("tmi.twitch.tv");
                                                    if writer.send(WsMessage::Text(format!("PONG :{token}\r\n").into())).await.is_err() {
                                                        break 'conn;
                                                    }
                                                }
                                                "001" | "376" if !authenticated => {
                                                    authenticated = true;
                                                    auth_retried = false;
                                                    for ch in &joined_channels {
                                                        if writer.send(WsMessage::Text(format!("JOIN #{ch}\r\n").into())).await.is_err() {
                                                            break 'conn;
                                                        }
                                                    }
                                                    while let Some(req) = buffered_sends.pop_front() {
                                                        if !joined_channels.contains(&req.channel) {
                                                            joined_channels.insert(req.channel.clone());
                                                            let _ = writer.send(WsMessage::Text(format!("JOIN #{}\r\n", req.channel).into())).await;
                                                        }
                                                        if writer.send(WsMessage::Text(req.line.into())).await.is_err() {
                                                            let _ = req.outcome_tx.send(TwitchSendOutcome::Disconnected);
                                                            break 'conn;
                                                        }
                                                        pending.push_back(PendingOutcome {
                                                            channel: req.channel,
                                                            deadline: Instant::now() + outcome_timeout,
                                                            tx: req.outcome_tx,
                                                        });
                                                    }
                                                }
                                                "RECONNECT" => {
                                                    debug!(login = %login, "received Twitch IRC RECONNECT on sender socket");
                                                    reconnect_immediately = true;
                                                    break 'conn;
                                                }
                                                "USERSTATE" => {
                                                    if let Some(ch_raw) = parsed.channel() {
                                                        let ch = Platform::Twitch.normalize_channel_id(ch_raw);
                                                        let privileged = is_privileged_userstate(&parsed.tags);
                                                        limiter.lock().await.set_privileged(&ch, privileged);
                                                        {
                                                            let mut states = channel_states.lock().await;
                                                            let st = states
                                                                .entry((account_id.clone(), ch.clone()))
                                                                .or_default();
                                                            if let Some(c) = parsed.tag("color") {
                                                                st.color = Some(c.to_string());
                                                            }
                                                            if let Some(dn) = parsed.tag("display-name") {
                                                                st.display_name = Some(dn.to_string());
                                                            }
                                                            if let Some(b) = parsed.tag_raw("badges") {
                                                                st.badges_raw = (!b.is_empty()).then(|| b.to_string());
                                                            }
                                                        }
                                                        if let Some(msg_id) = parsed.tag("id") {
                                                            settle_pending(&mut pending, &ch, TwitchSendOutcome::Sent {
                                                                message_id: Some(msg_id.to_string()),
                                                            });
                                                        }
                                                    }
                                                }
                                                "NOTICE" => {
                                                    if let Some(auth_err) = extract_irc_auth_failure(&parsed) {
                                                        warn!(login = %login, reason = %auth_err, "Twitch sender IRC authentication failed");
                                                        if !auth_retried && twitch_auth.is_some() {
                                                            force_refresh_next = true;
                                                            auth_retried = true;
                                                            reconnect_immediately = true;
                                                            break 'conn;
                                                        }
                                                        let outcome = TwitchSendOutcome::Rejected {
                                                            code: "auth_failed".to_string(),
                                                            reason: auth_err,
                                                        };
                                                        fail_all_buffered(&mut buffered_sends, outcome.clone());
                                                        while let Some(entry) = pending.pop_front() {
                                                            let _ = entry.tx.send(outcome.clone());
                                                        }
                                                        auth_retried = false;
                                                        break 'conn;
                                                    }
                                                    if let Some(ch_raw) = parsed.channel()
                                                        && let Some(msg_id) = parsed.tag("msg-id")
                                                    {
                                                        let ch = Platform::Twitch.normalize_channel_id(ch_raw);
                                                        if HOLD_MSG_IDS.contains(&msg_id) {
                                                            settle_pending(&mut pending, &ch, TwitchSendOutcome::Held);
                                                        } else if let Some((_, reason)) = REJECT_MSG_IDS.iter().find(|(k, _)| *k == msg_id) {
                                                            settle_pending(&mut pending, &ch, TwitchSendOutcome::Rejected {
                                                                code: msg_id.to_string(),
                                                                reason: (*reason).to_string(),
                                                            });
                                                        } else {
                                                            let reason = parsed
                                                                .trailing()
                                                                .map(str::trim)
                                                                .filter(|s| !s.is_empty())
                                                                .unwrap_or(msg_id)
                                                                .to_string();
                                                            settle_pending(&mut pending, &ch, TwitchSendOutcome::Rejected {
                                                                code: msg_id.to_string(),
                                                                reason,
                                                            });
                                                        }
                                                    }
                                                }
                                                _ => {}
                                            }
                                        }
                                    }
                                    Some(Ok(WsMessage::Ping(p))) => {
                                        let _ = writer.send(WsMessage::Pong(p)).await;
                                    }
                                    Some(Ok(WsMessage::Close(_))) | None => break 'conn,
                                    Some(Err(err)) => {
                                        debug!(login = %login, error = %err, "Twitch sender WS error");
                                        break 'conn;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }

                    fail_all_pending(&mut pending);
                    if !force_refresh_next {
                        fail_all_buffered(&mut buffered_sends, TwitchSendOutcome::Disconnected);
                    }
                }
            }
            Err(err) => {
                debug!(login = %login, error = %err, "Twitch sender connect failed");
                if !force_refresh_next {
                    fail_all_buffered(&mut buffered_sends, TwitchSendOutcome::Disconnected);
                }
            }
        }

        if reconnect_immediately {
            continue;
        }

        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    fail_all_buffered(&mut buffered_sends, TwitchSendOutcome::Disconnected);
                    return;
                }
            }
            _ = tokio::time::sleep(Duration::from_secs(3)) => {}
        }
    }
}

async fn resolve_sender_access_token(
    accounts: &AccountStore,
    twitch_auth: Option<&TwitchAuth>,
    account_id: &str,
    force_refresh: bool,
) -> Result<String, NetError> {
    let tokens = accounts.get_tokens(account_id)?.ok_or_else(|| {
        NetError::AuthRequired(format!("no tokens stored for account {account_id}"))
    })?;
    let expiring_soon = tokens
        .expires_at
        .is_some_and(|exp| exp <= now_unix_secs() + 300);
    if force_refresh || expiring_soon {
        if let Some(auth) = twitch_auth {
            match auth.refresh_token(account_id).await {
                Ok(fresh) => return Ok(fresh),
                Err(err) if force_refresh => return Err(err),
                Err(err) => {
                    warn!(account_id, error = %err, "proactive Twitch token refresh failed; using stored token");
                }
            }
        } else if force_refresh {
            return Err(NetError::AuthRequired(
                "Twitch login authentication failed and token refresh is unavailable".to_string(),
            ));
        }
    }
    Ok(tokens.access_token)
}

pub(crate) fn extract_irc_auth_failure(parsed: &IrcMessage) -> Option<String> {
    if parsed.command != "NOTICE" {
        return None;
    }
    if parsed.params.first().map(String::as_str) != Some("*") {
        return None;
    }
    let trailing = parsed.trailing().unwrap_or("").trim();
    let lower = trailing.to_ascii_lowercase();
    if lower.contains("login authentication failed") || lower.contains("improperly formatted auth")
    {
        Some(trailing.to_string())
    } else {
        None
    }
}

fn is_privileged_userstate(tags: &HashMap<String, String>) -> bool {
    if tags.get("mod").map(String::as_str) == Some("1") {
        return true;
    }
    if let Some(badges) = tags.get("badges") {
        return badges.split(',').any(|b| {
            b.starts_with("broadcaster/") || b.starts_with("moderator/") || b.starts_with("vip/")
        });
    }
    false
}

fn settle_pending(
    pending: &mut VecDeque<PendingOutcome>,
    channel: &str,
    outcome: TwitchSendOutcome,
) {
    if let Some(pos) = pending.iter().position(|p| p.channel == channel)
        && let Some(entry) = pending.remove(pos)
    {
        let _ = entry.tx.send(outcome);
    }
}

fn fail_all_pending(pending: &mut VecDeque<PendingOutcome>) {
    while let Some(entry) = pending.pop_front() {
        let _ = entry.tx.send(TwitchSendOutcome::Disconnected);
    }
}

fn fail_all_buffered(buffered: &mut VecDeque<OutboundSendRequest>, outcome: TwitchSendOutcome) {
    while let Some(req) = buffered.pop_front() {
        let _ = req.outcome_tx.send(outcome.clone());
    }
}
