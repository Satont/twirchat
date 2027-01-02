use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::Client;
use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};

use super::discovery::{DEFAULT_YOUTUBE_DATA_API_BASE, YouTubeDiscovery};
use super::innertube::{
    DEFAULT_YOUTUBE_WEB_ORIGIN, InnertubeBootstrap, InnertubeChatNormalizer, InnertubePollOutcome,
    YouTubeInnertubeClient, YouTubePublicStream,
};
use crate::model::{
    ConnectionMode, Platform, PlatformConnectionState, PlatformStatus, StreamStatus,
};
use crate::net::auth::YouTubeAuth;
use crate::net::backend_ws::BackendClient;
use crate::net::error::NetError;
use crate::net::http::{build_http_client, now_unix_secs};
use crate::platforms::events::PlatformRuntimeEvent;
use crate::store::AccountStore;

pub const DEFAULT_YOUTUBE_GRPC_ORIGIN: &str = "https://youtube.googleapis.com";

const YOUTUBE_MAX_MESSAGE_CHARS: usize = 200;
const OFFLINE_RECHECK_INTERVAL: Duration = Duration::from_secs(30);
const METADATA_REFRESH_INTERVAL: Duration = Duration::from_secs(20);
const MAX_BOOTSTRAP_RETRIES: usize = 3;
const MAX_REBOOTSTRAPS: usize = 2;
const MAX_POLL_FAILURES: usize = 6;
const MIN_LIVE_POLL_DELAY_MS: u64 = 400;
const MAX_LIVE_POLL_DELAY_MS: u64 = 15_000;

#[derive(Debug, Clone)]
pub struct YouTubeAdapterConfig {
    pub owner_id: String,
    pub channel_id_or_handle: String,
    pub account_id: Option<String>,
    pub web_origin: String,
    pub data_api_base: String,
    pub grpc_origin: String,
}

impl YouTubeAdapterConfig {
    pub fn new(owner_id: String, channel_id_or_handle: String, account_id: Option<String>) -> Self {
        Self {
            owner_id,
            channel_id_or_handle,
            account_id,
            web_origin: DEFAULT_YOUTUBE_WEB_ORIGIN.to_string(),
            data_api_base: DEFAULT_YOUTUBE_DATA_API_BASE.to_string(),
            grpc_origin: DEFAULT_YOUTUBE_GRPC_ORIGIN.to_string(),
        }
    }
}

#[derive(Debug, Clone)]
struct ActiveYouTubeBroadcast {
    video_id: String,
    channel_id: Option<String>,
    live_chat_id: Option<String>,
}

#[derive(Clone)]
pub struct YouTubeActionHandle {
    active_broadcast: Arc<Mutex<Option<ActiveYouTubeBroadcast>>>,
    data_api_base: String,
    accounts: AccountStore,
    auth: Option<YouTubeAuth>,
    http: Client,
}

impl YouTubeActionHandle {
    /// Lazily resolves and caches `activeLiveChatId` for the current Innertube-discovered
    /// `video_id` using `videos.list` (1 YouTube Data API v3 quota unit).
    async fn resolve_active_live_chat_id(
        &self,
        account_id: &str,
    ) -> Result<(String, String), NetError> {
        let (video_id, cached_live_chat_id) = {
            let guard = self.active_broadcast.lock().await;
            let Some(active) = guard.as_ref() else {
                return Err(NetError::NotFound(
                    "YouTube live chat is not active".to_string(),
                ));
            };
            (active.video_id.clone(), active.live_chat_id.clone())
        };

        let mut token =
            resolve_youtube_token(&self.accounts, self.auth.as_ref(), account_id, false).await?;

        if let Some(live_chat_id) = cached_live_chat_id {
            return Ok((live_chat_id, token));
        }

        let discovery = YouTubeDiscovery::new(Some(self.data_api_base.clone()))?;
        let resolved = match discovery
            .resolve_live_chat_id_for_video(&video_id, &token)
            .await
        {
            Ok(id) => id,
            Err(NetError::AuthRequired(_)) if self.auth.is_some() => {
                token = resolve_youtube_token(&self.accounts, self.auth.as_ref(), account_id, true)
                    .await?;
                discovery
                    .resolve_live_chat_id_for_video(&video_id, &token)
                    .await?
            }
            Err(err) => return Err(err),
        };

        {
            let mut guard = self.active_broadcast.lock().await;
            if let Some(active) = guard.as_mut()
                && active.video_id == video_id
            {
                active.live_chat_id = Some(resolved.clone());
            }
        }

        Ok((resolved, token))
    }

    /// Sends a live chat text message via `POST .../liveChat/messages?part=snippet`.
    pub async fn send_message(&self, account_id: &str, text: &str) -> Result<String, NetError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(NetError::InvalidArgument(
                "YouTube message cannot be empty".to_string(),
            ));
        }
        if trimmed.chars().count() > YOUTUBE_MAX_MESSAGE_CHARS {
            return Err(NetError::InvalidArgument(format!(
                "YouTube messages are limited to {YOUTUBE_MAX_MESSAGE_CHARS} characters"
            )));
        }

        let (live_chat_id, mut token) = self.resolve_active_live_chat_id(account_id).await?;
        let url = format!("{}/liveChat/messages?part=snippet", self.data_api_base);
        let body = serde_json::json!({
            "snippet": {
                "liveChatId": live_chat_id,
                "type": "textMessageEvent",
                "textMessageDetails": { "messageText": trimmed }
            }
        });

        let mut resp = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {token}"))
            .json(&body)
            .send()
            .await?;

        if resp.status().as_u16() == 401 && self.auth.is_some() {
            token =
                resolve_youtube_token(&self.accounts, self.auth.as_ref(), account_id, true).await?;
            resp = self
                .http
                .post(&url)
                .header("Authorization", format!("Bearer {token}"))
                .json(&body)
                .send()
                .await?;
        }

        let status = resp.status();
        let resp_text = resp.text().await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: resp_text,
            });
        }
        let parsed: serde_json::Value = serde_json::from_str(&resp_text)?;
        Ok(parsed
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string())
    }

    /// Deletes a live chat message via `DELETE .../liveChat/messages?id=<id>`.
    pub async fn delete_message(&self, account_id: &str, message_id: &str) -> Result<(), NetError> {
        let raw_id = message_id
            .trim()
            .strip_prefix("youtube:")
            .unwrap_or(message_id.trim());
        if raw_id.is_empty() {
            return Err(NetError::InvalidArgument(
                "YouTube message ID cannot be empty".to_string(),
            ));
        }

        let mut token =
            resolve_youtube_token(&self.accounts, self.auth.as_ref(), account_id, false).await?;
        let url = format!(
            "{}/liveChat/messages?id={}",
            self.data_api_base,
            urlencoding::encode(raw_id)
        );

        let mut resp = self
            .http
            .delete(&url)
            .header("Authorization", format!("Bearer {token}"))
            .send()
            .await?;

        if resp.status().as_u16() == 401 && self.auth.is_some() {
            token =
                resolve_youtube_token(&self.accounts, self.auth.as_ref(), account_id, true).await?;
            resp = self
                .http
                .delete(&url)
                .header("Authorization", format!("Bearer {token}"))
                .send()
                .await?;
        }

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        Ok(())
    }

    /// Bans or times out a user in the active YouTube live chat via `POST .../liveChat/bans`.
    pub async fn ban_user(
        &self,
        account_id: &str,
        target_channel_id: &str,
        duration_seconds: Option<u32>,
    ) -> Result<String, NetError> {
        let target = target_channel_id.trim();
        if target.is_empty() {
            return Err(NetError::InvalidArgument(
                "YouTube target channel ID cannot be empty".to_string(),
            ));
        }

        let (live_chat_id, mut token) = self.resolve_active_live_chat_id(account_id).await?;
        let url = format!("{}/liveChat/bans?part=snippet", self.data_api_base);
        let mut snippet = serde_json::json!({
            "liveChatId": live_chat_id,
            "type": if duration_seconds.is_some() { "temporary" } else { "permanent" },
            "bannedUserDetails": { "channelId": target },
        });
        if let Some(secs) = duration_seconds
            && let Some(obj) = snippet.as_object_mut()
        {
            obj.insert("banDurationSeconds".to_string(), serde_json::json!(secs));
        }
        let body = serde_json::json!({ "snippet": snippet });

        let mut resp = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {token}"))
            .json(&body)
            .send()
            .await?;

        if resp.status().as_u16() == 401 && self.auth.is_some() {
            token =
                resolve_youtube_token(&self.accounts, self.auth.as_ref(), account_id, true).await?;
            resp = self
                .http
                .post(&url)
                .header("Authorization", format!("Bearer {token}"))
                .json(&body)
                .send()
                .await?;
        }

        let status = resp.status();
        let resp_text = resp.text().await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: resp_text,
            });
        }
        let parsed: serde_json::Value = serde_json::from_str(&resp_text)?;
        Ok(parsed
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string())
    }
}

pub struct YouTubeAdapter {
    shutdown_tx: watch::Sender<bool>,
    actions: YouTubeActionHandle,
    task: Option<JoinHandle<()>>,
}

impl YouTubeAdapter {
    pub fn spawn(
        config: YouTubeAdapterConfig,
        accounts: AccountStore,
        auth: Option<YouTubeAuth>,
        _backend: Option<BackendClient>,
        event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    ) -> Result<Self, NetError> {
        let http = build_http_client()?;
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let active_broadcast = Arc::new(Mutex::new(None));
        let data_api_base = config.data_api_base.trim_end_matches('/').to_string();

        let task = tokio::spawn(run_youtube_adapter(
            config,
            active_broadcast.clone(),
            event_tx,
            shutdown_rx,
        ));

        Ok(Self {
            shutdown_tx,
            actions: YouTubeActionHandle {
                active_broadcast,
                data_api_base,
                accounts,
                auth,
                http,
            },
            task: Some(task),
        })
    }

    pub fn action_handle(&self) -> YouTubeActionHandle {
        self.actions.clone()
    }

    pub async fn active_video_id(&self) -> Option<String> {
        self.actions
            .active_broadcast
            .lock()
            .await
            .as_ref()
            .map(|b| b.video_id.clone())
    }

    pub async fn active_live_chat_id(&self) -> Option<String> {
        self.actions
            .active_broadcast
            .lock()
            .await
            .as_ref()
            .and_then(|b| b.live_chat_id.clone())
    }

    pub async fn send_message(&self, account_id: &str, text: &str) -> Result<String, NetError> {
        self.actions.send_message(account_id, text).await
    }

    pub async fn delete_message(&self, account_id: &str, message_id: &str) -> Result<(), NetError> {
        self.actions.delete_message(account_id, message_id).await
    }

    pub async fn ban_user(
        &self,
        account_id: &str,
        target_channel_id: &str,
        duration_seconds: Option<u32>,
    ) -> Result<String, NetError> {
        self.actions
            .ban_user(account_id, target_channel_id, duration_seconds)
            .await
    }

    pub async fn disconnect(mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(task) = self.task.take() {
            let _ = task.await;
        }
    }

    pub fn stop_now(&self) {
        let _ = self.shutdown_tx.send(true);
    }
}

impl Drop for YouTubeAdapter {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
    }
}

async fn run_youtube_adapter(
    config: YouTubeAdapterConfig,
    active_broadcast: Arc<Mutex<Option<ActiveYouTubeBroadcast>>>,
    event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let channel_key = Platform::YouTube.normalize_channel_slug(&config.channel_id_or_handle);
    let mode = if config.account_id.is_some() {
        ConnectionMode::Authenticated
    } else {
        ConnectionMode::Anonymous
    };

    let innertube = match YouTubeInnertubeClient::new(Some(config.web_origin.clone())) {
        Ok(client) => client,
        Err(err) => {
            emit_youtube_status(
                &event_tx,
                &config.owner_id,
                &channel_key,
                None,
                PlatformStatus::Error,
                mode,
                Some(err.to_string()),
            )
            .await;
            return;
        }
    };

    let mut resolve_failures: u32 = 0;

    loop {
        if *shutdown_rx.borrow() {
            break;
        }

        emit_youtube_status(
            &event_tx,
            &config.owner_id,
            &channel_key,
            None,
            PlatformStatus::Connecting,
            mode,
            None,
        )
        .await;

        let stream = match innertube.resolve_live_stream(&channel_key).await {
            Ok(s) => {
                resolve_failures = 0;
                s
            }
            Err(err) => {
                resolve_failures = resolve_failures.saturating_add(1);
                let backoff = Duration::from_secs(
                    2u64.saturating_mul(1u64 << resolve_failures.saturating_sub(1).min(4)),
                )
                .min(Duration::from_secs(30));
                warn!(channel = %channel_key, error = %err, "YouTube public live discovery failed");
                emit_youtube_status(
                    &event_tx,
                    &config.owner_id,
                    &channel_key,
                    None,
                    PlatformStatus::Error,
                    mode,
                    Some(err.to_string()),
                )
                .await;
                if wait_or_shutdown(&mut shutdown_rx, backoff).await {
                    break;
                }
                continue;
            }
        };

        let Some(video_id) = stream.video_id.clone().filter(|_| stream.is_live) else {
            *active_broadcast.lock().await = None;
            let _ = event_tx
                .send(PlatformRuntimeEvent::StreamStatuses(vec![
                    stream.stream_status(&channel_key),
                ]))
                .await;
            emit_youtube_status(
                &event_tx,
                &config.owner_id,
                &channel_key,
                stream.channel_id.as_deref(),
                PlatformStatus::Disconnected,
                mode,
                Some("Channel is offline".to_string()),
            )
            .await;
            if wait_or_shutdown(&mut shutdown_rx, OFFLINE_RECHECK_INTERVAL).await {
                break;
            }
            continue;
        };

        set_active_broadcast(&active_broadcast, &video_id, stream.channel_id.clone()).await;

        let mut current_status = stream.stream_status(&channel_key);
        let _ = event_tx
            .send(PlatformRuntimeEvent::StreamStatuses(vec![
                current_status.clone(),
            ]))
            .await;

        let bootstrap = match bootstrap_with_retries(&innertube, &video_id, &mut shutdown_rx).await
        {
            BootstrapAttempt::Ready(boot) => boot,
            BootstrapAttempt::Shutdown => break,
            BootstrapAttempt::Unavailable(detail) => {
                *active_broadcast.lock().await = None;
                emit_youtube_status(
                    &event_tx,
                    &config.owner_id,
                    &channel_key,
                    stream.channel_id.as_deref(),
                    PlatformStatus::Disconnected,
                    mode,
                    Some(detail),
                )
                .await;
                if wait_or_shutdown(&mut shutdown_rx, OFFLINE_RECHECK_INTERVAL).await {
                    break;
                }
                continue;
            }
        };

        info!(
            channel = %channel_key,
            video_id = %video_id,
            "connected to YouTube live chat via direct Innertube"
        );
        emit_youtube_status(
            &event_tx,
            &config.owner_id,
            &channel_key,
            stream.channel_id.as_deref(),
            PlatformStatus::Connected,
            mode,
            None,
        )
        .await;

        let outcome = run_innertube_chat_loop(
            &innertube,
            &config.owner_id,
            &channel_key,
            &stream,
            &video_id,
            bootstrap,
            mode,
            &mut current_status,
            &event_tx,
            &mut shutdown_rx,
        )
        .await;

        match outcome {
            ChatLoopOutcome::Shutdown => break,
            ChatLoopOutcome::Ended => {
                *active_broadcast.lock().await = None;
                current_status.is_live = false;
                current_status.viewer_count = None;
                let _ = event_tx
                    .send(PlatformRuntimeEvent::StreamStatuses(vec![current_status]))
                    .await;
                emit_youtube_status(
                    &event_tx,
                    &config.owner_id,
                    &channel_key,
                    stream.channel_id.as_deref(),
                    PlatformStatus::Disconnected,
                    mode,
                    Some("YouTube live chat ended".to_string()),
                )
                .await;
                if wait_or_shutdown(&mut shutdown_rx, OFFLINE_RECHECK_INTERVAL).await {
                    break;
                }
            }
            ChatLoopOutcome::RefreshRequired => {
                if wait_or_shutdown(&mut shutdown_rx, Duration::from_secs(3)).await {
                    break;
                }
            }
        }
    }

    *active_broadcast.lock().await = None;
    emit_youtube_status(
        &event_tx,
        &config.owner_id,
        &channel_key,
        None,
        PlatformStatus::Disconnected,
        mode,
        None,
    )
    .await;
}

enum BootstrapAttempt {
    Ready(InnertubeBootstrap),
    Unavailable(String),
    Shutdown,
}

async fn bootstrap_with_retries(
    innertube: &YouTubeInnertubeClient,
    video_id: &str,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> BootstrapAttempt {
    const BACKOFFS: [Duration; MAX_BOOTSTRAP_RETRIES] = [
        Duration::from_secs(1),
        Duration::from_secs(3),
        Duration::from_secs(10),
    ];

    for (attempt, delay) in BACKOFFS.iter().enumerate() {
        if *shutdown_rx.borrow() {
            return BootstrapAttempt::Shutdown;
        }
        match innertube.bootstrap_live_chat(video_id).await {
            Ok(boot) => return BootstrapAttempt::Ready(boot),
            Err(NetError::NotFound(msg)) => return BootstrapAttempt::Unavailable(msg),
            Err(err) => {
                debug!(
                    video_id = %video_id,
                    attempt = attempt + 1,
                    error = %err,
                    "YouTube live chat page bootstrap failed"
                );
                if attempt + 1 >= MAX_BOOTSTRAP_RETRIES {
                    return BootstrapAttempt::Unavailable(err.to_string());
                }
                if wait_or_shutdown(shutdown_rx, *delay).await {
                    return BootstrapAttempt::Shutdown;
                }
            }
        }
    }

    BootstrapAttempt::Unavailable("YouTube live chat bootstrap failed".to_string())
}

enum ChatLoopOutcome {
    Ended,
    RefreshRequired,
    Shutdown,
}

#[allow(clippy::too_many_arguments)]
async fn run_innertube_chat_loop(
    innertube: &YouTubeInnertubeClient,
    owner_id: &str,
    channel_key: &str,
    stream: &YouTubePublicStream,
    video_id: &str,
    mut bootstrap: InnertubeBootstrap,
    mode: ConnectionMode,
    current_status: &mut StreamStatus,
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> ChatLoopOutcome {
    let mut normalizer = InnertubeChatNormalizer::new(channel_key.to_string());
    let mut continuation = bootstrap.continuation.clone();
    let mut click_tracking = bootstrap.click_tracking_params.clone();
    let mut first_batch = true;
    let mut rebootstrap_count: usize = 0;
    let mut transient_failures: usize = 0;
    let mut next_metadata_refresh = Instant::now() + METADATA_REFRESH_INTERVAL;
    let mut connected = true;

    loop {
        if *shutdown_rx.borrow() {
            return ChatLoopOutcome::Shutdown;
        }

        let poll_res = tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    return ChatLoopOutcome::Shutdown;
                }
                continue;
            }
            res = innertube.fetch_live_chat(&bootstrap, &continuation, click_tracking.as_deref()) => res,
        };

        match poll_res {
            InnertubePollOutcome::Page { payload } => {
                transient_failures = 0;
                rebootstrap_count = 0;
                if !connected {
                    connected = true;
                    emit_youtube_status(
                        event_tx,
                        owner_id,
                        channel_key,
                        stream.channel_id.as_deref(),
                        PlatformStatus::Connected,
                        mode,
                        None,
                    )
                    .await;
                }

                let (batch, meta) = normalizer.normalize_page(&payload);
                emit_youtube_batch(batch, first_batch, event_tx).await;
                first_batch = false;

                if meta.ended {
                    return ChatLoopOutcome::Ended;
                }
                let Some(next_cont) = meta.next_continuation else {
                    return ChatLoopOutcome::Ended;
                };
                continuation = next_cont;
                if meta.click_tracking_params.is_some() {
                    click_tracking = meta.click_tracking_params;
                }

                // Periodically refresh stream title and concurrent viewer count at 0 API quota.
                if Instant::now() >= next_metadata_refresh {
                    let mut next_interval = METADATA_REFRESH_INTERVAL;
                    if let Ok(update) = innertube.fetch_updated_metadata(&bootstrap, video_id).await
                    {
                        let mut changed = false;
                        if let Some(viewers) = update.viewer_count
                            && current_status.viewer_count != Some(viewers)
                        {
                            current_status.viewer_count = Some(viewers);
                            changed = true;
                        }
                        if let Some(title) = update.title
                            && current_status.title != title
                        {
                            current_status.title = title;
                            changed = true;
                        }
                        if changed {
                            let _ = event_tx
                                .send(PlatformRuntimeEvent::StreamStatuses(vec![
                                    current_status.clone(),
                                ]))
                                .await;
                        }
                        if let Some(ms) = update.next_timeout_ms {
                            next_interval = Duration::from_millis(ms).max(Duration::from_secs(10));
                        }
                    }
                    next_metadata_refresh = Instant::now() + next_interval;
                }

                let poll_delay = Duration::from_millis(
                    meta.timeout_ms
                        .clamp(MIN_LIVE_POLL_DELAY_MS, MAX_LIVE_POLL_DELAY_MS),
                );
                if wait_or_shutdown(shutdown_rx, poll_delay).await {
                    return ChatLoopOutcome::Shutdown;
                }
            }
            InnertubePollOutcome::Ended => {
                return ChatLoopOutcome::Ended;
            }
            InnertubePollOutcome::RateLimited {
                retry_after,
                detail,
            } => {
                connected = false;
                warn!(channel = %channel_key, delay_secs = retry_after.as_secs(), detail = %detail, "YouTube live chat rate limited");
                emit_youtube_status(
                    event_tx,
                    owner_id,
                    channel_key,
                    stream.channel_id.as_deref(),
                    PlatformStatus::Connecting,
                    mode,
                    Some(detail),
                )
                .await;
                if wait_or_shutdown(shutdown_rx, retry_after).await {
                    return ChatLoopOutcome::Shutdown;
                }
            }
            InnertubePollOutcome::RebootstrapRequired(detail) => {
                connected = false;
                rebootstrap_count += 1;
                debug!(
                    channel = %channel_key,
                    rebootstrap_count,
                    detail = %detail,
                    "YouTube live chat requires re-bootstrap"
                );
                emit_youtube_status(
                    event_tx,
                    owner_id,
                    channel_key,
                    stream.channel_id.as_deref(),
                    PlatformStatus::Connecting,
                    mode,
                    Some(detail),
                )
                .await;
                if rebootstrap_count > MAX_REBOOTSTRAPS {
                    return ChatLoopOutcome::RefreshRequired;
                }
                match bootstrap_with_retries(innertube, video_id, shutdown_rx).await {
                    BootstrapAttempt::Ready(fresh) => {
                        continuation = fresh.continuation.clone();
                        click_tracking = fresh.click_tracking_params.clone();
                        bootstrap = fresh;
                    }
                    BootstrapAttempt::Unavailable(_) => return ChatLoopOutcome::RefreshRequired,
                    BootstrapAttempt::Shutdown => return ChatLoopOutcome::Shutdown,
                }
            }
            InnertubePollOutcome::TransientError(detail) => {
                connected = false;
                transient_failures += 1;
                warn!(
                    channel = %channel_key,
                    failures = transient_failures,
                    detail = %detail,
                    "YouTube live chat poll failed"
                );
                emit_youtube_status(
                    event_tx,
                    owner_id,
                    channel_key,
                    stream.channel_id.as_deref(),
                    PlatformStatus::Connecting,
                    mode,
                    Some(detail),
                )
                .await;
                if transient_failures > MAX_POLL_FAILURES {
                    return ChatLoopOutcome::RefreshRequired;
                }
                let backoff = Duration::from_secs(
                    1u64.saturating_mul(1u64 << transient_failures.saturating_sub(1).min(5)),
                )
                .min(Duration::from_secs(30));
                if wait_or_shutdown(shutdown_rx, backoff).await {
                    return ChatLoopOutcome::Shutdown;
                }
            }
        }
    }
}

async fn set_active_broadcast(
    slot: &Arc<Mutex<Option<ActiveYouTubeBroadcast>>>,
    video_id: &str,
    channel_id: Option<String>,
) {
    let mut guard = slot.lock().await;
    if let Some(existing) = guard.as_mut()
        && existing.video_id == video_id
    {
        if existing.channel_id.is_none() {
            existing.channel_id = channel_id;
        }
        return;
    }
    *guard = Some(ActiveYouTubeBroadcast {
        video_id: video_id.to_string(),
        channel_id,
        live_chat_id: None,
    });
}

async fn wait_or_shutdown(shutdown_rx: &mut watch::Receiver<bool>, delay: Duration) -> bool {
    tokio::select! {
        changed = shutdown_rx.changed() => changed.is_err() || *shutdown_rx.borrow(),
        _ = tokio::time::sleep(delay) => *shutdown_rx.borrow(),
    }
}

async fn emit_youtube_batch(
    batch: super::normalize::YouTubeChatBatch,
    is_historical: bool,
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
) {
    if !batch.messages.is_empty() {
        if is_historical {
            // Historical join backlog skips live highlight sounds/alerts.
            let _ = event_tx
                .send(PlatformRuntimeEvent::ChatBatch(batch.messages))
                .await;
        } else {
            for msg in batch.messages {
                let _ = event_tx
                    .send(PlatformRuntimeEvent::ChatMessage(Box::new(msg)))
                    .await;
            }
        }
    }
    if !is_historical {
        for ev in batch.events {
            let _ = event_tx
                .send(PlatformRuntimeEvent::ChatEvent(Box::new(ev)))
                .await;
        }
    }
    for m in batch.moderation {
        let _ = event_tx.send(PlatformRuntimeEvent::Moderation(m)).await;
    }
}

async fn resolve_youtube_token(
    accounts: &AccountStore,
    auth: Option<&YouTubeAuth>,
    account_id: &str,
    force_refresh: bool,
) -> Result<String, NetError> {
    let tokens = accounts.get_tokens(account_id)?.ok_or_else(|| {
        NetError::AuthRequired(format!("no stored YouTube tokens for {account_id}"))
    })?;
    let expiring = tokens
        .expires_at
        .is_some_and(|exp| exp <= now_unix_secs() + 120);
    if (force_refresh || expiring)
        && let Some(a) = auth
    {
        return a.refresh_token(account_id).await;
    }
    Ok(tokens.access_token)
}

async fn emit_youtube_status(
    tx: &mpsc::Sender<PlatformRuntimeEvent>,
    owner_id: &str,
    channel_key: &str,
    resolved_channel_id: Option<&str>,
    status: PlatformStatus,
    mode: ConnectionMode,
    error: Option<String>,
) {
    let _ = tx
        .send(PlatformRuntimeEvent::ConnectionState {
            owner_id: owner_id.to_string(),
            platform: Platform::YouTube,
            channel_slug: channel_key.to_string(),
            state: PlatformConnectionState {
                platform: Platform::YouTube,
                status,
                error,
                mode,
                channel_login: Some(channel_key.to_string()),
                channel_id: resolved_channel_id
                    .map(str::to_string)
                    .or_else(|| Some(channel_key.to_string())),
            },
        })
        .await;
}
