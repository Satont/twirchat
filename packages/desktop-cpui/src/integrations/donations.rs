use std::time::{Duration, Instant};

use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use url::Url;

const DONATIONALERTS_API: &str = "https://www.donationalerts.com/api/v1";
const DONATIONALERTS_WS: &str = "wss://centrifugo.donationalerts.com/connection/websocket";
const DONATEPAY_API: &str = "https://donatepay.ru/api";
const DONATEPAY_WS: &str = "wss://centrifugo.donatepay.ru/connection/websocket";
const MEMEALERTS_API: &str = "https://memealerts.com/api/v1";
const MEMEALERTS_WS: &str = "wss://memealerts.com/connection/websocket";
const DONATEX_HUB: &str = "https://donatex.gg/api/public-donations-hub?affectsOnline=false";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
const LEGACY_PING_INTERVAL: Duration = Duration::from_secs(25);
const PING_GRACE: Duration = Duration::from_secs(10);
const SIGNALR_RECORD_SEP: char = '\u{001e}';

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DonationProvider {
    DonationAlerts,
    DonatePay,
    DonateX,
    MemeAlerts,
}

impl DonationProvider {
    pub const ALL: [DonationProvider; 4] = [
        DonationProvider::DonationAlerts,
        DonationProvider::DonatePay,
        DonationProvider::DonateX,
        DonationProvider::MemeAlerts,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            DonationProvider::DonationAlerts => "DonationAlerts",
            DonationProvider::DonatePay => "DonatePay",
            DonationProvider::DonateX => "DonateX",
            DonationProvider::MemeAlerts => "MemeAlerts",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DonationChatEntry {
    pub provider: DonationProvider,
    pub id: String,
    pub username: String,
    pub amount: String,
    pub currency: String,
    pub message: String,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone)]
pub enum DonationStatus {
    Connected(DonationProvider),
    Disconnected {
        provider: DonationProvider,
        error: Option<String>,
    },
    CredentialRejected(DonationProvider),
}

#[derive(Debug, thiserror::Error)]
pub enum DonationError {
    #[error("{0:?} rejected the credentials")]
    CredentialRejected(DonationProvider),
    #[error("HTTP error: {0}")]
    Http(String),
    #[error("HTTP status {0}")]
    HttpStatus(u16),
    #[error("invalid API response: {0}")]
    InvalidResponse(String),
    #[error("WebSocket error: {0}")]
    WebSocket(String),
    #[error("handshake timed out")]
    HandshakeTimeout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CentrifugoProtocol {
    Legacy,
    Modern,
}

fn parse_provider_id(val: Option<&Value>) -> Option<String> {
    let v = val?;
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if !trimmed.is_empty() && trimmed.len() <= 128 {
            return Some(trimmed.to_string());
        }
    } else if let Some(n) = v.as_u64() {
        return Some(n.to_string());
    }
    None
}

fn parse_amount(val: Option<&Value>) -> Option<String> {
    let v = val?;
    if let Some(s) = v.as_str() {
        let t = s.trim();
        let valid = !t.is_empty()
            && t.len() <= 32
            && t.split_once('.').map_or(
                t.bytes().all(|b| b.is_ascii_digit()),
                |(int_p, frac_p)| {
                    !int_p.is_empty()
                        && !frac_p.is_empty()
                        && int_p.bytes().all(|b| b.is_ascii_digit())
                        && frac_p.bytes().all(|b| b.is_ascii_digit())
                },
            );
        if valid {
            return Some(t.to_string());
        }
    } else if let Some(n) = v.as_f64()
        && n.is_finite()
        && n >= 0.0
    {
        return Some(if (n.fract()).abs() < 1e-9 {
            format!("{}", n.round() as u64)
        } else {
            format!("{n}")
        });
    }
    None
}

fn parse_currency(val: Option<&Value>) -> Option<String> {
    let s = val?.as_str()?.trim();
    if s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic()) {
        Some(s.to_ascii_uppercase())
    } else {
        None
    }
}

fn parse_donor(val: Option<&Value>) -> String {
    val.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(500).collect())
        .unwrap_or_else(|| "Anonymous".to_string())
}

fn parse_message_text(val: Option<&Value>) -> String {
    val.and_then(Value::as_str)
        .map(str::trim)
        .map(|s| s.chars().take(8_000).collect())
        .unwrap_or_default()
}

/// Normalizes a raw donation payload from DonationAlerts, DonatePay, DonateX, or MemeAlerts
/// into a `DonationChatEntry`.
pub fn normalize_donation(
    provider: DonationProvider,
    publication: &Value,
    received_at_ms: i64,
) -> Option<DonationChatEntry> {
    let owned_payload;
    let payload = if let Some(s) = publication.as_str() {
        owned_payload = serde_json::from_str::<Value>(s).ok()?;
        &owned_payload
    } else {
        publication
    };

    match provider {
        DonationProvider::DonationAlerts => {
            let id = parse_provider_id(payload.get("id"))?;
            let amount = parse_amount(payload.get("amount"))?;
            let currency = parse_currency(payload.get("currency"))?;
            let username = parse_donor(payload.get("username"));
            let is_audio = payload.get("message_type").and_then(Value::as_str) == Some("audio");
            let message = if is_audio {
                String::new()
            } else {
                parse_message_text(payload.get("message"))
            };
            Some(DonationChatEntry {
                provider,
                id,
                username,
                amount,
                currency,
                message,
                timestamp_ms: received_at_ms,
            })
        }
        DonationProvider::DonatePay => {
            let notif = payload.get("notification")?;
            if notif.get("type").and_then(Value::as_str) != Some("donation") {
                return None;
            }
            let id = parse_provider_id(notif.get("id"))?;
            let vars_val = notif.get("vars")?;
            let owned_vars;
            let vars = if let Some(s) = vars_val.as_str() {
                owned_vars = serde_json::from_str::<Value>(s).ok()?;
                &owned_vars
            } else {
                vars_val
            };
            let amount = parse_amount(vars.get("sum"))?;
            let username = parse_donor(vars.get("name"));
            let message = parse_message_text(vars.get("comment"));
            let currency = payload
                .get("transaction")
                .and_then(|t| parse_currency(t.get("currency")))
                .unwrap_or_else(|| "RUB".to_string());
            Some(DonationChatEntry {
                provider,
                id,
                username,
                amount,
                currency,
                message,
                timestamp_ms: received_at_ms,
            })
        }
        DonationProvider::MemeAlerts => {
            if payload.get("reason").and_then(Value::as_str) != Some("new") {
                return None;
            }
            let data = payload.get("data")?;
            let kind = data.get("type").and_then(Value::as_str)?;
            if kind != "currency" && kind != "coins" {
                return None;
            }
            let id = parse_provider_id(data.get("id"))?;
            let amount = parse_amount(data.get("amount"))?;
            let username = parse_donor(data.get("username"));
            let message = parse_message_text(data.get("message"));
            let currency = data
                .get("currencyName")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 80)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    if kind == "currency" {
                        "RUB".to_string()
                    } else {
                        "coins".to_string()
                    }
                });
            Some(DonationChatEntry {
                provider,
                id,
                username,
                amount,
                currency,
                message,
                timestamp_ms: received_at_ms,
            })
        }
        DonationProvider::DonateX => {
            let id = parse_provider_id(payload.get("id"))?;
            let amount = parse_amount(payload.get("amount"))?;
            let currency = parse_currency(payload.get("currency"))?;
            let username = parse_donor(payload.get("username"));
            let message = parse_message_text(payload.get("message"));
            Some(DonationChatEntry {
                provider,
                id,
                username,
                amount,
                currency,
                message,
                timestamp_ms: received_at_ms,
            })
        }
    }
}

#[derive(Debug, Clone)]
pub struct DonationEndpoints {
    pub donationalerts_api: String,
    pub donationalerts_ws: String,
    pub donatepay_api: String,
    pub donatepay_ws: String,
    pub memealerts_api: String,
    pub memealerts_ws: String,
    pub donatex_hub: String,
}

impl Default for DonationEndpoints {
    fn default() -> Self {
        Self {
            donationalerts_api: DONATIONALERTS_API.to_string(),
            donationalerts_ws: DONATIONALERTS_WS.to_string(),
            donatepay_api: DONATEPAY_API.to_string(),
            donatepay_ws: DONATEPAY_WS.to_string(),
            memealerts_api: MEMEALERTS_API.to_string(),
            memealerts_ws: MEMEALERTS_WS.to_string(),
            donatex_hub: DONATEX_HUB.to_string(),
        }
    }
}

pub struct DonationConnectorHandle {
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl DonationConnectorHandle {
    pub fn stop(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for DonationConnectorHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Spawns a live donation connector for the given provider & credential (OAuth access token or
/// DonatePay API key). Emits normalized `DonationChatEntry` items and status transitions.
pub fn spawn_donation_connector(
    provider: DonationProvider,
    credential: String,
    endpoints: DonationEndpoints,
    donation_tx: mpsc::UnboundedSender<DonationChatEntry>,
    status_tx: mpsc::UnboundedSender<DonationStatus>,
) -> DonationConnectorHandle {
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    tokio::spawn(async move {
        let res = run_donation_connector(
            provider,
            &credential,
            &endpoints,
            &donation_tx,
            &status_tx,
            shutdown_rx,
        )
        .await;
        match res {
            Ok(()) => {
                let _ = status_tx.send(DonationStatus::Disconnected {
                    provider,
                    error: None,
                });
            }
            Err(DonationError::CredentialRejected(p)) => {
                let _ = status_tx.send(DonationStatus::CredentialRejected(p));
            }
            Err(err) => {
                let _ = status_tx.send(DonationStatus::Disconnected {
                    provider,
                    error: Some(err.to_string()),
                });
            }
        }
    });
    DonationConnectorHandle {
        shutdown_tx: Some(shutdown_tx),
    }
}

async fn run_donation_connector(
    provider: DonationProvider,
    credential: &str,
    endpoints: &DonationEndpoints,
    donation_tx: &mpsc::UnboundedSender<DonationChatEntry>,
    status_tx: &mpsc::UnboundedSender<DonationStatus>,
    shutdown_rx: oneshot::Receiver<()>,
) -> Result<(), DonationError> {
    let http = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("TwirChat-CPUI/0.1")
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());

    match provider {
        DonationProvider::DonatePay => {
            let profile_url = format!(
                "{}/v1/user?access_token={}",
                endpoints.donatepay_api.trim_end_matches('/'),
                urlencoding::encode(credential)
            );
            let profile = fetch_json(
                &http,
                reqwest::Method::GET,
                &profile_url,
                None,
                None,
                provider,
            )
            .await?;
            if profile.get("status").and_then(Value::as_str) == Some("error")
                && profile.get("message").and_then(Value::as_str) == Some("Incorrect token")
            {
                return Err(DonationError::CredentialRejected(provider));
            }
            let user_id = parse_provider_id(profile.get("data").and_then(|d| d.get("id")))
                .ok_or_else(|| {
                    DonationError::InvalidResponse("missing DonatePay user id".to_string())
                })?;

            let token_url = format!(
                "{}/v2/socket/token",
                endpoints.donatepay_api.trim_end_matches('/')
            );
            let token_res = fetch_json(
                &http,
                reqwest::Method::POST,
                &token_url,
                None,
                Some(json!({ "access_token": credential })),
                provider,
            )
            .await?;
            let sock_token = token_res
                .get("token")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    DonationError::InvalidResponse("missing DonatePay socket token".to_string())
                })?
                .to_string();

            let channel = format!("notifications#{user_id}");
            run_centrifugo_loop(
                CentrifugoLoopConfig {
                    provider,
                    protocol: CentrifugoProtocol::Legacy,
                    ws_url: &endpoints.donatepay_ws,
                    token: &sock_token,
                    donation_tx,
                    status_tx,
                },
                move |_client| {
                    let ch = channel.clone();
                    async move { Ok((ch, None)) }
                },
                shutdown_rx,
            )
            .await
        }
        DonationProvider::DonationAlerts | DonationProvider::MemeAlerts => {
            let (api_base, ws_url, protocol) = if provider == DonationProvider::DonationAlerts {
                (
                    endpoints
                        .donationalerts_api
                        .trim_end_matches('/')
                        .to_string(),
                    endpoints.donationalerts_ws.clone(),
                    CentrifugoProtocol::Legacy,
                )
            } else {
                (
                    endpoints.memealerts_api.trim_end_matches('/').to_string(),
                    endpoints.memealerts_ws.clone(),
                    CentrifugoProtocol::Modern,
                )
            };
            let auth_header = format!("Bearer {credential}");
            let profile_url = format!("{api_base}/user/oauth");
            let profile = fetch_json(
                &http,
                reqwest::Method::GET,
                &profile_url,
                Some(&auth_header),
                None,
                provider,
            )
            .await?;
            let data = profile
                .get("data")
                .ok_or_else(|| DonationError::InvalidResponse("missing data object".to_string()))?;
            let user_id = parse_provider_id(data.get("id"))
                .ok_or_else(|| DonationError::InvalidResponse("missing user id".to_string()))?;
            let sock_token = data
                .get("socket_connection_token")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    DonationError::InvalidResponse("missing socket_connection_token".to_string())
                })?
                .to_string();
            let channel = format!("$alerts:donation_{user_id}");
            let sub_url = format!("{api_base}/centrifuge/subscribe");
            let http_sub = http.clone();

            run_centrifugo_loop(
                CentrifugoLoopConfig {
                    provider,
                    protocol,
                    ws_url: &ws_url,
                    token: &sock_token,
                    donation_tx,
                    status_tx,
                },
                move |client_id| {
                    let http_c = http_sub.clone();
                    let url_c = sub_url.clone();
                    let auth_c = auth_header.clone();
                    let ch_c = channel.clone();
                    async move {
                        let reply = fetch_json(
                            &http_c,
                            reqwest::Method::POST,
                            &url_c,
                            Some(&auth_c),
                            Some(json!({ "channels": [ch_c], "client": client_id })),
                            provider,
                        )
                        .await?;
                        let sub_token = reply
                            .get("channels")
                            .and_then(Value::as_array)
                            .and_then(|arr| {
                                arr.iter().find(|c| {
                                    c.get("channel").and_then(Value::as_str) == Some(ch_c.as_str())
                                })
                            })
                            .and_then(|c| c.get("token"))
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .ok_or_else(|| {
                                DonationError::InvalidResponse(
                                    "channel subscription not authorized".to_string(),
                                )
                            })?
                            .to_string();
                        Ok((ch_c, Some(sub_token)))
                    }
                },
                shutdown_rx,
            )
            .await
        }
        DonationProvider::DonateX => {
            run_donatex_signalr(
                &http,
                &endpoints.donatex_hub,
                credential,
                donation_tx,
                status_tx,
                shutdown_rx,
            )
            .await
        }
    }
}

async fn fetch_json(
    http: &reqwest::Client,
    method: reqwest::Method,
    url: &str,
    auth: Option<&str>,
    body: Option<Value>,
    provider: DonationProvider,
) -> Result<Value, DonationError> {
    let mut req = http.request(method, url);
    if let Some(a) = auth {
        req = req.header(reqwest::header::AUTHORIZATION, a);
    }
    if let Some(b) = body {
        req = req.json(&b);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| DonationError::Http(e.to_string()))?;
    let status = resp.status().as_u16();
    if status == 401 || status == 403 {
        return Err(DonationError::CredentialRejected(provider));
    }
    if !resp.status().is_success() {
        return Err(DonationError::HttpStatus(status));
    }
    resp.json()
        .await
        .map_err(|e| DonationError::InvalidResponse(e.to_string()))
}

struct CentrifugoLoopConfig<'a> {
    provider: DonationProvider,
    protocol: CentrifugoProtocol,
    ws_url: &'a str,
    token: &'a str,
    donation_tx: &'a mpsc::UnboundedSender<DonationChatEntry>,
    status_tx: &'a mpsc::UnboundedSender<DonationStatus>,
}

async fn run_centrifugo_loop<F, Fut>(
    cfg: CentrifugoLoopConfig<'_>,
    subscribe_fn: F,
    mut shutdown_rx: oneshot::Receiver<()>,
) -> Result<(), DonationError>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<(String, Option<String>), DonationError>>,
{
    let CentrifugoLoopConfig {
        provider,
        protocol,
        ws_url,
        token,
        donation_tx,
        status_tx,
    } = cfg;
    let (ws_stream, _) = connect_async(ws_url)
        .await
        .map_err(|e| DonationError::WebSocket(e.to_string()))?;
    let (mut write, mut read) = ws_stream.split();
    let legacy = protocol == CentrifugoProtocol::Legacy;

    let connect_cmd = if legacy {
        json!({ "id": 1, "params": { "token": token } })
    } else {
        json!({ "id": 1, "connect": { "token": token } })
    };
    write
        .send(WsMessage::Text(connect_cmd.to_string().into()))
        .await
        .map_err(|e| DonationError::WebSocket(e.to_string()))?;

    let mut subscribed_channel: Option<String> = None;
    let mut ping_interval: Option<Duration> = None;
    let mut needs_pong = false;
    let mut last_activity = Instant::now();
    let mut ping_id: u64 = 2;
    let handshake_deadline = tokio::time::sleep(HANDSHAKE_TIMEOUT);
    tokio::pin!(handshake_deadline);

    let mut legacy_ping_tick = tokio::time::interval(LEGACY_PING_INTERVAL);
    legacy_ping_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = &mut shutdown_rx => {
                let _ = write.close().await;
                return Ok(());
            }
            () = &mut handshake_deadline, if subscribed_channel.is_none() => {
                return Err(DonationError::HandshakeTimeout);
            }
            _ = legacy_ping_tick.tick(), if subscribed_channel.is_some() => {
                if legacy {
                    ping_id += 1;
                    let ping_cmd = json!({ "id": ping_id, "method": 7 });
                    if write.send(WsMessage::Text(ping_cmd.to_string().into())).await.is_err() {
                        return Err(DonationError::WebSocket("ping send failed".to_string()));
                    }
                } else if let Some(pi) = ping_interval
                    && last_activity.elapsed() > pi + PING_GRACE
                {
                    return Err(DonationError::WebSocket("heartbeat timeout".to_string()));
                }
            }
            maybe_msg = read.next() => {
                match maybe_msg {
                    None => return Err(DonationError::WebSocket("socket closed".to_string())),
                    Some(Err(e)) => return Err(DonationError::WebSocket(e.to_string())),
                    Some(Ok(WsMessage::Close(_))) => {
                        return Err(DonationError::WebSocket("socket closed".to_string()));
                    }
                    Some(Ok(WsMessage::Ping(p))) => {
                        let _ = write.send(WsMessage::Pong(p)).await;
                    }
                    Some(Ok(WsMessage::Text(text))) => {
                        last_activity = Instant::now();
                        for line in text.split('\n').map(str::trim).filter(|l| !l.is_empty()) {
                            let val: Value = serde_json::from_str(line)
                                .map_err(|e| DonationError::InvalidResponse(e.to_string()))?;
                            if let Some(err) = val.get("error") {
                                return Err(DonationError::WebSocket(format!("command rejected: {err}")));
                            }
                            if !legacy && needs_pong && val.as_object().is_some_and(|m| m.is_empty()) {
                                let _ = write.send(WsMessage::Text("{}".into())).await;
                                continue;
                            }
                            let id = val.get("id").and_then(Value::as_u64);
                            if id == Some(1) && subscribed_channel.is_none() {
                                let conn_res = if legacy { val.get("result") } else { val.get("connect") };
                                let client_id = conn_res
                                    .and_then(|c| c.get("client"))
                                    .and_then(Value::as_str)
                                    .filter(|s| !s.is_empty())
                                    .ok_or_else(|| DonationError::InvalidResponse("missing client id".to_string()))?
                                    .to_string();
                                if !legacy {
                                    if let Some(p) = conn_res.and_then(|c| c.get("ping")).and_then(Value::as_u64)
                                        && p > 0
                                    {
                                        ping_interval = Some(Duration::from_secs(p));
                                    }
                                    needs_pong = conn_res
                                        .and_then(|c| c.get("pong"))
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false);
                                }
                                let (ch, sub_token) = subscribe_fn(client_id).await?;
                                let mut params = serde_json::Map::new();
                                params.insert("channel".to_string(), json!(ch));
                                if let Some(t) = sub_token {
                                    params.insert("token".to_string(), json!(t));
                                }
                                let sub_cmd = if legacy {
                                    json!({ "id": 2, "method": 1, "params": Value::Object(params) })
                                } else {
                                    json!({ "id": 2, "subscribe": Value::Object(params) })
                                };
                                write
                                    .send(WsMessage::Text(sub_cmd.to_string().into()))
                                    .await
                                    .map_err(|e| DonationError::WebSocket(e.to_string()))?;
                                subscribed_channel = Some(ch);
                                continue;
                            }
                            if id == Some(2) {
                                let _ = status_tx.send(DonationStatus::Connected(provider));
                                continue;
                            }
                            let Some(ref target_channel) = subscribed_channel else {
                                continue;
                            };
                            if legacy {
                                if id.is_some() {
                                    continue;
                                }
                                if let Some(res) = val.get("result")
                                    && res.get("channel").and_then(Value::as_str) == Some(target_channel.as_str())
                                {
                                    let push_type = res.get("type").and_then(Value::as_u64);
                                    if push_type == Some(3) {
                                        return Err(DonationError::WebSocket("subscription ended".to_string()));
                                    }
                                    if (push_type.is_none() || push_type == Some(0))
                                        && let Some(pub_data) = res.get("data").and_then(|d| d.get("data"))
                                        && let Some(entry) = normalize_donation(
                                            provider,
                                            pub_data,
                                            Utc::now().timestamp_millis(),
                                        )
                                    {
                                        let _ = donation_tx.send(entry);
                                    }
                                }
                            } else if let Some(push) = val.get("push") {
                                if push.get("disconnect").is_some()
                                    || (push.get("channel").and_then(Value::as_str) == Some(target_channel.as_str())
                                        && push.get("unsubscribe").is_some())
                                {
                                    return Err(DonationError::WebSocket("subscription ended".to_string()));
                                }
                                if push.get("channel").and_then(Value::as_str) == Some(target_channel.as_str())
                                    && let Some(pub_data) = push.get("pub").and_then(|p| p.get("data"))
                                    && let Some(entry) = normalize_donation(
                                        provider,
                                        pub_data,
                                        Utc::now().timestamp_millis(),
                                    )
                                {
                                    let _ = donation_tx.send(entry);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Connects to DonateX ASP.NET Core SignalR Hub over WebSockets using the SignalR JSON Hub
/// Protocol (`\x1e` record separator, `/negotiate?negotiateVersion=1`, `DonationCreated` target).
async fn run_donatex_signalr(
    http: &reqwest::Client,
    hub_url: &str,
    access_token: &str,
    donation_tx: &mpsc::UnboundedSender<DonationChatEntry>,
    status_tx: &mpsc::UnboundedSender<DonationStatus>,
    mut shutdown_rx: oneshot::Receiver<()>,
) -> Result<(), DonationError> {
    let mut parsed =
        Url::parse(hub_url).map_err(|e| DonationError::InvalidResponse(e.to_string()))?;
    let mut neg_url = parsed.clone();
    let new_path = format!("{}/negotiate", neg_url.path().trim_end_matches('/'));
    neg_url.set_path(&new_path);
    neg_url
        .query_pairs_mut()
        .append_pair("negotiateVersion", "1");

    let auth_header = format!("Bearer {access_token}");
    let neg_json = fetch_json(
        http,
        reqwest::Method::POST,
        neg_url.as_str(),
        Some(&auth_header),
        None,
        DonationProvider::DonateX,
    )
    .await?;

    let ws_scheme = match parsed.scheme() {
        "https" => "wss",
        "http" => "ws",
        _ => "wss",
    };
    let _ = parsed.set_scheme(ws_scheme);
    if let Some(conn_token) = neg_json
        .get("connectionToken")
        .or_else(|| neg_json.get("connectionId"))
        .and_then(Value::as_str)
    {
        parsed.query_pairs_mut().append_pair("id", conn_token);
    }

    let mut req = parsed
        .as_str()
        .into_client_request()
        .map_err(|e| DonationError::WebSocket(e.to_string()))?;
    req.headers_mut().insert(
        reqwest::header::AUTHORIZATION,
        auth_header
            .parse()
            .map_err(|e| DonationError::WebSocket(format!("invalid auth header: {e}")))?,
    );

    let (ws_stream, _) = connect_async(req)
        .await
        .map_err(|e| DonationError::WebSocket(e.to_string()))?;
    let (mut write, mut read) = ws_stream.split();

    // SignalR handshake request
    let hs = format!(r#"{{"protocol":"json","version":1}}{SIGNALR_RECORD_SEP}"#);
    write
        .send(WsMessage::Text(hs.into()))
        .await
        .map_err(|e| DonationError::WebSocket(e.to_string()))?;

    let mut handshaken = false;
    let mut ping_tick = tokio::time::interval(Duration::from_secs(15));
    ping_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = &mut shutdown_rx => {
                let _ = write.close().await;
                return Ok(());
            }
            _ = ping_tick.tick(), if handshaken => {
                let ping = format!(r#"{{"type":6}}{SIGNALR_RECORD_SEP}"#);
                if write.send(WsMessage::Text(ping.into())).await.is_err() {
                    return Err(DonationError::WebSocket("SignalR ping failed".to_string()));
                }
            }
            maybe_msg = read.next() => {
                match maybe_msg {
                    None => return Err(DonationError::WebSocket("SignalR closed".to_string())),
                    Some(Err(e)) => return Err(DonationError::WebSocket(e.to_string())),
                    Some(Ok(WsMessage::Close(_))) => {
                        return Err(DonationError::WebSocket("SignalR closed".to_string()));
                    }
                    Some(Ok(WsMessage::Text(text))) => {
                        for record in text.split(SIGNALR_RECORD_SEP).map(str::trim).filter(|s| !s.is_empty()) {
                            let val: Value = serde_json::from_str(record)
                                .map_err(|e| DonationError::InvalidResponse(e.to_string()))?;
                            if !handshaken {
                                if let Some(err) = val.get("error").and_then(Value::as_str) {
                                    return Err(DonationError::WebSocket(err.to_string()));
                                }
                                handshaken = true;
                                let _ = status_tx.send(DonationStatus::Connected(DonationProvider::DonateX));
                                continue;
                            }
                            let msg_type = val.get("type").and_then(Value::as_u64).unwrap_or(0);
                            match msg_type {
                                // Type 1: Invocation
                                1 => {
                                    if val.get("target").and_then(Value::as_str) == Some("DonationCreated")
                                        && let Some(arg0) = val.get("arguments").and_then(Value::as_array).and_then(|a| a.first())
                                        && let Some(entry) = normalize_donation(
                                            DonationProvider::DonateX,
                                            arg0,
                                            Utc::now().timestamp_millis(),
                                        )
                                    {
                                        let _ = donation_tx.send(entry);
                                    }
                                }
                                // Type 7: Close
                                7 => {
                                    return Err(DonationError::WebSocket("SignalR hub requested close".to_string()));
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
