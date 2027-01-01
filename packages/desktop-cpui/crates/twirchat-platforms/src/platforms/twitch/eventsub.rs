use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use serde::Deserialize;
use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::{info, warn};
use url::Url;

use super::helix::{TwitchHelixClient, TwitchHelixCredentials};
use super::irc_reader::{
    close_ws_with_timeout, flush_ws_with_timeout, is_routine_ws_eof, jittered_duration,
};
use super::normalize::build_system_notice;
use crate::model::{ModerationAction, ModerationOutcome, NoticeKind, Platform, StreamStatus};
use crate::net::http::now_unix_ms;
use crate::platforms::events::{AutoModHeldEvent, PlatformRuntimeEvent, TwitchWhisperEvent};

const MAX_SEEN_IDS: usize = 2_000;
const INITIAL_RECONNECT_DELAY: Duration = Duration::from_secs(2);
const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(30);
const HEALTHY_UPTIME_FOR_BACKOFF_RESET: Duration = Duration::from_secs(15);
const RECONNECT_JITTER_FRACTION: f64 = 0.25;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Deserialize)]
struct EventSubEnvelope {
    metadata: EventSubMetadata,
    #[serde(default)]
    payload: EventSubPayload,
}

#[derive(Debug, Deserialize)]
struct EventSubMetadata {
    message_type: String,
    #[serde(default)]
    message_id: Option<String>,
    #[serde(default)]
    subscription_type: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct EventSubPayload {
    #[serde(default)]
    session: Option<EventSubSession>,
    #[serde(default)]
    event: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct EventSubSession {
    id: String,
    #[serde(default)]
    keepalive_timeout_seconds: Option<u64>,
    #[serde(default)]
    reconnect_url: Option<String>,
}

struct BoundedIdSet {
    set: HashSet<String>,
    order: VecDeque<String>,
    capacity: usize,
}

impl BoundedIdSet {
    fn new(capacity: usize) -> Self {
        Self {
            set: HashSet::with_capacity(capacity),
            order: VecDeque::with_capacity(capacity),
            capacity,
        }
    }

    fn insert(&mut self, id: String) -> bool {
        if !self.set.insert(id.clone()) {
            return false;
        }
        self.order.push_back(id);
        while self.order.len() > self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.set.remove(&oldest);
            }
        }
        true
    }
}

#[derive(Debug, Clone)]
pub struct EventSubWatchTarget {
    pub channel_slug: String,
    pub broadcaster_id: String,
}

pub struct TwitchEventSubClient {
    shutdown_tx: watch::Sender<bool>,
    watched: Arc<Mutex<HashMap<String, EventSubWatchTarget>>>,
    active_session: Arc<Mutex<Option<String>>>,
    subscriptions: Arc<Mutex<HashMap<String, Vec<String>>>>,
    helix: TwitchHelixClient,
    creds: TwitchHelixCredentials,
    task: Option<JoinHandle<()>>,
}

impl TwitchEventSubClient {
    pub fn spawn(
        ws_url: String,
        helix: TwitchHelixClient,
        creds: TwitchHelixCredentials,
        event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    ) -> Self {
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let watched = Arc::new(Mutex::new(HashMap::new()));
        let active_session = Arc::new(Mutex::new(None));
        let subscriptions = Arc::new(Mutex::new(HashMap::new()));

        let task = tokio::spawn(run_eventsub_loop(
            ws_url,
            helix.clone(),
            creds.clone(),
            watched.clone(),
            active_session.clone(),
            subscriptions.clone(),
            event_tx,
            shutdown_rx,
        ));

        Self {
            shutdown_tx,
            watched,
            active_session,
            subscriptions,
            helix,
            creds,
            task: Some(task),
        }
    }

    pub async fn watch_channel(&self, channel_slug: &str, broadcaster_id: &str) {
        let key = Platform::Twitch.normalize_channel_id(channel_slug);
        let target = EventSubWatchTarget {
            channel_slug: key.clone(),
            broadcaster_id: broadcaster_id.to_string(),
        };
        self.watched
            .lock()
            .await
            .insert(key.clone(), target.clone());

        if let Some(session_id) = self.active_session.lock().await.clone() {
            let ids =
                register_channel_subscriptions(&self.helix, &self.creds, &session_id, &target)
                    .await;
            self.subscriptions.lock().await.insert(key, ids);
        }
    }

    pub async fn unwatch_channel(&self, channel_slug: &str) {
        let key = Platform::Twitch.normalize_channel_id(channel_slug);
        self.watched.lock().await.remove(&key);
        if let Some(ids) = self.subscriptions.lock().await.remove(&key) {
            for sub_id in ids {
                let _ = self
                    .helix
                    .delete_eventsub_subscription(&self.creds, &sub_id)
                    .await;
            }
        }
    }

    pub async fn shutdown(mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }
}

impl Drop for TwitchEventSubClient {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_eventsub_loop(
    initial_ws_url: String,
    helix: TwitchHelixClient,
    creds: TwitchHelixCredentials,
    watched: Arc<Mutex<HashMap<String, EventSubWatchTarget>>>,
    active_session: Arc<Mutex<Option<String>>>,
    subscriptions: Arc<Mutex<HashMap<String, Vec<String>>>>,
    event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let expected_origin = Url::parse(&initial_ws_url)
        .ok()
        .map(|u| (u.scheme().to_string(), u.host_str().map(str::to_string)));
    let mut seen_ids = BoundedIdSet::new(MAX_SEEN_IDS);
    let mut next_url = initial_ws_url.clone();
    let mut migrating = false;
    let mut backoff = INITIAL_RECONNECT_DELAY;
    let mut reg_task: Option<JoinHandle<()>> = None;

    loop {
        if *shutdown_rx.borrow() {
            if let Some(task) = reg_task.take() {
                task.abort();
            }
            break;
        }

        let connect_res = {
            let connect_fut = tokio::time::timeout(CONNECT_TIMEOUT, connect_async(&next_url));
            tokio::pin!(connect_fut);
            tokio::select! {
                changed = shutdown_rx.changed() => {
                    if changed.is_err() || *shutdown_rx.borrow() {
                        if let Some(task) = reg_task.take() {
                            task.abort();
                        }
                        *active_session.lock().await = None;
                        return;
                    }
                    continue;
                }
                res = &mut connect_fut => res,
            }
        };

        let mut welcomed_at: Option<Instant> = None;

        match connect_res {
            Ok(Ok((ws_stream, _))) => {
                info!(url = %next_url, migrating, "Twitch EventSub WebSocket connected");
                let (mut writer, mut reader) = ws_stream.split();
                let mut keepalive_timeout = Duration::from_secs(15);
                let mut last_activity = Instant::now();
                let mut reconnect_target: Option<String> = None;

                let mut watchdog = tokio::time::interval(Duration::from_secs(1));
                watchdog.set_missed_tick_behavior(MissedTickBehavior::Delay);
                watchdog.tick().await;

                loop {
                    tokio::select! {
                        changed = shutdown_rx.changed() => {
                            if changed.is_err() || *shutdown_rx.borrow() {
                                if let Some(task) = reg_task.take() {
                                    task.abort();
                                }
                                close_ws_with_timeout(&mut writer, CLOSE_TIMEOUT).await;
                                *active_session.lock().await = None;
                                return;
                            }
                        }
                        _ = watchdog.tick() => {
                            if Instant::now().duration_since(last_activity) > keepalive_timeout {
                                warn!("Twitch EventSub keepalive expired; reconnecting");
                                break;
                            }
                        }
                        frame = reader.next() => {
                            match frame {
                                Some(Ok(WsMessage::Text(text))) => {
                                    last_activity = Instant::now();
                                    let Ok(env) = serde_json::from_str::<EventSubEnvelope>(&text) else {
                                        continue;
                                    };
                                    if let Some(mid) = env.metadata.message_id.clone()
                                        && !seen_ids.insert(mid)
                                    {
                                        continue;
                                    }
                                    match env.metadata.message_type.as_str() {
                                        "session_welcome" => {
                                            if let Some(session) = env.payload.session {
                                                welcomed_at = Some(Instant::now());
                                                let ka = session.keepalive_timeout_seconds.unwrap_or(10);
                                                keepalive_timeout = Duration::from_secs(ka + 2);
                                                *active_session.lock().await = Some(session.id.clone());

                                                if !migrating {
                                                    if let Some(prev) = reg_task.take() {
                                                        prev.abort();
                                                    }
                                                    subscriptions.lock().await.clear();
                                                    // Register subscriptions asynchronously so slow Helix HTTP
                                                    // calls never stall reader polling past keepalive_timeout.
                                                    let helix_c = helix.clone();
                                                    let creds_c = creds.clone();
                                                    let watched_c = Arc::clone(&watched);
                                                    let active_c = Arc::clone(&active_session);
                                                    let subs_c = Arc::clone(&subscriptions);
                                                    let session_id = session.id;
                                                    reg_task = Some(tokio::spawn(async move {
                                                        let _ = helix_c
                                                            .create_eventsub_subscription(
                                                                &creds_c,
                                                                "user.whisper.message",
                                                                "1",
                                                                serde_json::json!({ "user_id": creds_c.user_id }),
                                                                &session_id,
                                                            )
                                                            .await;
                                                        let targets: Vec<EventSubWatchTarget> =
                                                            watched_c.lock().await.values().cloned().collect();
                                                        for target in targets {
                                                            if active_c.lock().await.as_deref()
                                                                != Some(session_id.as_str())
                                                            {
                                                                return;
                                                            }
                                                            let ids = register_channel_subscriptions(
                                                                &helix_c,
                                                                &creds_c,
                                                                &session_id,
                                                                &target,
                                                            )
                                                            .await;
                                                            if active_c.lock().await.as_deref()
                                                                != Some(session_id.as_str())
                                                            {
                                                                return;
                                                            }
                                                            subs_c
                                                                .lock()
                                                                .await
                                                                .insert(target.channel_slug, ids);
                                                        }
                                                    }));
                                                }
                                                migrating = false;
                                            }
                                        }
                                        "session_keepalive" => {}
                                        "session_reconnect" => {
                                            if let Some(url_str) = env.payload.session.and_then(|s| s.reconnect_url)
                                                && is_valid_reconnect_url(&url_str, expected_origin.as_ref())
                                            {
                                                info!("Twitch EventSub requested seamless session_reconnect");
                                                reconnect_target = Some(url_str);
                                                break;
                                            }
                                        }
                                        "notification" => {
                                            if let (Some(sub_type), Some(event)) =
                                                (env.metadata.subscription_type.as_deref(), env.payload.event)
                                            {
                                                dispatch_eventsub_notification(sub_type, &event, &event_tx).await;
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                                Some(Ok(WsMessage::Ping(_)))
                                    if !flush_ws_with_timeout(&mut writer, WRITE_TIMEOUT).await =>
                                {
                                    warn!("Twitch EventSub Pong flush failed; reconnecting");
                                    break;
                                }
                                Some(Ok(WsMessage::Close(frame))) => {
                                    info!(close_frame = ?frame, "Twitch EventSub WS closed by server; reconnecting");
                                    break;
                                }
                                None => {
                                    info!("Twitch EventSub WS stream ended; reconnecting");
                                    break;
                                }
                                Some(Err(err)) => {
                                    if is_routine_ws_eof(&err) {
                                        info!(error = %err, "Twitch EventSub WS closed by peer; reconnecting");
                                    } else {
                                        warn!(error = %err, "Twitch EventSub WS error; reconnecting");
                                    }
                                    break;
                                }
                                _ => {}
                            }
                        }
                    }
                }

                if let Some(target_url) = reconnect_target {
                    backoff = INITIAL_RECONNECT_DELAY;
                    next_url = target_url;
                    migrating = true;
                    continue;
                }
            }
            Ok(Err(err)) => {
                warn!(error = %err, "Twitch EventSub connect failed");
            }
            Err(_elapsed) => {
                warn!(
                    timeout_secs = CONNECT_TIMEOUT.as_secs(),
                    "Twitch EventSub connect timed out"
                );
            }
        }

        if let Some(task) = reg_task.take() {
            task.abort();
        }
        *active_session.lock().await = None;
        next_url = initial_ws_url.clone();
        migrating = false;

        if welcomed_at.is_some_and(|t| t.elapsed() >= HEALTHY_UPTIME_FOR_BACKOFF_RESET) {
            backoff = INITIAL_RECONNECT_DELAY;
        }
        let sleep_dur = jittered_duration(backoff, RECONNECT_JITTER_FRACTION);
        backoff = (backoff * 2).min(MAX_RECONNECT_DELAY);

        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            _ = tokio::time::sleep(sleep_dur) => {}
        }
    }
}

fn is_valid_reconnect_url(url_str: &str, expected: Option<&(String, Option<String>)>) -> bool {
    let Ok(parsed) = Url::parse(url_str) else {
        return false;
    };
    let host = parsed.host_str();
    match expected {
        Some((scheme, expected_host)) => {
            if parsed.scheme() != scheme {
                return false;
            }
            if host.map(str::to_string) == *expected_host {
                return true;
            }
            // Twitch may redirect EventSub reconnects to regional `*.wss.twitch.tv` edges.
            scheme == "wss"
                && expected_host.as_deref() == Some("eventsub.wss.twitch.tv")
                && host.is_some_and(|h| h.ends_with(".wss.twitch.tv"))
        }
        None => {
            parsed.scheme() == "wss"
                && host.is_some_and(|h| {
                    h == "eventsub.wss.twitch.tv" || h.ends_with(".wss.twitch.tv")
                })
        }
    }
}

async fn register_channel_subscriptions(
    helix: &TwitchHelixClient,
    creds: &TwitchHelixCredentials,
    session_id: &str,
    target: &EventSubWatchTarget,
) -> Vec<String> {
    let bid = &target.broadcaster_id;
    let mod_id = &creds.user_id;
    let specs: Vec<(&str, &str, serde_json::Value)> = vec![
        (
            "automod.message.hold",
            "2",
            serde_json::json!({ "broadcaster_user_id": bid, "moderator_user_id": mod_id }),
        ),
        (
            "automod.message.update",
            "2",
            serde_json::json!({ "broadcaster_user_id": bid, "moderator_user_id": mod_id }),
        ),
        (
            "channel.moderate",
            "2",
            serde_json::json!({ "broadcaster_user_id": bid, "moderator_user_id": mod_id }),
        ),
        (
            "stream.online",
            "1",
            serde_json::json!({ "broadcaster_user_id": bid }),
        ),
        (
            "stream.offline",
            "1",
            serde_json::json!({ "broadcaster_user_id": bid }),
        ),
    ];

    let mut ids = Vec::new();
    for (sub_type, version, condition) in specs {
        if let Ok(sub) = helix
            .create_eventsub_subscription(creds, sub_type, version, condition, session_id)
            .await
        {
            ids.push(sub.id);
        }
    }
    ids
}

async fn dispatch_eventsub_notification(
    sub_type: &str,
    event: &serde_json::Value,
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
) {
    let str_field = |key: &str| -> String {
        event
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };

    match sub_type {
        "automod.message.hold" | "automod.message.update" => {
            let held = AutoModHeldEvent {
                channel_slug: str_field("broadcaster_user_login").to_lowercase(),
                channel_id: str_field("broadcaster_user_id"),
                message_id: str_field("message_id"),
                user_id: str_field("user_id"),
                user_login: str_field("user_login"),
                user_display_name: str_field("user_name"),
                text: event
                    .pointer("/message/text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                category: str_field("category"),
                level: event.get("level").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
                status: event
                    .get("status")
                    .and_then(|v| v.as_str())
                    .unwrap_or("pending")
                    .to_string(),
                reason: event
                    .get("reason")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                expires_at: event
                    .get("expires_at")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                timestamp_ms: now_unix_ms(),
            };
            let _ = event_tx
                .send(PlatformRuntimeEvent::AutoModHeld(Box::new(held)))
                .await;
        }
        "user.whisper.message" => {
            let whisper = TwitchWhisperEvent {
                whisper_id: str_field("whisper_id"),
                from_user_id: str_field("from_user_id"),
                from_user_login: str_field("from_user_login"),
                from_user_name: str_field("from_user_name"),
                to_user_id: str_field("to_user_id"),
                to_user_login: str_field("to_user_login"),
                to_user_name: str_field("to_user_name"),
                text: event
                    .pointer("/whisper/text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                timestamp_ms: now_unix_ms(),
            };
            let _ = event_tx
                .send(PlatformRuntimeEvent::Whisper(Box::new(whisper)))
                .await;
        }
        "channel.moderate" => {
            let channel = str_field("broadcaster_user_login").to_lowercase();
            let moderator = str_field("moderator_user_name");
            let action = str_field("action");
            match action.as_str() {
                "ban" => {
                    let target_id = event
                        .pointer("/ban/user_id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    let target_name = event
                        .pointer("/ban/user_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("user");
                    let _ = event_tx
                        .send(PlatformRuntimeEvent::Moderation(ModerationOutcome {
                            platform: Platform::Twitch,
                            channel_id: channel.clone(),
                            action: ModerationAction::Ban,
                            message_id: None,
                            target_user_id: target_id,
                            duration_seconds: None,
                        }))
                        .await;
                    let notice = build_system_notice(
                        &channel,
                        NoticeKind::Moderation,
                        format!("{moderator} banned {target_name}."),
                        None,
                        now_unix_ms(),
                    );
                    let _ = event_tx
                        .send(PlatformRuntimeEvent::Notice(Box::new(notice)))
                        .await;
                }
                "timeout" => {
                    let target_id = event
                        .pointer("/timeout/user_id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    let target_name = event
                        .pointer("/timeout/user_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("user");
                    let _ = event_tx
                        .send(PlatformRuntimeEvent::Moderation(ModerationOutcome {
                            platform: Platform::Twitch,
                            channel_id: channel.clone(),
                            action: ModerationAction::Timeout,
                            message_id: None,
                            target_user_id: target_id,
                            duration_seconds: None,
                        }))
                        .await;
                    let notice = build_system_notice(
                        &channel,
                        NoticeKind::Moderation,
                        format!("{moderator} timed out {target_name}."),
                        None,
                        now_unix_ms(),
                    );
                    let _ = event_tx
                        .send(PlatformRuntimeEvent::Notice(Box::new(notice)))
                        .await;
                }
                "delete" => {
                    let msg_id = event
                        .pointer("/delete/message_id")
                        .and_then(|v| v.as_str())
                        .map(str::to_string);
                    let target_name = event
                        .pointer("/delete/user_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("user");
                    let _ = event_tx
                        .send(PlatformRuntimeEvent::Moderation(ModerationOutcome {
                            platform: Platform::Twitch,
                            channel_id: channel.clone(),
                            action: ModerationAction::DeleteMessage,
                            message_id: msg_id,
                            target_user_id: None,
                            duration_seconds: None,
                        }))
                        .await;
                    let notice = build_system_notice(
                        &channel,
                        NoticeKind::Moderation,
                        format!("{moderator} deleted a message from {target_name}."),
                        None,
                        now_unix_ms(),
                    );
                    let _ = event_tx
                        .send(PlatformRuntimeEvent::Notice(Box::new(notice)))
                        .await;
                }
                _ => {}
            }
        }
        "stream.online" => {
            let channel = str_field("broadcaster_user_login").to_lowercase();
            let _ = event_tx
                .send(PlatformRuntimeEvent::StreamStatuses(vec![StreamStatus {
                    platform: Platform::Twitch,
                    channel_id: channel,
                    is_live: true,
                    title: String::new(),
                    category_id: None,
                    category_name: None,
                    viewer_count: None,
                }]))
                .await;
        }
        "stream.offline" => {
            let channel = str_field("broadcaster_user_login").to_lowercase();
            let _ = event_tx
                .send(PlatformRuntimeEvent::StreamStatuses(vec![StreamStatus {
                    platform: Platform::Twitch,
                    channel_id: channel,
                    is_live: false,
                    title: String::new(),
                    category_id: None,
                    category_name: None,
                    viewer_count: None,
                }]))
                .await;
        }
        _ => {}
    }
}
