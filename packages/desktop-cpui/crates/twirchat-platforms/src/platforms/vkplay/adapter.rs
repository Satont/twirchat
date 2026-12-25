use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use reqwest::Client;
use serde::Deserialize;
use tokio::sync::{Mutex, mpsc, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tracing::{debug, info, warn};

use super::normalize::{VkPlayPublication, normalize_vkplay_message};
use crate::model::{ConnectionMode, Platform, PlatformConnectionState, PlatformStatus};
use crate::net::auth::DEFAULT_VKPLAY_DEV_API_BASE;
use crate::net::error::NetError;
use crate::net::http::{build_http_client, now_unix_secs};
use crate::platforms::events::PlatformRuntimeEvent;
use crate::store::AccountStore;

pub const DEFAULT_VKPLAY_WS_URL: &str =
    "wss://pubsub-dev.live.vkvideo.ru/connection/websocket?format=json&cf_protocol_version=v2";

#[derive(Debug, Clone)]
pub struct VkPlayAdapterConfig {
    pub owner_id: String,
    pub channel_slug: String,
    pub account_id: Option<String>,
    pub api_base: String,
    pub ws_url: String,
}

impl VkPlayAdapterConfig {
    pub fn new(owner_id: String, channel_slug: String, account_id: Option<String>) -> Self {
        Self {
            owner_id,
            channel_slug,
            account_id,
            api_base: DEFAULT_VKPLAY_DEV_API_BASE.to_string(),
            ws_url: DEFAULT_VKPLAY_WS_URL.to_string(),
        }
    }
}

#[derive(Debug, Deserialize)]
struct VkPlayChannelResponse {
    data: VkPlayChannelData,
}

#[derive(Debug, Deserialize)]
struct VkPlayChannelData {
    channel: VkPlayChannelInfo,
    #[serde(default)]
    stream: Option<VkPlayStreamRef>,
}

#[derive(Debug, Deserialize)]
struct VkPlayChannelInfo {
    web_socket_channels: VkPlayWsChannels,
}

#[derive(Debug, Deserialize)]
struct VkPlayWsChannels {
    chat: String,
}

#[derive(Debug, Deserialize)]
struct VkPlayStreamRef {
    id: VkPlayStreamId,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum VkPlayStreamId {
    Num(i64),
    Str(String),
}

impl VkPlayStreamId {
    fn into_string(self) -> String {
        match self {
            VkPlayStreamId::Num(n) => n.to_string(),
            VkPlayStreamId::Str(s) => s,
        }
    }
}

#[derive(Debug, Deserialize)]
struct VkPlayWsTokenResponse {
    data: VkPlayWsTokenData,
}

#[derive(Debug, Deserialize)]
struct VkPlayWsTokenData {
    token: String,
}

#[derive(Debug, Deserialize)]
struct VkPlaySubTokenResponse {
    data: VkPlaySubTokenData,
}

#[derive(Debug, Deserialize)]
struct VkPlaySubTokenData {
    #[serde(default)]
    channel_tokens: Vec<VkPlayChannelToken>,
}

#[derive(Debug, Deserialize)]
struct VkPlayChannelToken {
    channel: String,
    token: String,
}

pub struct VkPlayAdapter {
    shutdown_tx: watch::Sender<bool>,
    channel_slug: String,
    api_base: String,
    stream_id: Arc<Mutex<Option<String>>>,
    accounts: AccountStore,
    http: Client,
    task: Option<JoinHandle<()>>,
}

impl VkPlayAdapter {
    pub fn spawn(
        config: VkPlayAdapterConfig,
        accounts: AccountStore,
        event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    ) -> Result<Self, NetError> {
        let http = build_http_client()?;
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let channel_slug = Platform::VkPlay.normalize_channel_id(&config.channel_slug);
        let api_base = config.api_base.trim_end_matches('/').to_string();
        let stream_id = Arc::new(Mutex::new(None));

        let task = tokio::spawn(run_vkplay_adapter(
            config,
            channel_slug.clone(),
            accounts.clone(),
            http.clone(),
            stream_id.clone(),
            event_tx,
            shutdown_rx,
        ));

        Ok(Self {
            shutdown_tx,
            channel_slug,
            api_base,
            stream_id,
            accounts,
            http,
            task: Some(task),
        })
    }

    /// Sends a message via `POST /v1/chat/message/send?channel_url=<slug>&stream_id=<id>`.
    pub async fn send_message(&self, account_id: &str, text: &str) -> Result<(), NetError> {
        if text.trim().is_empty() {
            return Err(NetError::InvalidArgument(
                "VK Play Live message cannot be empty".to_string(),
            ));
        }
        let token = read_vkplay_token(&self.accounts, account_id)?;
        let sid = match self.stream_id.lock().await.clone() {
            Some(s) => s,
            None => {
                let (_, fresh) =
                    load_vkplay_channel(&self.http, &self.api_base, &self.channel_slug, &token)
                        .await?;
                fresh.ok_or_else(|| {
                    NetError::NotFound(
                        "VK Play Live chat is only available while a stream exists".to_string(),
                    )
                })?
            }
        };

        let url = format!(
            "{}/v1/chat/message/send?channel_url={}&stream_id={}",
            self.api_base,
            urlencoding::encode(&self.channel_slug),
            urlencoding::encode(&sid)
        );
        let body = serde_json::json!({
            "parts": [{ "text": { "content": text } }]
        });
        let resp = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Origin", "https://live.vkvideo.ru")
            .json(&body)
            .send()
            .await?;
        let status = resp.status();
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(NetError::AuthRequired(
                "VK Play Live session expired or rejected".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }
        Ok(())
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

impl Drop for VkPlayAdapter {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
    }
}

async fn run_vkplay_adapter(
    config: VkPlayAdapterConfig,
    slug: String,
    accounts: AccountStore,
    http: Client,
    stream_id_slot: Arc<Mutex<Option<String>>>,
    event_tx: mpsc::Sender<PlatformRuntimeEvent>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let Some(account_id) = config.account_id else {
        emit_vkplay_status(
            &event_tx,
            &config.owner_id,
            &slug,
            PlatformStatus::Error,
            ConnectionMode::Anonymous,
            Some("Sign in to VK Play Live to read chat.".to_string()),
        )
        .await;
        return;
    };

    let api_base = config.api_base.trim_end_matches('/').to_string();
    let mut failures: u32 = 0;

    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        emit_vkplay_status(
            &event_tx,
            &config.owner_id,
            &slug,
            PlatformStatus::Connecting,
            ConnectionMode::Authenticated,
            None,
        )
        .await;

        let token = match read_vkplay_token(&accounts, &account_id) {
            Ok(t) => t,
            Err(err) => {
                emit_vkplay_status(
                    &event_tx,
                    &config.owner_id,
                    &slug,
                    PlatformStatus::Error,
                    ConnectionMode::Authenticated,
                    Some(err.to_string()),
                )
                .await;
                break;
            }
        };

        let attempt = run_vkplay_session(
            &http,
            &api_base,
            &config.ws_url,
            &config.owner_id,
            &slug,
            &token,
            &stream_id_slot,
            &event_tx,
            &mut shutdown_rx,
        )
        .await;

        if *shutdown_rx.borrow() {
            break;
        }

        match attempt {
            Ok(()) => {
                failures = 0;
            }
            Err(err) => {
                let is_auth = matches!(err, NetError::AuthRequired(_));
                failures = (failures + 1).min(5);
                warn!(channel = %slug, error = %err, "VK Play Live session error");
                emit_vkplay_status(
                    &event_tx,
                    &config.owner_id,
                    &slug,
                    PlatformStatus::Error,
                    ConnectionMode::Authenticated,
                    Some(err.to_string()),
                )
                .await;
                if is_auth {
                    break;
                }
            }
        }

        let backoff = Duration::from_secs(2u64.saturating_mul(1u64 << failures.saturating_sub(1)))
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

    emit_vkplay_status(
        &event_tx,
        &config.owner_id,
        &slug,
        PlatformStatus::Disconnected,
        ConnectionMode::Authenticated,
        None,
    )
    .await;
}

#[allow(clippy::too_many_arguments)]
async fn run_vkplay_session(
    http: &Client,
    api_base: &str,
    ws_url: &str,
    owner_id: &str,
    slug: &str,
    token: &str,
    stream_id_slot: &Arc<Mutex<Option<String>>>,
    event_tx: &mpsc::Sender<PlatformRuntimeEvent>,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> Result<(), NetError> {
    let (chat_channel, stream_id) = load_vkplay_channel(http, api_base, slug, token).await?;
    *stream_id_slot.lock().await = stream_id;

    let ws_token: VkPlayWsTokenResponse =
        vkplay_get_json(http, &format!("{api_base}/v1/websocket/token"), token).await?;
    let sub_resp: VkPlaySubTokenResponse = vkplay_get_json(
        http,
        &format!(
            "{api_base}/v1/websocket/subscription_token?channels={}",
            urlencoding::encode(&chat_channel)
        ),
        token,
    )
    .await?;
    let sub_token = sub_resp
        .data
        .channel_tokens
        .into_iter()
        .find(|t| t.channel == chat_channel)
        .map(|t| t.token);

    let mut req = ws_url.into_client_request()?;
    req.headers_mut().insert(
        "Origin",
        HeaderValue::from_static("https://live.vkvideo.ru"),
    );

    let (ws_stream, _) = connect_async(req).await?;
    let (mut writer, mut reader) = ws_stream.split();

    let connect_cmd = serde_json::json!({
        "id": 1,
        "connect": { "name": "js", "token": ws_token.data.token }
    });
    writer
        .send(WsMessage::Text(connect_cmd.to_string().into()))
        .await?;

    let mut subscribed = false;

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    let _ = writer.close().await;
                    return Ok(());
                }
            }
            frame = reader.next() => {
                match frame {
                    Some(Ok(WsMessage::Text(text))) => {
                        for line in text.split('\n') {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            let val: serde_json::Value = serde_json::from_str(trimmed)?;
                            if val.as_object().is_some_and(|o| o.is_empty()) {
                                writer.send(WsMessage::Text("{}".into())).await?;
                                continue;
                            }
                            if let Some(err) = val.get("error") {
                                return Err(NetError::Protocol(format!("VK Play Centrifugo error: {err}")));
                            }
                            if val.get("id").and_then(|v| v.as_u64()) == Some(1) && val.get("connect").is_some() {
                                let mut sub_obj = serde_json::json!({ "channel": chat_channel });
                                if let Some(st) = &sub_token {
                                    sub_obj["token"] = serde_json::json!(st);
                                }
                                let sub_cmd = serde_json::json!({ "id": 2, "subscribe": sub_obj });
                                writer.send(WsMessage::Text(sub_cmd.to_string().into())).await?;
                            } else if val.get("id").and_then(|v| v.as_u64()) == Some(2) && val.get("subscribe").is_some() {
                                subscribed = true;
                                info!(channel = %slug, "VK Play Live chat connected");
                                emit_vkplay_status(
                                    event_tx,
                                    owner_id,
                                    slug,
                                    PlatformStatus::Connected,
                                    ConnectionMode::Authenticated,
                                    None,
                                ).await;
                            } else if subscribed
                                && let Some(pub_data) = val.pointer("/push/pub/data")
                            {
                                match serde_json::from_value::<VkPlayPublication>(pub_data.clone()) {
                                    Ok(pub_msg) if pub_msg.pub_type == "channel_chat_message_send" => {
                                        let norm = normalize_vkplay_message(&pub_msg.data.chat_message, slug);
                                        let _ = event_tx.send(PlatformRuntimeEvent::ChatMessage(Box::new(norm))).await;
                                    }
                                    Ok(_) | Err(_) => {
                                        debug!(channel = %slug, "ignored non-chat VK Play push");
                                    }
                                }
                            }
                        }
                    }
                    Some(Ok(WsMessage::Ping(p))) => {
                        let _ = writer.send(WsMessage::Pong(p)).await;
                    }
                    Some(Ok(WsMessage::Close(_))) | None => {
                        return Err(NetError::Disconnected("VK Play WS closed".to_string()));
                    }
                    Some(Err(err)) => return Err(NetError::WebSocket(err)),
                    _ => {}
                }
            }
        }
    }
}

async fn load_vkplay_channel(
    http: &Client,
    api_base: &str,
    slug: &str,
    token: &str,
) -> Result<(String, Option<String>), NetError> {
    let url = format!(
        "{api_base}/v1/channel?channel_url={}",
        urlencoding::encode(slug)
    );
    let parsed: VkPlayChannelResponse = vkplay_get_json(http, &url, token).await?;
    Ok((
        parsed.data.channel.web_socket_channels.chat,
        parsed.data.stream.map(|s| s.id.into_string()),
    ))
}

async fn vkplay_get_json<T: for<'de> Deserialize<'de>>(
    http: &Client,
    url: &str,
    token: &str,
) -> Result<T, NetError> {
    let resp = http
        .get(url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Origin", "https://live.vkvideo.ru")
        .send()
        .await?;
    let status = resp.status();
    let body = resp.text().await?;
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(NetError::AuthRequired(
            "VK Play Live session expired or rejected".to_string(),
        ));
    }
    if !status.is_success() {
        return Err(NetError::HttpStatus {
            status: status.as_u16(),
            body,
        });
    }
    serde_json::from_str(&body).map_err(NetError::from)
}

fn read_vkplay_token(accounts: &AccountStore, account_id: &str) -> Result<String, NetError> {
    let tokens = accounts.get_tokens(account_id)?.ok_or_else(|| {
        NetError::AuthRequired("Sign in to VK Play Live to read chat.".to_string())
    })?;
    if tokens.expires_at.is_some_and(|exp| exp <= now_unix_secs()) {
        return Err(NetError::AuthRequired(
            "VK Play Live session expired. Sign in again.".to_string(),
        ));
    }
    Ok(tokens.access_token)
}

async fn emit_vkplay_status(
    tx: &mpsc::Sender<PlatformRuntimeEvent>,
    owner_id: &str,
    slug: &str,
    status: PlatformStatus,
    mode: ConnectionMode,
    error: Option<String>,
) {
    let _ = tx
        .send(PlatformRuntimeEvent::ConnectionState {
            owner_id: owner_id.to_string(),
            platform: Platform::VkPlay,
            channel_slug: slug.to_string(),
            state: PlatformConnectionState {
                platform: Platform::VkPlay,
                status,
                error,
                mode,
                channel_login: Some(slug.to_string()),
                channel_id: None,
            },
        })
        .await;
}
