use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, RwLock, broadcast, mpsc, watch};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tracing::{debug, info, warn};

use super::error::NetError;
use super::http::build_http_client;
use crate::config::{AppConfig, DESKTOP_CLIENT_SECRET_HEADER};
use crate::model::{Platform, StreamStatus};
use crate::store::Database;

const INITIAL_RECONNECT_DELAY: Duration = Duration::from_secs(3);
const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(30);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SevenTvChannelRef {
    pub platform: Platform,
    pub channel_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DesktopToBackendMessage {
    Ping,
    #[serde(rename_all = "camelCase")]
    SeventvSubscribe {
        platform: Platform,
        channel_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SeventvUnsubscribe {
        platform: Platform,
        channel_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SeventvResubscribe {
        channels: Vec<SevenTvChannelRef>,
    },
    #[serde(rename_all = "camelCase")]
    YoutubeChatSubscribe {
        subscription_id: String,
        channel_id: String,
    },
    #[serde(rename_all = "camelCase")]
    YoutubeChatUnsubscribe {
        subscription_id: String,
    },
    #[serde(rename_all = "camelCase")]
    DonationShare {
        channel_id: String,
        platform: Platform,
        payload: serde_json::Value,
    },
    #[serde(rename_all = "camelCase")]
    DonationWatch {
        channel_id: String,
        platform: Platform,
    },
    #[serde(rename_all = "camelCase")]
    DonationUnwatch {
        channel_id: String,
        platform: Platform,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BackendToDesktopMessage {
    Pong,
    #[serde(rename_all = "camelCase")]
    SeventvEmoteSet {
        platform: Platform,
        channel_id: String,
        emotes: Vec<serde_json::Value>,
    },
    #[serde(rename_all = "camelCase")]
    SeventvEmoteAdded {
        platform: Platform,
        channel_id: String,
        emote: serde_json::Value,
    },
    #[serde(rename_all = "camelCase")]
    SeventvEmoteRemoved {
        platform: Platform,
        channel_id: String,
        emote_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SeventvEmoteUpdated {
        platform: Platform,
        channel_id: String,
        emote_id: String,
        alias: String,
    },
    #[serde(rename_all = "camelCase")]
    SeventvSystemMessage {
        platform: Platform,
        channel_id: String,
        action: String,
        #[serde(default)]
        emote: Option<serde_json::Value>,
        #[serde(default)]
        actor: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    YoutubeChatEvent {
        subscription_id: String,
        event: serde_json::Value,
    },
    #[serde(rename_all = "camelCase")]
    DonationSharedEvent {
        platform: Platform,
        channel_id: String,
        payload: serde_json::Value,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelStatusQuery {
    pub platform: Platform,
    pub channel_login: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KickChatroomInfo {
    pub chatroom_id: u64,
    pub broadcaster_user_id: u64,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwitchHistoryApiRequest {
    pub channel: String,
    pub limit: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwitchHistoryApiResponse {
    #[serde(default)]
    pub messages: Vec<String>,
    #[serde(default)]
    pub partial: bool,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategorySearchResult {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub box_art_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendTwitchUser {
    pub id: String,
    pub login: String,
    #[serde(default, alias = "display_name")]
    pub display_name: String,
    #[serde(default, alias = "profile_image_url")]
    pub profile_image_url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum BackendTwitchUserResponse {
    Wrapped { user: Option<BackendTwitchUser> },
    Direct(BackendTwitchUser),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KickAuthStartRequest {
    pub code_challenge: String,
    pub state: String,
    pub redirect_uri: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct KickAuthUrlResponse {
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KickAuthExchangeRequest {
    pub code: String,
    pub code_verifier: String,
    pub redirect_uri: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KickAuthTokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
    #[serde(default)]
    pub scope: Vec<String>,
}

#[derive(Clone)]
pub struct BackendClient {
    base_url: String,
    ws_url: String,
    client_secret: String,
    http: Client,
    outbound_tx: mpsc::Sender<DesktopToBackendMessage>,
    outbound_rx: Arc<Mutex<Option<mpsc::Receiver<DesktopToBackendMessage>>>>,
    inbound_tx: broadcast::Sender<BackendToDesktopMessage>,
    connected_tx: watch::Sender<bool>,
    connected_rx: watch::Receiver<bool>,
    seventv_subscriptions: Arc<RwLock<HashSet<SevenTvChannelRef>>>,
    donation_watches: Arc<RwLock<HashSet<(Platform, String)>>>,
    shutdown_tx: Arc<Mutex<Option<watch::Sender<bool>>>>,
}

impl BackendClient {
    pub fn new(config: &AppConfig, db: &Database) -> Result<Self, NetError> {
        let client_secret = db.get_or_create_client_secret()?;
        Self::with_urls(
            config.endpoints.backend_url.clone(),
            config.endpoints.backend_ws_url.clone(),
            client_secret,
        )
    }

    pub fn with_urls(
        base_url: String,
        ws_url: String,
        client_secret: String,
    ) -> Result<Self, NetError> {
        let http = build_http_client()?;
        let (outbound_tx, outbound_rx) = mpsc::channel(256);
        let (inbound_tx, _) = broadcast::channel(512);
        let (connected_tx, connected_rx) = watch::channel(false);
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            ws_url,
            client_secret,
            http,
            outbound_tx,
            outbound_rx: Arc::new(Mutex::new(Some(outbound_rx))),
            inbound_tx,
            connected_tx,
            connected_rx,
            seventv_subscriptions: Arc::new(RwLock::new(HashSet::new())),
            donation_watches: Arc::new(RwLock::new(HashSet::new())),
            shutdown_tx: Arc::new(Mutex::new(None)),
        })
    }

    pub fn client_secret(&self) -> &str {
        &self.client_secret
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn ws_url(&self) -> &str {
        &self.ws_url
    }

    pub fn is_ws_connected(&self) -> bool {
        *self.connected_rx.borrow()
    }

    pub fn subscribe_connection_state(&self) -> watch::Receiver<bool> {
        self.connected_rx.clone()
    }

    pub fn subscribe_messages(&self) -> broadcast::Receiver<BackendToDesktopMessage> {
        self.inbound_tx.subscribe()
    }

    /// Starts the persistent WebSocket background task with 30s ping/pong and 3s..30s backoff.
    pub async fn start_ws(&self) {
        let mut shutdown_slot = self.shutdown_tx.lock().await;
        if shutdown_slot.is_some() {
            return;
        }
        let Some(mut outbound_rx) = self.outbound_rx.lock().await.take() else {
            return;
        };
        let (stop_tx, mut stop_rx) = watch::channel(false);
        *shutdown_slot = Some(stop_tx);
        drop(shutdown_slot);

        let ws_url = self.ws_url.clone();
        let client_secret = self.client_secret.clone();
        let inbound_tx = self.inbound_tx.clone();
        let connected_tx = self.connected_tx.clone();
        let seventv_subs = self.seventv_subscriptions.clone();
        let donation_watches = self.donation_watches.clone();

        tokio::spawn(async move {
            let mut backoff = INITIAL_RECONNECT_DELAY;
            loop {
                if *stop_rx.borrow() {
                    break;
                }

                let request = build_ws_request(&ws_url, &client_secret);
                match request {
                    Ok(req) => match connect_async(req).await {
                        Ok((ws_stream, _)) => {
                            info!(url = %ws_url, "connected to TwirChat backend WebSocket");
                            backoff = INITIAL_RECONNECT_DELAY;
                            let _ = connected_tx.send(true);
                            let (mut writer, mut reader) = ws_stream.split();

                            // Replay 7TV subscriptions and donation watches on every connect.
                            let channels: Vec<SevenTvChannelRef> =
                                seventv_subs.read().await.iter().cloned().collect();
                            if !channels.is_empty() {
                                let msg = DesktopToBackendMessage::SeventvResubscribe { channels };
                                if let Ok(text) = serde_json::to_string(&msg) {
                                    let _ = writer.send(WsMessage::Text(text.into())).await;
                                }
                            }
                            let watches: Vec<(Platform, String)> =
                                donation_watches.read().await.iter().cloned().collect();
                            for (platform, channel_id) in watches {
                                let msg = DesktopToBackendMessage::DonationWatch {
                                    channel_id,
                                    platform,
                                };
                                if let Ok(text) = serde_json::to_string(&msg) {
                                    let _ = writer.send(WsMessage::Text(text.into())).await;
                                }
                            }

                            let mut ping_interval = tokio::time::interval(HEARTBEAT_INTERVAL);
                            ping_interval.tick().await;

                            loop {
                                tokio::select! {
                                    changed = stop_rx.changed() => {
                                        if changed.is_err() || *stop_rx.borrow() {
                                            let _ = writer.close().await;
                                            let _ = connected_tx.send(false);
                                            return;
                                        }
                                    }
                                    _ = ping_interval.tick() => {
                                        if let Ok(text) = serde_json::to_string(&DesktopToBackendMessage::Ping)
                                            && writer.send(WsMessage::Text(text.into())).await.is_err()
                                        {
                                            break;
                                        }
                                    }
                                    outbound = outbound_rx.recv() => {
                                        let Some(msg) = outbound else {
                                            let _ = writer.close().await;
                                            let _ = connected_tx.send(false);
                                            return;
                                        };
                                        if let Ok(text) = serde_json::to_string(&msg)
                                            && writer.send(WsMessage::Text(text.into())).await.is_err()
                                        {
                                            break;
                                        }
                                    }
                                    incoming = reader.next() => {
                                        match incoming {
                                            Some(Ok(WsMessage::Text(text))) => {
                                                match serde_json::from_str::<BackendToDesktopMessage>(&text) {
                                                    Ok(parsed) => {
                                                        let _ = inbound_tx.send(parsed);
                                                    }
                                                    Err(err) => {
                                                        debug!(error = %err, "ignored unknown backend WS frame");
                                                    }
                                                }
                                            }
                                            Some(Ok(WsMessage::Ping(payload))) => {
                                                let _ = writer.send(WsMessage::Pong(payload)).await;
                                            }
                                            Some(Ok(WsMessage::Close(_))) | None => break,
                                            Some(Err(err)) => {
                                                warn!(error = %err, "backend WebSocket read error");
                                                break;
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            }
                            let _ = connected_tx.send(false);
                        }
                        Err(err) => {
                            debug!(error = %err, url = %ws_url, "backend WebSocket unreachable; will retry");
                            let _ = connected_tx.send(false);
                        }
                    },
                    Err(err) => {
                        warn!(error = %err, url = %ws_url, "invalid backend WebSocket URL");
                        break;
                    }
                }

                tokio::select! {
                    changed = stop_rx.changed() => {
                        if changed.is_err() || *stop_rx.borrow() {
                            break;
                        }
                    }
                    _ = tokio::time::sleep(backoff) => {
                        backoff = (backoff * 2).min(MAX_RECONNECT_DELAY);
                    }
                }
            }
            let _ = connected_tx.send(false);
        });
    }

    pub async fn stop_ws(&self) {
        if let Some(tx) = self.shutdown_tx.lock().await.take() {
            let _ = tx.send(true);
        }
    }

    pub async fn send_ws(&self, msg: DesktopToBackendMessage) -> Result<(), NetError> {
        match &msg {
            DesktopToBackendMessage::SeventvSubscribe {
                platform,
                channel_id,
            } => {
                self.seventv_subscriptions
                    .write()
                    .await
                    .insert(SevenTvChannelRef {
                        platform: *platform,
                        channel_id: channel_id.clone(),
                    });
            }
            DesktopToBackendMessage::SeventvUnsubscribe {
                platform,
                channel_id,
            } => {
                self.seventv_subscriptions
                    .write()
                    .await
                    .remove(&SevenTvChannelRef {
                        platform: *platform,
                        channel_id: channel_id.clone(),
                    });
            }
            DesktopToBackendMessage::SeventvResubscribe { channels } => {
                let mut set = self.seventv_subscriptions.write().await;
                set.clear();
                for ch in channels {
                    set.insert(ch.clone());
                }
            }
            DesktopToBackendMessage::DonationWatch {
                channel_id,
                platform,
            } => {
                self.donation_watches
                    .write()
                    .await
                    .insert((*platform, channel_id.clone()));
            }
            DesktopToBackendMessage::DonationUnwatch {
                channel_id,
                platform,
            } => {
                self.donation_watches
                    .write()
                    .await
                    .remove(&(*platform, channel_id.clone()));
            }
            _ => {}
        }

        self.outbound_tx
            .send(msg)
            .await
            .map_err(|_| NetError::Disconnected("backend WS channel closed".to_string()))
    }

    pub async fn subscribe_seventv(
        &self,
        platform: Platform,
        channel_id: &str,
    ) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::SeventvSubscribe {
            platform,
            channel_id: channel_id.to_string(),
        })
        .await
    }

    pub async fn resubscribe_seventv(
        &self,
        channels: Vec<SevenTvChannelRef>,
    ) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::SeventvResubscribe { channels })
            .await
    }

    pub async fn subscribe_youtube_chat(
        &self,
        subscription_id: &str,
        channel_id: &str,
    ) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::YoutubeChatSubscribe {
            subscription_id: subscription_id.to_string(),
            channel_id: channel_id.to_string(),
        })
        .await
    }

    pub async fn unsubscribe_youtube_chat(&self, subscription_id: &str) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::YoutubeChatUnsubscribe {
            subscription_id: subscription_id.to_string(),
        })
        .await
    }

    pub async fn share_donation(
        &self,
        platform: Platform,
        channel_id: &str,
        payload: serde_json::Value,
    ) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::DonationShare {
            channel_id: channel_id.to_string(),
            platform,
            payload,
        })
        .await
    }

    pub async fn watch_donations(
        &self,
        platform: Platform,
        channel_id: &str,
    ) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::DonationWatch {
            channel_id: channel_id.to_string(),
            platform,
        })
        .await
    }

    // ------------------------------------------------------------------
    // HTTP helpers (all include X-Client-Secret and return clean errors
    // so callers can fall back to direct upstream APIs when offline)
    // ------------------------------------------------------------------

    async fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T, NetError> {
        let url = format!("{}{}", self.base_url, path);
        let resp = self
            .http
            .get(&url)
            .header(DESKTOP_CLIENT_SECRET_HEADER, &self.client_secret)
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: text,
            });
        }
        serde_json::from_str(&text).map_err(NetError::from)
    }

    async fn post_json<B: Serialize, T: for<'de> Deserialize<'de>>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T, NetError> {
        let url = format!("{}{}", self.base_url, path);
        let resp = self
            .http
            .post(&url)
            .header(DESKTOP_CLIENT_SECRET_HEADER, &self.client_secret)
            .json(body)
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: text,
            });
        }
        serde_json::from_str(&text).map_err(NetError::from)
    }

    pub async fn fetch_twitch_badges(
        &self,
        broadcaster_login: Option<&str>,
    ) -> Result<serde_json::Value, NetError> {
        let path = match broadcaster_login {
            Some(login) => format!(
                "/api/twitch/badges?broadcasterLogin={}&scope=channel",
                urlencoding::encode(login)
            ),
            None => "/api/twitch/badges".to_string(),
        };
        self.get_json(&path).await
    }

    pub async fn fetch_twitch_user(
        &self,
        login_or_id: &str,
        by_id: bool,
    ) -> Result<BackendTwitchUser, NetError> {
        let param = if by_id { "userId" } else { "login" };
        let path = format!(
            "/api/twitch/user?{param}={}",
            urlencoding::encode(login_or_id)
        );
        let parsed: BackendTwitchUserResponse = self.get_json(&path).await?;
        match parsed {
            BackendTwitchUserResponse::Wrapped { user: Some(u) }
            | BackendTwitchUserResponse::Direct(u) => Ok(u),
            BackendTwitchUserResponse::Wrapped { user: None } => Err(NetError::NotFound(format!(
                "Twitch user '{login_or_id}' not found"
            ))),
        }
    }

    pub async fn fetch_twitch_history(
        &self,
        req: &TwitchHistoryApiRequest,
    ) -> Result<TwitchHistoryApiResponse, NetError> {
        self.post_json("/api/twitch/history", req).await
    }

    pub async fn fetch_channels_status(
        &self,
        channels: &[ChannelStatusQuery],
    ) -> Result<Vec<StreamStatus>, NetError> {
        #[derive(Serialize)]
        struct Body<'a> {
            channels: &'a [ChannelStatusQuery],
        }
        #[derive(Deserialize)]
        struct Resp {
            statuses: Vec<StreamStatus>,
        }
        let resp: Resp = self
            .post_json("/api/channels-status", &Body { channels })
            .await?;
        Ok(resp.statuses)
    }

    pub async fn fetch_stream_status(
        &self,
        platform: Platform,
        channel_id: &str,
    ) -> Result<StreamStatus, NetError> {
        let path = format!(
            "/api/stream-status?platform={}&channelId={}",
            platform.as_str(),
            urlencoding::encode(channel_id)
        );
        self.get_json(&path).await
    }

    pub async fn search_categories(
        &self,
        query: &str,
    ) -> Result<Vec<CategorySearchResult>, NetError> {
        #[derive(Deserialize)]
        struct Resp {
            #[serde(default)]
            categories: Vec<CategorySearchResult>,
        }
        let path = format!("/api/search-categories?q={}", urlencoding::encode(query));
        let resp: Resp = self.get_json(&path).await?;
        Ok(resp.categories)
    }

    pub async fn fetch_kick_chatroom(&self, slug: &str) -> Result<KickChatroomInfo, NetError> {
        let path = format!("/api/kick/chatroom?slug={}", urlencoding::encode(slug));
        self.get_json(&path).await
    }

    pub async fn kick_auth_start(
        &self,
        req: &KickAuthStartRequest,
    ) -> Result<KickAuthUrlResponse, NetError> {
        self.post_json("/api/auth/kick/start", req).await
    }

    pub async fn kick_auth_exchange(
        &self,
        req: &KickAuthExchangeRequest,
    ) -> Result<KickAuthTokenResponse, NetError> {
        self.post_json("/api/auth/kick/exchange", req).await
    }

    pub async fn kick_auth_refresh(
        &self,
        refresh_token: &str,
    ) -> Result<KickAuthTokenResponse, NetError> {
        let mut body = HashMap::new();
        body.insert("refreshToken", refresh_token);
        self.post_json("/api/auth/kick/refresh", &body).await
    }
}

fn build_ws_request(
    ws_url: &str,
    client_secret: &str,
) -> Result<tokio_tungstenite::tungstenite::http::Request<()>, NetError> {
    let mut req = ws_url.into_client_request()?;
    let val = HeaderValue::from_str(client_secret)
        .map_err(|e| NetError::InvalidArgument(format!("invalid client secret header: {e}")))?;
    req.headers_mut().insert(DESKTOP_CLIENT_SECRET_HEADER, val);
    Ok(req)
}
