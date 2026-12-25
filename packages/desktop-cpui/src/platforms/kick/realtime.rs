use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use reqwest::Client;
use serde::Deserialize;
use tokio::sync::watch;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tracing::{debug, info};
use url::Url;
use uuid::Uuid;

use crate::net::error::NetError;
use crate::net::http::build_http_client;

#[derive(Debug, Clone)]
pub struct KickRealtimeEvent {
    pub event: String,
    pub data: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct DiscoveryResponse {
    data: DiscoveryData,
}

#[derive(Debug, Deserialize)]
struct DiscoveryData {
    #[serde(default)]
    connections: Vec<DiscoveryConnection>,
}

#[derive(Debug, Deserialize)]
struct DiscoveryConnection {
    provider: String,
    #[serde(default)]
    credentials: Option<DiscoveryCredentials>,
}

#[derive(Debug, Deserialize)]
struct DiscoveryCredentials {
    url: String,
}

#[derive(Debug, Deserialize)]
struct AuthTokenResponse {
    data: AuthTokenData,
}

#[derive(Debug, Deserialize)]
struct AuthTokenData {
    token: String,
}

#[derive(Debug, Deserialize)]
struct CentrifugeFrame {
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    error: Option<CentrifugeError>,
    #[serde(default)]
    connect: Option<CentrifugeConnectResult>,
    #[serde(default)]
    subscribe: Option<serde_json::Value>,
    #[serde(default)]
    refresh: Option<CentrifugeLifetime>,
    #[serde(default)]
    push: Option<CentrifugePush>,
}

#[derive(Debug, Deserialize)]
struct CentrifugeError {
    code: i64,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CentrifugeConnectResult {
    #[serde(default)]
    ping: Option<u64>,
    #[serde(default)]
    expires: Option<bool>,
    #[serde(default)]
    ttl: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct CentrifugeLifetime {
    #[serde(default)]
    expires: Option<bool>,
    #[serde(default)]
    ttl: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct CentrifugePush {
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    pub_data: Option<CentrifugePub>,
    #[serde(default)]
    disconnect: Option<CentrifugeError>,
    #[serde(default)]
    unsubscribe: Option<CentrifugeError>,
}

// Rename `pub` field explicitly since `pub` is a Rust keyword.
#[derive(Debug, Deserialize)]
struct CentrifugePushRaw {
    #[serde(default)]
    channel: Option<String>,
    #[serde(rename = "pub", default)]
    publication: Option<CentrifugePub>,
    #[serde(default)]
    disconnect: Option<CentrifugeError>,
    #[serde(default)]
    unsubscribe: Option<CentrifugeError>,
}

#[derive(Debug, Deserialize)]
struct CentrifugePub {
    data: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct CentrifugeFrameRaw {
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    error: Option<CentrifugeError>,
    #[serde(default)]
    connect: Option<CentrifugeConnectResult>,
    #[serde(default)]
    subscribe: Option<serde_json::Value>,
    #[serde(default)]
    refresh: Option<CentrifugeLifetime>,
    #[serde(default)]
    push: Option<CentrifugePushRaw>,
}

impl From<CentrifugeFrameRaw> for CentrifugeFrame {
    fn from(raw: CentrifugeFrameRaw) -> Self {
        Self {
            id: raw.id,
            error: raw.error,
            connect: raw.connect,
            subscribe: raw.subscribe,
            refresh: raw.refresh,
            push: raw.push.map(|p| CentrifugePush {
                channel: p.channel,
                pub_data: p.publication,
                disconnect: p.disconnect,
                unsubscribe: p.unsubscribe,
            }),
        }
    }
}

pub async fn discover_kick_realtime_url(
    http: &Client,
    realtime_base_url: &str,
    client_id: &str,
) -> Result<String, NetError> {
    let url = format!("{}/connection", realtime_base_url.trim_end_matches('/'));
    let body = serde_json::json!({
        "client": { "id": client_id, "type": "web" },
        "capabilities": { "accepted_providers": [{ "provider": "centrifugo" }] }
    });
    let resp = http
        .post(&url)
        .header("Origin", "https://kick.com")
        .header(
            "User-Agent",
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36",
        )
        .json(&body)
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
    let parsed: DiscoveryResponse = serde_json::from_str(&text)?;
    let ws_url = parsed
        .data
        .connections
        .into_iter()
        .find(|c| c.provider == "centrifugo")
        .and_then(|c| c.credentials)
        .map(|c| c.url)
        .ok_or_else(|| {
            NetError::Protocol("Kick did not offer a centrifugo realtime connection".to_string())
        })?;
    validate_kick_ws_url(&ws_url, realtime_base_url)?;
    Ok(ws_url)
}

pub async fn request_kick_realtime_token(
    http: &Client,
    realtime_base_url: &str,
    client_id: &str,
) -> Result<String, NetError> {
    let url = format!(
        "{}/auth/connection",
        realtime_base_url.trim_end_matches('/')
    );
    let resp = http
        .post(&url)
        .header("Origin", "https://kick.com")
        .header(
            "User-Agent",
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36",
        )
        .json(&serde_json::json!({ "client_id": client_id }))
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
    let parsed: AuthTokenResponse = serde_json::from_str(&text)?;
    if parsed.data.token.is_empty() {
        return Err(NetError::Protocol(
            "Kick realtime token response was empty".to_string(),
        ));
    }
    Ok(parsed.data.token)
}

/// Runs a single Kick Centrifugo v2 WebSocket session until shutdown or error.
pub async fn run_kick_centrifugo_session<F, C>(
    realtime_base_url: &str,
    chatroom_id: u64,
    mut shutdown_rx: watch::Receiver<bool>,
    mut on_connected: C,
    mut on_event: F,
) -> Result<(), NetError>
where
    C: FnMut(),
    F: FnMut(KickRealtimeEvent),
{
    let http = build_http_client()?;
    let client_id = Uuid::new_v4().to_string();
    let (ws_url, token) = tokio::try_join!(
        discover_kick_realtime_url(&http, realtime_base_url, &client_id),
        request_kick_realtime_token(&http, realtime_base_url, &client_id),
    )?;

    let mut req = ws_url.into_client_request()?;
    req.headers_mut()
        .insert("Origin", HeaderValue::from_static("https://kick.com"));

    let (ws_stream, _) = connect_async(req).await?;
    let (mut writer, mut reader) = ws_stream.split();

    let channel_name = format!("chatrooms.{chatroom_id}.v2");
    let connect_cmd = serde_json::json!({
        "id": 1,
        "connect": { "token": token, "name": "js" }
    });
    writer
        .send(WsMessage::Text(connect_cmd.to_string().into()))
        .await?;

    let mut subscribed = false;
    let mut next_id: u64 = 2;
    let mut refresh_id: Option<u64> = None;
    let mut heartbeat_timeout: Option<Duration> = None;
    let mut last_frame = Instant::now();
    let mut refresh_at: Option<Instant> = None;

    loop {
        let heartbeat_deadline = heartbeat_timeout.map(|hb| last_frame + hb);
        let next_deadline = match (heartbeat_deadline, refresh_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let deadline_sleep = async {
            match next_deadline {
                Some(deadline) => {
                    tokio::time::sleep_until(tokio::time::Instant::from_std(deadline)).await;
                }
                None => std::future::pending::<()>().await,
            }
        };

        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    let _ = writer.close().await;
                    return Ok(());
                }
            }
            _ = deadline_sleep => {
                let now = Instant::now();
                if let Some(hb) = heartbeat_timeout
                    && now.duration_since(last_frame) >= hb
                {
                    return Err(NetError::Timeout("Kick Centrifugo heartbeat timed out".to_string()));
                }
                if let Some(deadline) = refresh_at
                    && now >= deadline
                {
                    refresh_at = None;
                    let new_token = request_kick_realtime_token(&http, realtime_base_url, &client_id).await?;
                    next_id += 1;
                    refresh_id = Some(next_id);
                    let refresh_cmd = serde_json::json!({
                        "id": next_id,
                        "refresh": { "token": new_token }
                    });
                    writer.send(WsMessage::Text(refresh_cmd.to_string().into())).await?;
                }
            }
            incoming = reader.next() => {
                match incoming {
                    Some(Ok(WsMessage::Text(text))) => {
                        last_frame = Instant::now();
                        for line in text.split('\n') {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            let raw_val: serde_json::Value = serde_json::from_str(trimmed)?;
                            if raw_val.as_object().is_some_and(|obj| obj.is_empty()) {
                                // Empty `{}` ping from Centrifugo server -> respond `{}`
                                writer.send(WsMessage::Text("{}".into())).await?;
                                continue;
                            }
                            let frame_raw: CentrifugeFrameRaw = serde_json::from_value(raw_val)?;
                            let frame: CentrifugeFrame = frame_raw.into();

                            if let Some(err) = frame.error {
                                return Err(NetError::Protocol(format!(
                                    "Kick Centrifugo error {}: {}",
                                    err.code,
                                    err.message.unwrap_or_default()
                                )));
                            }

                            if frame.id == Some(1)
                                && let Some(conn) = frame.connect
                                && !subscribed
                            {
                                if let Some(ping_secs) = conn.ping.filter(|&p| p > 0) {
                                    heartbeat_timeout = Some(Duration::from_secs(ping_secs + 10));
                                }
                                if conn.expires == Some(true)
                                    && let Some(ttl) = conn.ttl.filter(|&t| t > 0)
                                {
                                    let delay_ms = ttl.saturating_mul(800);
                                    refresh_at = Some(Instant::now() + Duration::from_millis(delay_ms));
                                }
                                let sub_cmd = serde_json::json!({
                                    "id": 2,
                                    "subscribe": { "channel": channel_name }
                                });
                                writer.send(WsMessage::Text(sub_cmd.to_string().into())).await?;
                            } else if frame.id == Some(2) && frame.subscribe.is_some() && !subscribed {
                                subscribed = true;
                                info!(chatroom_id, "subscribed to Kick Centrifugo channel");
                                on_connected();
                            } else if frame.id.is_some()
                                && frame.id == refresh_id
                                && let Some(ref_life) = frame.refresh
                            {
                                refresh_id = None;
                                if ref_life.expires == Some(true)
                                    && let Some(ttl) = ref_life.ttl.filter(|&t| t > 0)
                                {
                                    refresh_at = Some(Instant::now() + Duration::from_millis(ttl.saturating_mul(800)));
                                }
                            } else if let Some(push) = frame.push {
                                if let Some(disc) = push.disconnect.or(push.unsubscribe) {
                                    return Err(NetError::Disconnected(format!(
                                        "Kick Centrifugo subscription ended (code {})",
                                        disc.code
                                    )));
                                }
                                if subscribed
                                    && push.channel.as_deref() == Some(channel_name.as_str())
                                    && let Some(publication) = push.pub_data
                                {
                                    let payload_val = match publication.data {
                                        serde_json::Value::String(s) => {
                                            serde_json::from_str::<serde_json::Value>(&s)
                                                .unwrap_or(serde_json::Value::Null)
                                        }
                                        other => other,
                                    };
                                    if let Some(ev_name) = payload_val.get("event").and_then(|v| v.as_str())
                                        && let Some(ev_data) = payload_val.get("data")
                                    {
                                        let inner = match ev_data {
                                            serde_json::Value::String(s) => {
                                                serde_json::from_str::<serde_json::Value>(s)
                                                    .unwrap_or_else(|_| ev_data.clone())
                                            }
                                            other => other.clone(),
                                        };
                                        on_event(KickRealtimeEvent {
                                            event: ev_name.to_string(),
                                            data: inner,
                                        });
                                    } else {
                                        debug!(chatroom_id, "ignored unrecognized Kick publication");
                                    }
                                }
                            }
                        }
                    }
                    Some(Ok(WsMessage::Ping(p))) => {
                        last_frame = Instant::now();
                        let _ = writer.send(WsMessage::Pong(p)).await;
                    }
                    Some(Ok(WsMessage::Close(_))) | None => {
                        return Err(NetError::Disconnected("Kick Centrifugo WS closed".to_string()));
                    }
                    Some(Err(err)) => return Err(NetError::WebSocket(err)),
                    _ => {}
                }
            }
        }
    }
}

fn validate_kick_ws_url(ws_url: &str, realtime_base_url: &str) -> Result<(), NetError> {
    let parsed = Url::parse(ws_url)?;
    if parsed.scheme() == "wss"
        && parsed
            .host_str()
            .is_some_and(|h| h.ends_with(".platform.kick.com"))
    {
        return Ok(());
    }
    if let Ok(base) = Url::parse(realtime_base_url)
        && matches!(base.host_str(), Some("127.0.0.1" | "localhost" | "::1"))
        && matches!(parsed.scheme(), "ws" | "wss")
        && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "::1"))
    {
        return Ok(());
    }
    Err(NetError::Protocol(format!(
        "unexpected Kick realtime WebSocket URL: {ws_url}"
    )))
}
