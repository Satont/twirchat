use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::Client;
use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{debug, info, warn};
use uuid::Uuid;

use super::discovery::{DEFAULT_YOUTUBE_DATA_API_BASE, YouTubeDiscovery};
use super::normalize::YouTubeChatNormalizer;
use super::proto::{
    LiveChatMessageListRequest, LiveChatMessageListResponse, YOUTUBE_STREAM_LIST_PATH,
    decode_stream_list_response, drain_grpc_frames, encode_grpc_frame, encode_stream_list_request,
};
use crate::model::{
    ConnectionMode, ModerationOutcome, NormalizedChatMessage, NormalizedEvent, Platform,
    PlatformConnectionState, PlatformStatus,
};
use crate::net::auth::YouTubeAuth;
use crate::net::backend_ws::{BackendClient, BackendToDesktopMessage};
use crate::net::error::NetError;
use crate::net::http::{build_http_client, now_unix_secs};
use crate::platforms::events::PlatformRuntimeEvent;
use crate::store::AccountStore;

pub const DEFAULT_YOUTUBE_GRPC_ORIGIN: &str = "https://youtube.googleapis.com";

#[derive(Debug, Clone)]
pub struct YouTubeAdapterConfig {
    pub owner_id: String,
    pub channel_id_or_handle: String,
    pub account_id: Option<String>,
    pub data_api_base: String,
    pub grpc_origin: String,
}

impl YouTubeAdapterConfig {
    pub fn new(owner_id: String, channel_id_or_handle: String, account_id: Option<String>) -> Self {
        Self {
            owner_id,
            channel_id_or_handle,
            account_id,
            data_api_base: DEFAULT_YOUTUBE_DATA_API_BASE.to_string(),
            grpc_origin: DEFAULT_YOUTUBE_GRPC_ORIGIN.to_string(),
        }
    }
}

pub struct YouTubeAdapter {
    shutdown_tx: watch::Sender<bool>,
    active_live_chat_id: Arc<Mutex<Option<String>>>,
    data_api_base: String,
    accounts: AccountStore,
    auth: Option<YouTubeAuth>,
    http: Client,
    task: Option<JoinHandle<()>>,
}

impl YouTubeAdapter {
    pub fn spawn(
        config: YouTubeAdapterConfig,
        accounts: AccountStore,
        auth: Option<YouTubeAuth>,
        backend: Option<BackendClient>,
        event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    ) -> Result<Self, NetError> {
        let http = build_http_client()?;
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let active_live_chat_id = Arc::new(Mutex::new(None));
        let data_api_base = config.data_api_base.trim_end_matches('/').to_string();

        let task = tokio::spawn(run_youtube_adapter(
            config,
            accounts.clone(),
            auth.clone(),
            backend,
            active_live_chat_id.clone(),
            http.clone(),
            event_tx,
            shutdown_rx,
        ));

        Ok(Self {
            shutdown_tx,
            active_live_chat_id,
            data_api_base,
            accounts,
            auth,
            http,
            task: Some(task),
        })
    }

    pub async fn active_live_chat_id(&self) -> Option<String> {
        self.active_live_chat_id.lock().await.clone()
    }

    /// Sends a live chat text message via `POST .../liveChat/messages?part=snippet`.
    pub async fn send_message(&self, account_id: &str, text: &str) -> Result<String, NetError> {
        if text.trim().is_empty() {
            return Err(NetError::InvalidArgument(
                "YouTube message cannot be empty".to_string(),
            ));
        }
        let live_chat_id = self
            .active_live_chat_id
            .lock()
            .await
            .clone()
            .ok_or_else(|| NetError::NotFound("YouTube live chat is not active".to_string()))?;

        let mut token =
            resolve_youtube_token(&self.accounts, self.auth.as_ref(), account_id, false).await?;
        let url = format!("{}/liveChat/messages?part=snippet", self.data_api_base);
        let body = serde_json::json!({
            "snippet": {
                "liveChatId": live_chat_id,
                "type": "textMessageEvent",
                "textMessageDetails": { "messageText": text }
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

#[allow(clippy::too_many_arguments)]
async fn run_youtube_adapter(
    config: YouTubeAdapterConfig,
    accounts: AccountStore,
    auth: Option<YouTubeAuth>,
    backend: Option<BackendClient>,
    live_chat_slot: Arc<Mutex<Option<String>>>,
    http: Client,
    event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    shutdown_rx: watch::Receiver<bool>,
) {
    let channel_key = Platform::YouTube.normalize_channel_slug(&config.channel_id_or_handle);
    if let Some(account_id) = config.account_id.clone() {
        run_authenticated_youtube(
            config,
            channel_key,
            account_id,
            accounts,
            auth,
            live_chat_slot,
            http,
            event_tx,
            shutdown_rx,
        )
        .await;
    } else if let Some(backend) = backend {
        run_anonymous_backend_relay(config, channel_key, backend, event_tx, shutdown_rx).await;
    } else {
        emit_youtube_status(
            &event_tx,
            &config.owner_id,
            &channel_key,
            PlatformStatus::Error,
            ConnectionMode::Anonymous,
            Some(
                "Sign in to YouTube or connect to TwirChat backend to read YouTube chat."
                    .to_string(),
            ),
        )
        .await;
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_authenticated_youtube(
    config: YouTubeAdapterConfig,
    channel_key: String,
    account_id: String,
    accounts: AccountStore,
    auth: Option<YouTubeAuth>,
    live_chat_slot: Arc<Mutex<Option<String>>>,
    http: Client,
    event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let Ok(discovery) = YouTubeDiscovery::new(Some(config.data_api_base.clone())) else {
        return;
    };
    let mut retries: u32 = 0;

    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        emit_youtube_status(
            &event_tx,
            &config.owner_id,
            &channel_key,
            PlatformStatus::Connecting,
            ConnectionMode::Authenticated,
            None,
        )
        .await;

        let token = match resolve_youtube_token(&accounts, auth.as_ref(), &account_id, false).await
        {
            Ok(t) => t,
            Err(err) => {
                emit_youtube_status(
                    &event_tx,
                    &config.owner_id,
                    &channel_key,
                    PlatformStatus::Error,
                    ConnectionMode::Authenticated,
                    Some(err.to_string()),
                )
                .await;
                break;
            }
        };

        match discovery.discover_live_chat(&channel_key, &token).await {
            Ok(broadcast) => {
                *live_chat_slot.lock().await = Some(broadcast.live_chat_id.clone());
                let _ = event_tx
                    .send(PlatformRuntimeEvent::StreamStatuses(vec![
                        broadcast.stream_status(),
                    ]))
                    .await;
                emit_youtube_status(
                    &event_tx,
                    &config.owner_id,
                    &broadcast.channel_id,
                    PlatformStatus::Connected,
                    ConnectionMode::Authenticated,
                    None,
                )
                .await;
                retries = 0;

                let mut normalizer = YouTubeChatNormalizer::new(broadcast.channel_id.clone());
                let mut page_token: Option<String> = None;

                // Try official gRPC server-streaming first; if transport is non-gRPC (e.g. HTTP/1.1
                // test endpoint or proxy), seamlessly use Data API v3 `liveChat/messages` stream.
                let grpc_res = stream_live_chat_grpc(
                    &http,
                    &config.grpc_origin,
                    &token,
                    &broadcast.live_chat_id,
                    &mut page_token,
                    &mut normalizer,
                    &event_tx,
                    &mut shutdown_rx,
                )
                .await;

                if *shutdown_rx.borrow() {
                    break;
                }

                if let Err(err) = grpc_res {
                    debug!(error = %err, "YouTube gRPC StreamList unavailable; using Data API v3 liveChat/messages");
                    let poll_res = poll_live_chat_rest(
                        &http,
                        &config.data_api_base,
                        &token,
                        &broadcast.live_chat_id,
                        &mut page_token,
                        &mut normalizer,
                        &event_tx,
                        &mut shutdown_rx,
                    )
                    .await;
                    if let Err(poll_err) = poll_res {
                        warn!(error = %poll_err, "YouTube liveChat/messages loop ended with error");
                        retries += 1;
                    }
                }
            }
            Err(err) => {
                retries += 1;
                emit_youtube_status(
                    &event_tx,
                    &config.owner_id,
                    &channel_key,
                    PlatformStatus::Error,
                    ConnectionMode::Authenticated,
                    Some(err.to_string()),
                )
                .await;
            }
        }

        if retries > 6 {
            break;
        }
        let backoff = Duration::from_secs(2u64.saturating_mul(1u64 << retries.saturating_sub(1)))
            .min(Duration::from_secs(30));
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
            _ = tokio::time::sleep(backoff) => {}
        }
    }

    *live_chat_slot.lock().await = None;
    emit_youtube_status(
        &event_tx,
        &config.owner_id,
        &channel_key,
        PlatformStatus::Disconnected,
        ConnectionMode::Authenticated,
        None,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn stream_live_chat_grpc(
    http: &Client,
    grpc_origin: &str,
    access_token: &str,
    live_chat_id: &str,
    page_token: &mut Option<String>,
    normalizer: &mut YouTubeChatNormalizer,
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> Result<(), NetError> {
    let url = format!(
        "{}{YOUTUBE_STREAM_LIST_PATH}",
        grpc_origin.trim_end_matches('/')
    );
    let req_msg = LiveChatMessageListRequest {
        live_chat_id: live_chat_id.to_string(),
        hl: None,
        profile_image_size: None,
        page_token: page_token.clone(),
        part: vec![
            "id".to_string(),
            "snippet".to_string(),
            "authorDetails".to_string(),
        ],
    };
    let framed = encode_grpc_frame(&encode_stream_list_request(&req_msg));
    let resp = http
        .post(&url)
        .header("content-type", "application/grpc")
        .header("te", "trailers")
        .header("authorization", format!("Bearer {access_token}"))
        .body(framed)
        .send()
        .await?;

    if !resp.status().is_success() {
        return Err(NetError::HttpStatus {
            status: resp.status().as_u16(),
            body: resp.text().await.unwrap_or_default(),
        });
    }
    let is_grpc = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.starts_with("application/grpc"));
    if !is_grpc {
        return Err(NetError::Protocol(
            "endpoint did not respond with application/grpc".to_string(),
        ));
    }

    let mut stream = resp.bytes_stream();
    let mut buffer = Vec::new();
    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    return Ok(());
                }
            }
            chunk = stream.next() => {
                match chunk {
                    Some(Ok(bytes)) => {
                        buffer.extend_from_slice(&bytes);
                        for frame in drain_grpc_frames(&mut buffer)? {
                            let parsed = decode_stream_list_response(&frame)?;
                            if let Some(next_pt) = parsed.next_page_token.clone() {
                                *page_token = Some(next_pt);
                            }
                            let batch = normalizer.normalize(&parsed);
                            emit_youtube_batch(batch, event_tx).await;
                            if parsed.offline_at.is_some() {
                                return Ok(());
                            }
                        }
                    }
                    Some(Err(err)) => return Err(NetError::Http(err)),
                    None => return Ok(()),
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn poll_live_chat_rest(
    http: &Client,
    data_api_base: &str,
    access_token: &str,
    live_chat_id: &str,
    page_token: &mut Option<String>,
    normalizer: &mut YouTubeChatNormalizer,
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> Result<(), NetError> {
    loop {
        if *shutdown_rx.borrow() {
            return Ok(());
        }
        let mut url = format!(
            "{}/liveChat/messages?liveChatId={}&part=id,snippet,authorDetails",
            data_api_base.trim_end_matches('/'),
            urlencoding::encode(live_chat_id)
        );
        if let Some(pt) = page_token.as_deref().filter(|s| !s.is_empty()) {
            url.push_str("&pageToken=");
            url.push_str(&urlencoding::encode(pt));
        }

        let resp = http
            .get(&url)
            .header("Authorization", format!("Bearer {access_token}"))
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        let parsed: LiveChatMessageListResponse = serde_json::from_str(&body)?;
        if let Some(next_pt) = parsed.next_page_token.clone() {
            *page_token = Some(next_pt);
        }
        let wait_ms = parsed
            .polling_interval_millis
            .unwrap_or(5_000)
            .clamp(500, 30_000);
        let batch = normalizer.normalize(&parsed);
        let ended = batch.ended;
        emit_youtube_batch(batch, event_tx).await;
        if ended {
            return Ok(());
        }

        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    return Ok(());
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(wait_ms)) => {}
        }
    }
}

async fn run_anonymous_backend_relay(
    config: YouTubeAdapterConfig,
    channel_key: String,
    backend: BackendClient,
    event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let sub_id = Uuid::new_v4().to_string();
    emit_youtube_status(
        &event_tx,
        &config.owner_id,
        &channel_key,
        PlatformStatus::Connecting,
        ConnectionMode::Anonymous,
        None,
    )
    .await;

    let mut rx = backend.subscribe_messages();
    if let Err(err) = backend.subscribe_youtube_chat(&sub_id, &channel_key).await {
        emit_youtube_status(
            &event_tx,
            &config.owner_id,
            &channel_key,
            PlatformStatus::Error,
            ConnectionMode::Anonymous,
            Some(err.to_string()),
        )
        .await;
        return;
    }

    info!(channel = %channel_key, subscription_id = %sub_id, "subscribed to YouTube anonymous backend relay");

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    let _ = backend.unsubscribe_youtube_chat(&sub_id).await;
                    break;
                }
            }
            msg = rx.recv() => {
                match msg {
                    Ok(
                        ref frame @ BackendToDesktopMessage::YoutubeChatEvent { ref event, .. },
                    ) if frame.youtube_subscription_id() == Some(sub_id.as_str()) =>
                    {
                        handle_relay_event(&config.owner_id, &channel_key, event, &event_tx).await;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    _ => {}
                }
            }
        }
    }

    emit_youtube_status(
        &event_tx,
        &config.owner_id,
        &channel_key,
        PlatformStatus::Disconnected,
        ConnectionMode::Anonymous,
        None,
    )
    .await;
}

async fn handle_relay_event(
    owner_id: &str,
    channel_key: &str,
    event: &serde_json::Value,
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
) {
    let kind = event.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match kind {
        "ready" => {
            emit_youtube_status(
                event_tx,
                owner_id,
                channel_key,
                PlatformStatus::Connected,
                ConnectionMode::Anonymous,
                None,
            )
            .await;
        }
        "batch" => {
            let payload = event.get("batch").unwrap_or(event);
            if let Some(msgs_val) = payload.get("messages")
                && let Ok(msgs) =
                    serde_json::from_value::<Vec<NormalizedChatMessage>>(msgs_val.clone())
            {
                for m in msgs {
                    let _ = event_tx
                        .send(PlatformRuntimeEvent::ChatMessage(Box::new(m)))
                        .await;
                }
            }
            if let Some(evs_val) = payload.get("events")
                && let Ok(evs) = serde_json::from_value::<Vec<NormalizedEvent>>(evs_val.clone())
            {
                for ev in evs {
                    let _ = event_tx
                        .send(PlatformRuntimeEvent::ChatEvent(Box::new(ev)))
                        .await;
                }
            }
            if let Some(mods_val) = payload.get("moderation")
                && let Ok(mods) = serde_json::from_value::<Vec<ModerationOutcome>>(mods_val.clone())
            {
                for m in mods {
                    let _ = event_tx.send(PlatformRuntimeEvent::Moderation(m)).await;
                }
            }
        }
        "status" => {
            let status_str = event.get("status").and_then(|v| v.as_str()).unwrap_or("");
            let error = event
                .get("error")
                .and_then(|v| v.as_str())
                .map(str::to_string);
            let status = match status_str {
                "connected" => PlatformStatus::Connected,
                "connecting" => PlatformStatus::Connecting,
                "error" => PlatformStatus::Error,
                _ => PlatformStatus::Disconnected,
            };
            emit_youtube_status(
                event_tx,
                owner_id,
                channel_key,
                status,
                ConnectionMode::Anonymous,
                error,
            )
            .await;
        }
        _ => {}
    }
}

async fn emit_youtube_batch(
    batch: super::normalize::YouTubeChatBatch,
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
) {
    for msg in batch.messages {
        let _ = event_tx
            .send(PlatformRuntimeEvent::ChatMessage(Box::new(msg)))
            .await;
    }
    for ev in batch.events {
        let _ = event_tx
            .send(PlatformRuntimeEvent::ChatEvent(Box::new(ev)))
            .await;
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
    channel_id: &str,
    status: PlatformStatus,
    mode: ConnectionMode,
    error: Option<String>,
) {
    let _ = tx
        .send(PlatformRuntimeEvent::ConnectionState {
            owner_id: owner_id.to_string(),
            platform: Platform::YouTube,
            channel_slug: channel_id.to_string(),
            state: PlatformConnectionState {
                platform: Platform::YouTube,
                status,
                error,
                mode,
                channel_login: Some(channel_id.to_string()),
                channel_id: Some(channel_id.to_string()),
            },
        })
        .await;
}
