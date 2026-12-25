use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, RwLock, broadcast, mpsc, watch};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Error as WsError, Message as WsMessage};
use tracing::{debug, info, warn};

use super::error::NetError;
use super::http::build_http_client;
use crate::config::{AppConfig, DESKTOP_CLIENT_SECRET_HEADER};
use crate::model::{Platform, StreamStatus};
use crate::store::Database;

const INITIAL_RECONNECT_DELAY: Duration = Duration::from_secs(3);
const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(30);
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(20);
const HEALTHY_UPTIME_FOR_BACKOFF_RESET: Duration = Duration::from_secs(15);
const RECONNECT_JITTER_FRACTION: f64 = 0.20;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SevenTvChannelRef {
    pub platform: Platform,
    pub channel_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform_user_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DonationShareChannel {
    pub platform: Platform,
    pub channel: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DonationShareIdentity {
    pub platform: Platform,
    pub access_token: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DesktopToBackendMessage {
    Ping,
    #[serde(rename_all = "camelCase")]
    SeventvSubscribe {
        platform: Platform,
        channel_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        platform_user_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    SeventvUnsubscribe {
        platform: Platform,
        channel_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SeventvResubscribe {
        subscriptions: Vec<SevenTvChannelRef>,
    },
    #[serde(rename_all = "camelCase")]
    YoutubeChatSubscribe {
        subscription_id: String,
        channel_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        video_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        page_token: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    YoutubeChatUnsubscribe {
        subscription_id: String,
    },
    #[serde(rename_all = "camelCase")]
    DonationShareIdentities {
        identities: Vec<DonationShareIdentity>,
    },
    #[serde(rename_all = "camelCase")]
    DonationShare {
        donation: serde_json::Value,
    },
    #[serde(rename_all = "camelCase")]
    DonationWatch {
        channels: Vec<DonationShareChannel>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BackendToDesktopMessage {
    Pong,
    #[serde(rename_all = "camelCase")]
    Error {
        message: String,
    },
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
        #[serde(default, alias = "actorName")]
        actor: Option<String>,
        #[serde(default)]
        old_alias: Option<String>,
        #[serde(default)]
        set_name: Option<String>,
        #[serde(default)]
        old_name: Option<String>,
        #[serde(default)]
        new_name: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    YoutubeChatEvent {
        #[serde(default)]
        subscription_id: Option<String>,
        event: serde_json::Value,
    },
    #[serde(rename = "shared_donation", rename_all = "camelCase")]
    SharedDonation {
        channel: DonationShareChannel,
        donation: serde_json::Value,
    },
}

impl BackendToDesktopMessage {
    /// Extracts the YouTube relay `subscriptionId` whether placed at top-level or nested inside `event`.
    pub fn youtube_subscription_id(&self) -> Option<&str> {
        match self {
            BackendToDesktopMessage::YoutubeChatEvent {
                subscription_id,
                event,
            } => subscription_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .or_else(|| event.get("subscriptionId").and_then(|v| v.as_str())),
            _ => None,
        }
    }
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
    #[serde(default, alias = "thumbnailUrl")]
    pub box_art_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendUserProfileLive {
    pub title: String,
    pub category: String,
    pub viewers: u64,
    pub started_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendUserProfileNameHistory {
    pub login: String,
    #[serde(default)]
    pub first_seen: Option<String>,
    #[serde(default)]
    pub last_seen: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendUserProfileRoles {
    #[serde(default)]
    pub broadcaster: Option<bool>,
    #[serde(default)]
    pub moderator: Option<bool>,
    #[serde(default)]
    pub vip: Option<bool>,
    #[serde(default)]
    pub editor: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendUserProfileSectionError {
    pub section: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendUserProfileSnapshot {
    pub id: String,
    #[serde(default)]
    pub login: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub banner_url: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub broadcaster_type: Option<String>,
    #[serde(default)]
    pub live: Option<BackendUserProfileLive>,
    #[serde(default)]
    pub last_live: Option<String>,
    #[serde(default)]
    pub followers: Option<u64>,
    #[serde(default)]
    pub pronouns: Option<String>,
    #[serde(default)]
    pub name_history: Vec<BackendUserProfileNameHistory>,
    #[serde(default)]
    pub roles: Option<BackendUserProfileRoles>,
    #[serde(default)]
    pub errors: Vec<BackendUserProfileSectionError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendUserCardMetadataRequest {
    pub platform: Platform,
    pub platform_user_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_slug: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendUserCardAccountAgeField {
    pub status: String,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendUserCardFollowAgeField {
    pub status: String,
    #[serde(default)]
    pub followed_at: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendUserCardSubDurationField {
    pub status: String,
    #[serde(default)]
    pub currently_subscribed: Option<bool>,
    #[serde(default)]
    pub tier: Option<String>,
    #[serde(default)]
    pub is_gift: Option<bool>,
    #[serde(default)]
    pub gifter_display_name: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendUserCardSubAgeField {
    pub status: String,
    #[serde(default)]
    pub months: Option<u32>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendUserCardMetadataResponse {
    pub platform: Platform,
    pub platform_user_id: String,
    pub fetched_at: i64,
    pub account_age: BackendUserCardAccountAgeField,
    pub follow_age: BackendUserCardFollowAgeField,
    pub subscription_duration: BackendUserCardSubDurationField,
    pub sub_age: BackendUserCardSubAgeField,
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
    donation_share_identities: Arc<RwLock<Vec<DonationShareIdentity>>>,
    donation_watches: Arc<RwLock<HashSet<(Platform, String)>>>,
    shutdown_tx: Arc<Mutex<Option<watch::Sender<bool>>>>,
}

impl BackendClient {
    pub fn new(config: &AppConfig, db: &Database) -> Result<Self, NetError> {
        crate::ensure_rustls_crypto_provider();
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
        crate::ensure_rustls_crypto_provider();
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
            donation_share_identities: Arc::new(RwLock::new(Vec::new())),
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

    /// Starts the persistent WebSocket background task with 20s ping/pong liveness and 3s..30s
    /// jittered backoff.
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
        let donation_identities = self.donation_share_identities.clone();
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
                            let connected_at = Instant::now();
                            let mut received_pong = false;
                            let mut awaiting_pong = false;
                            let _ = connected_tx.send(true);
                            let (mut writer, mut reader) = ws_stream.split();

                            // Replay 7TV subscriptions, donation share identities, and donation watches on every connect.
                            let subscriptions: Vec<SevenTvChannelRef> =
                                seventv_subs.read().await.iter().cloned().collect();
                            if !subscriptions.is_empty() {
                                let msg =
                                    DesktopToBackendMessage::SeventvResubscribe { subscriptions };
                                if let Ok(text) = serde_json::to_string(&msg) {
                                    let _ = writer.send(WsMessage::Text(text.into())).await;
                                }
                            }
                            let identities = donation_identities.read().await.clone();
                            if !identities.is_empty() {
                                let msg =
                                    DesktopToBackendMessage::DonationShareIdentities { identities };
                                if let Ok(text) = serde_json::to_string(&msg) {
                                    let _ = writer.send(WsMessage::Text(text.into())).await;
                                }
                            }
                            let watch_channels: Vec<DonationShareChannel> = donation_watches
                                .read()
                                .await
                                .iter()
                                .map(|(platform, channel)| DonationShareChannel {
                                    platform: *platform,
                                    channel: channel.clone(),
                                })
                                .collect();
                            if !watch_channels.is_empty() {
                                let msg = DesktopToBackendMessage::DonationWatch {
                                    channels: watch_channels,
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
                                        if awaiting_pong {
                                            debug!(url = %ws_url, "backend WebSocket heartbeat timeout; reconnecting");
                                            break;
                                        }
                                        if writer.send(WsMessage::Text(r#"{"type":"ping"}"#.into())).await.is_err()
                                            || writer.send(WsMessage::Ping(Default::default())).await.is_err()
                                        {
                                            break;
                                        }
                                        awaiting_pong = true;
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
                                                        awaiting_pong = false;
                                                        if matches!(parsed, BackendToDesktopMessage::Pong) {
                                                            received_pong = true;
                                                        }
                                                        let _ = inbound_tx.send(parsed);
                                                    }
                                                    Err(err) => {
                                                        debug!(error = %err, "ignored unknown backend WS frame");
                                                    }
                                                }
                                            }
                                            Some(Ok(WsMessage::Ping(_))) => {
                                                awaiting_pong = false;
                                                // tokio-tungstenite queues Pong automatically on Ping read;
                                                // flushing delivers it without emitting a duplicate Pong.
                                                let _ = writer.flush().await;
                                            }
                                            Some(Ok(WsMessage::Pong(_))) => {
                                                awaiting_pong = false;
                                                received_pong = true;
                                            }
                                            Some(Ok(WsMessage::Close(_))) | None => break,
                                            Some(Err(err)) => {
                                                if is_routine_backend_ws_eof(&err) {
                                                    debug!(error = %err, "backend WebSocket closed by peer/proxy");
                                                } else {
                                                    warn!(error = %err, "backend WebSocket read error");
                                                }
                                                break;
                                            }
                                            _ => {}
                                        }
                                    }
                                }
                            }
                            let _ = connected_tx.send(false);
                            if received_pong
                                || connected_at.elapsed() >= HEALTHY_UPTIME_FOR_BACKOFF_RESET
                            {
                                backoff = INITIAL_RECONNECT_DELAY;
                            }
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

                let sleep_dur = jittered_backoff(backoff, RECONNECT_JITTER_FRACTION);
                tokio::select! {
                    changed = stop_rx.changed() => {
                        if changed.is_err() || *stop_rx.borrow() {
                            break;
                        }
                    }
                    _ = tokio::time::sleep(sleep_dur) => {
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
                platform_user_id,
            } => {
                self.seventv_subscriptions
                    .write()
                    .await
                    .insert(SevenTvChannelRef {
                        platform: *platform,
                        channel_id: channel_id.clone(),
                        platform_user_id: platform_user_id.clone(),
                    });
            }
            DesktopToBackendMessage::SeventvUnsubscribe {
                platform,
                channel_id,
            } => {
                self.seventv_subscriptions
                    .write()
                    .await
                    .retain(|ch| !(ch.platform == *platform && ch.channel_id == *channel_id));
            }
            DesktopToBackendMessage::SeventvResubscribe { subscriptions } => {
                let mut set = self.seventv_subscriptions.write().await;
                set.clear();
                for ch in subscriptions {
                    set.insert(ch.clone());
                }
            }
            DesktopToBackendMessage::DonationShareIdentities { identities } => {
                *self.donation_share_identities.write().await = identities.clone();
            }
            DesktopToBackendMessage::DonationWatch { channels } => {
                let mut set = self.donation_watches.write().await;
                set.clear();
                for ch in channels {
                    set.insert((ch.platform, ch.channel.clone()));
                }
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
            platform_user_id: None,
        })
        .await
    }

    pub async fn resubscribe_seventv(
        &self,
        subscriptions: Vec<SevenTvChannelRef>,
    ) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::SeventvResubscribe { subscriptions })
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
            video_id: None,
            page_token: None,
        })
        .await
    }

    pub async fn unsubscribe_youtube_chat(&self, subscription_id: &str) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::YoutubeChatUnsubscribe {
            subscription_id: subscription_id.to_string(),
        })
        .await
    }

    pub async fn set_donation_share_identities(
        &self,
        identities: Vec<DonationShareIdentity>,
    ) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::DonationShareIdentities { identities })
            .await
    }

    pub async fn share_donation(&self, donation: serde_json::Value) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::DonationShare { donation })
            .await
    }

    pub async fn set_donation_watches(
        &self,
        channels: Vec<DonationShareChannel>,
    ) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::DonationWatch { channels })
            .await
    }

    pub async fn watch_donations(
        &self,
        platform: Platform,
        channel_id: &str,
    ) -> Result<(), NetError> {
        let mut set = self.donation_watches.write().await;
        set.insert((platform, channel_id.to_string()));
        let channels = set
            .iter()
            .map(|(p, c)| DonationShareChannel {
                platform: *p,
                channel: c.clone(),
            })
            .collect();
        drop(set);
        self.send_ws(DesktopToBackendMessage::DonationWatch { channels })
            .await
    }

    pub async fn unwatch_all_donations(&self) -> Result<(), NetError> {
        self.send_ws(DesktopToBackendMessage::DonationWatch {
            channels: Vec::new(),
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
        // Backend `/api/channels-status` only accepts `twitch` and `kick` and rejects others with 400.
        let supported: Vec<&ChannelStatusQuery> = channels
            .iter()
            .filter(|q| matches!(q.platform, Platform::Twitch | Platform::Kick))
            .collect();
        if supported.is_empty() {
            return Ok(Vec::new());
        }

        #[derive(Serialize)]
        struct Body<'a> {
            channels: &'a [&'a ChannelStatusQuery],
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct BackendChannelStatusWire {
            platform: Platform,
            #[serde(alias = "channelId")]
            channel_login: String,
            is_live: bool,
            #[serde(default)]
            title: String,
            #[serde(default)]
            category_id: Option<String>,
            #[serde(default)]
            category_name: Option<String>,
            #[serde(default)]
            viewer_count: Option<u64>,
        }
        #[derive(Deserialize)]
        struct Resp {
            #[serde(default, alias = "statuses")]
            channels: Vec<BackendChannelStatusWire>,
        }

        let resp: Resp = self
            .post_json(
                "/api/channels-status",
                &Body {
                    channels: &supported,
                },
            )
            .await?;
        Ok(resp
            .channels
            .into_iter()
            .map(|c| StreamStatus {
                platform: c.platform,
                channel_id: c.channel_login,
                is_live: c.is_live,
                title: c.title,
                category_id: c.category_id,
                category_name: c.category_name,
                viewer_count: c.viewer_count,
            })
            .collect())
    }

    pub async fn fetch_stream_status(
        &self,
        platform: Platform,
        channel_id: &str,
    ) -> Result<StreamStatus, NetError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct BackendStreamStatusWire {
            is_live: bool,
            #[serde(default)]
            title: String,
            #[serde(default)]
            category_id: Option<String>,
            #[serde(default)]
            category_name: Option<String>,
            #[serde(default)]
            viewer_count: Option<u64>,
        }
        let path = format!(
            "/api/stream-status?platform={}&channelId={}",
            platform.as_str(),
            urlencoding::encode(channel_id)
        );
        let wire: BackendStreamStatusWire = self.get_json(&path).await?;
        Ok(StreamStatus {
            platform,
            channel_id: channel_id.to_string(),
            is_live: wire.is_live,
            title: wire.title,
            category_id: wire.category_id,
            category_name: wire.category_name,
            viewer_count: wire.viewer_count,
        })
    }

    pub async fn search_categories(
        &self,
        platform: Platform,
        query: &str,
    ) -> Result<Vec<CategorySearchResult>, NetError> {
        #[derive(Deserialize)]
        struct Resp {
            #[serde(default)]
            categories: Vec<CategorySearchResult>,
        }
        let path = format!(
            "/api/search-categories?platform={}&query={}",
            platform.as_str(),
            urlencoding::encode(query)
        );
        let resp: Resp = self.get_json(&path).await?;
        Ok(resp.categories)
    }

    pub async fn update_kick_stream(
        &self,
        channel_id: &str,
        user_access_token: &str,
        title: Option<&str>,
        category_id: Option<&str>,
    ) -> Result<(), NetError> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Body<'a> {
            platform: &'static str,
            channel_id: &'a str,
            user_access_token: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            title: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            category_id: Option<&'a str>,
        }
        #[derive(Deserialize)]
        struct Resp {
            #[serde(default)]
            ok: bool,
        }
        let resp: Resp = self
            .post_json(
                "/api/update-stream",
                &Body {
                    platform: "kick",
                    channel_id,
                    user_access_token,
                    title,
                    category_id,
                },
            )
            .await?;
        if !resp.ok {
            return Err(NetError::Protocol(
                "backend /api/update-stream returned ok=false".to_string(),
            ));
        }
        Ok(())
    }

    pub async fn fetch_user_profile(
        &self,
        platform: Platform,
        platform_user_id: &str,
        channel_slug: Option<&str>,
    ) -> Result<BackendUserProfileSnapshot, NetError> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Body<'a> {
            platform: Platform,
            platform_user_id: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            channel_slug: Option<&'a str>,
        }
        self.post_json(
            "/api/user-profile",
            &Body {
                platform,
                platform_user_id,
                channel_slug: channel_slug.filter(|s| !s.trim().is_empty()),
            },
        )
        .await
    }

    pub async fn fetch_user_card_metadata(
        &self,
        req: &BackendUserCardMetadataRequest,
    ) -> Result<BackendUserCardMetadataResponse, NetError> {
        self.post_json("/api/user-card-metadata", req).await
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

fn jittered_backoff(base: Duration, fraction: f64) -> Duration {
    let low = (1.0 - fraction).max(0.0);
    let high = 1.0 + fraction;
    let factor: f64 = rand::thread_rng().gen_range(low..=high);
    Duration::from_secs_f64((base.as_secs_f64() * factor).max(0.05))
}

fn is_routine_backend_ws_eof(err: &WsError) -> bool {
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
