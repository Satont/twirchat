use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Router, body::Bytes};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, mpsc, oneshot, watch};
use tokio::time::Instant as TokioInstant;
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use url::Url;

use crate::config::DESKTOP_CLIENT_SECRET_HEADER;
use crate::net::pkce::{generate_code_challenge, generate_code_verifier, generate_state};
use crate::store::{Database, StoreError};

const DONATIONALERTS_API: &str = "https://www.donationalerts.com/api/v1";
const DONATIONALERTS_WS: &str = "wss://centrifugo.donationalerts.com/connection/websocket";
const DONATIONALERTS_AUTHORIZE: &str = "https://www.donationalerts.com/oauth/authorize";
const DONATIONALERTS_OAUTH_PORT: u16 = 45_826;
const DONATIONALERTS_CALLBACK_PATH: &str = "/auth/donationalerts/implicit";

const DONATEPAY_API: &str = "https://donatepay.ru/api";
const DONATEPAY_WS: &str = "wss://centrifugo.donatepay.ru/connection/websocket";

const MEMEALERTS_API: &str = "https://memealerts.com/api/v1";
const MEMEALERTS_WS: &str = "wss://memealerts.com/connection/websocket";
const MEMEALERTS_ORIGIN: &str = "https://memealerts.com";
const MEMEALERTS_CALLBACK_PATH: &str = "/auth/donations/callback";

const DONATEX_HUB: &str = "https://donatex.gg/api/public-donations-hub?affectsOnline=false";
const DONATEX_CONNECT_BASE: &str = "https://donatex.gg/api/connect";
const DONATEX_OAUTH_PORT: u16 = 45_827;
const DONATEX_CALLBACK_PATH: &str = "/auth/donatex/callback";
const DONATEX_SCOPE: &str = "offline_access donations.subscribe";
const DONATEX_REQUIRED_SCOPE: &str = "donations.subscribe";

const STREAMLABS_WS: &str = "wss://sockets.streamlabs.com/socket.io/";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const OAUTH_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);
const LEGACY_PING_INTERVAL: Duration = Duration::from_secs(25);
const PING_GRACE: Duration = Duration::from_secs(10);
const REFRESH_MARGIN_MS: i64 = 60_000;
const MIN_RECONNECT_DELAY: Duration = Duration::from_secs(1);
const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(60);
const SIGNALR_RECORD_SEP: char = '\u{001e}';

pub use crate::model::DonationProvider;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DonationChatEntry {
    pub provider: DonationProvider,
    pub id: String,
    pub username: String,
    pub amount: String,
    pub currency: String,
    pub message: String,
    #[serde(rename = "timestamp", alias = "timestampMs")]
    pub timestamp_ms: i64,
}

impl DonationChatEntry {
    /// Formats `<amount> <currency>` trimmed identically to GPUIX `donationAmount()`.
    pub fn amount_display(&self) -> String {
        format!("{} {}", self.amount, self.currency)
            .trim_end()
            .to_string()
    }

    /// Parses a wire `shared_donation` JSON payload into a `DonationChatEntry`, tolerating both
    /// integer and floating-point `timestamp` fields.
    pub fn from_wire_value(val: &Value) -> Option<Self> {
        if let Ok(entry) = serde_json::from_value::<Self>(val.clone()) {
            return Some(entry);
        }
        let provider: DonationProvider =
            serde_json::from_value(val.get("provider")?.clone()).ok()?;
        let id = val.get("id")?.as_str()?.trim();
        if id.is_empty() {
            return None;
        }
        let username = val
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or("Anonymous")
            .to_string();
        let amount = val.get("amount")?.as_str()?.to_string();
        let currency = val
            .get("currency")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let message = val
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let ts_val = val.get("timestamp").or_else(|| val.get("timestampMs"))?;
        let timestamp_ms = ts_val.as_i64().or_else(|| {
            ts_val
                .as_f64()
                .filter(|f| f.is_finite())
                .map(|f| f.round() as i64)
        })?;
        Some(Self {
            provider,
            id: id.to_string(),
            username,
            amount,
            currency,
            message,
            timestamp_ms,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DonationCredential {
    DonationAlerts {
        access_token: String,
        expires_at_ms: Option<i64>,
    },
    DonatePay {
        api_key: String,
    },
    Streamlabs {
        socket_token: String,
    },
    DonateX {
        access_token: String,
        refresh_token: Option<String>,
        expires_at_ms: Option<i64>,
    },
    MemeAlerts {
        access_token: String,
        refresh_token: Option<String>,
        expires_at_ms: Option<i64>,
    },
}

impl DonationCredential {
    pub const fn provider(&self) -> DonationProvider {
        match self {
            DonationCredential::DonationAlerts { .. } => DonationProvider::DonationAlerts,
            DonationCredential::DonatePay { .. } => DonationProvider::DonatePay,
            DonationCredential::DonateX { .. } => DonationProvider::DonateX,
            DonationCredential::MemeAlerts { .. } => DonationProvider::MemeAlerts,
            DonationCredential::Streamlabs { .. } => DonationProvider::Streamlabs,
        }
    }

    pub fn access_token(&self) -> &str {
        match self {
            DonationCredential::DonationAlerts { access_token, .. }
            | DonationCredential::DonateX { access_token, .. }
            | DonationCredential::MemeAlerts { access_token, .. } => access_token,
            DonationCredential::DonatePay { api_key } => api_key,
            DonationCredential::Streamlabs { socket_token } => socket_token,
        }
    }

    pub fn has_refresh_token(&self) -> bool {
        match self {
            DonationCredential::DonateX { refresh_token, .. }
            | DonationCredential::MemeAlerts { refresh_token, .. } => refresh_token
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty()),
            DonationCredential::DonationAlerts { .. }
            | DonationCredential::DonatePay { .. }
            | DonationCredential::Streamlabs { .. } => false,
        }
    }

    pub fn refresh_token(&self) -> Option<&str> {
        match self {
            DonationCredential::DonateX { refresh_token, .. }
            | DonationCredential::MemeAlerts { refresh_token, .. } => {
                refresh_token.as_deref().filter(|s| !s.trim().is_empty())
            }
            DonationCredential::DonationAlerts { .. }
            | DonationCredential::DonatePay { .. }
            | DonationCredential::Streamlabs { .. } => None,
        }
    }

    pub fn expires_at_ms(&self) -> Option<i64> {
        match self {
            DonationCredential::DonationAlerts { expires_at_ms, .. }
            | DonationCredential::DonateX { expires_at_ms, .. }
            | DonationCredential::MemeAlerts { expires_at_ms, .. } => *expires_at_ms,
            DonationCredential::DonatePay { .. } | DonationCredential::Streamlabs { .. } => None,
        }
    }

    /// Parses either GPUIX's decrypted JSON payloads or a raw manually-pasted token/API key.
    pub fn parse_stored(provider: DonationProvider, raw: &str) -> Result<Self, DonationError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(DonationError::InvalidCredential(
                "Empty donation credential".to_string(),
            ));
        }

        if provider == DonationProvider::DonatePay {
            if trimmed.len() > 4096 || trimmed.chars().any(char::is_whitespace) {
                return Err(DonationError::InvalidCredential(
                    "Invalid DonatePay API key".to_string(),
                ));
            }
            return Ok(DonationCredential::DonatePay {
                api_key: trimmed.to_string(),
            });
        }

        if provider == DonationProvider::Streamlabs {
            if trimmed.len() > 4096 || trimmed.chars().any(char::is_whitespace) {
                return Err(DonationError::InvalidCredential(
                    "Invalid Streamlabs Socket API token".to_string(),
                ));
            }
            return Ok(DonationCredential::Streamlabs {
                socket_token: trimmed.to_string(),
            });
        }

        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) {
            let access_token = map
                .get("accessToken")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 8192)
                .ok_or_else(|| {
                    DonationError::InvalidCredential(
                        "Saved credentials missing accessToken".to_string(),
                    )
                })?
                .to_string();
            let expires_at_ms = map
                .get("expiresAt")
                .and_then(Value::as_i64)
                .filter(|&v| v > 0);
            let refresh_token = map
                .get("refreshToken")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty() && s.len() <= 8192)
                .map(str::to_string);

            return match provider {
                DonationProvider::DonationAlerts => Ok(DonationCredential::DonationAlerts {
                    access_token,
                    expires_at_ms,
                }),
                DonationProvider::DonateX => Ok(DonationCredential::DonateX {
                    access_token,
                    refresh_token,
                    expires_at_ms,
                }),
                DonationProvider::MemeAlerts => Ok(DonationCredential::MemeAlerts {
                    access_token,
                    refresh_token,
                    expires_at_ms,
                }),
                DonationProvider::DonatePay | DonationProvider::Streamlabs => unreachable!(),
            };
        }

        // Graceful fallback for manually pasted raw bearer token.
        if trimmed.len() > 8192 || trimmed.chars().any(char::is_whitespace) {
            return Err(DonationError::InvalidCredential(
                "Invalid donation access token".to_string(),
            ));
        }
        Ok(match provider {
            DonationProvider::DonationAlerts => DonationCredential::DonationAlerts {
                access_token: trimmed.to_string(),
                expires_at_ms: None,
            },
            DonationProvider::DonateX => DonationCredential::DonateX {
                access_token: trimmed.to_string(),
                refresh_token: None,
                expires_at_ms: None,
            },
            DonationProvider::MemeAlerts => DonationCredential::MemeAlerts {
                access_token: trimmed.to_string(),
                refresh_token: None,
                expires_at_ms: None,
            },
            DonationProvider::DonatePay | DonationProvider::Streamlabs => unreachable!(),
        })
    }

    /// Serializes into GPUIX's exact plaintext payload prior to AES-256-GCM encryption.
    pub fn serialize_for_storage(&self) -> String {
        match self {
            DonationCredential::DonatePay { api_key } => api_key.clone(),
            DonationCredential::Streamlabs { socket_token } => socket_token.clone(),
            DonationCredential::DonationAlerts {
                access_token,
                expires_at_ms,
            } => match expires_at_ms {
                Some(exp) => json!({
                    "accessToken": access_token,
                    "expiresAt": exp,
                })
                .to_string(),
                None => access_token.clone(),
            },
            DonationCredential::DonateX {
                access_token,
                refresh_token,
                expires_at_ms,
            }
            | DonationCredential::MemeAlerts {
                access_token,
                refresh_token,
                expires_at_ms,
            } => match (refresh_token, expires_at_ms) {
                (Some(rt), Some(exp)) => json!({
                    "accessToken": access_token,
                    "refreshToken": rt,
                    "expiresAt": exp,
                })
                .to_string(),
                (Some(rt), None) => json!({
                    "accessToken": access_token,
                    "refreshToken": rt,
                })
                .to_string(),
                (None, Some(exp)) => json!({
                    "accessToken": access_token,
                    "expiresAt": exp,
                })
                .to_string(),
                (None, None) => access_token.clone(),
            },
        }
    }
}

/// Restores saved credentials from GPUIX `secret:donations:<slug>` (falling back to legacy
/// `secret:donation_cred_<slug>`).
pub fn load_saved_donation_credential(
    db: &Database,
    provider: DonationProvider,
) -> Option<DonationCredential> {
    let raw = db
        .get_encrypted_secret(provider.secret_name())
        .ok()
        .flatten()
        .or_else(|| {
            db.get_encrypted_secret(provider.legacy_secret_name())
                .ok()
                .flatten()
        })?;
    DonationCredential::parse_stored(provider, &raw).ok()
}

/// Persists credentials under GPUIX's exact encrypted key `secret:donations:<slug>`.
pub fn save_donation_credential(
    db: &Database,
    credential: &DonationCredential,
) -> Result<(), StoreError> {
    db.set_encrypted_secret(
        credential.provider().secret_name(),
        &credential.serialize_for_storage(),
    )
}

/// Removes both GPUIX and legacy encrypted credential rows for `provider`.
pub fn delete_donation_credential(
    db: &Database,
    provider: DonationProvider,
) -> Result<(), StoreError> {
    db.delete_encrypted_secret(provider.secret_name())?;
    db.delete_encrypted_secret(provider.legacy_secret_name())?;
    Ok(())
}

/// Reads GPUIX's `donations:share-off:<slug>` opt-out row.
/// Returns `true` (sharing ON by default) for shareable providers unless opted out (`"1"`),
/// and always returns `false` for `MemeAlerts`.
pub fn load_donation_sharing(db: &Database, provider: DonationProvider) -> bool {
    let Some(key) = provider.share_opt_out_key() else {
        return false;
    };
    match db.get_client_identity(key) {
        Ok(Some(val)) => {
            let trimmed = val.trim();
            trimmed.is_empty() || trimmed == "0"
        }
        Ok(None) | Err(_) => true,
    }
}

/// Persists GPUIX's `donations:share-off:<slug>` opt-out row (`"1"` when disabled; deleted when ON).
pub fn save_donation_sharing(
    db: &Database,
    provider: DonationProvider,
    enabled: bool,
) -> Result<(), StoreError> {
    let Some(key) = provider.share_opt_out_key() else {
        return Ok(());
    };
    if enabled {
        db.delete_client_identity(key)
    } else {
        db.set_client_identity(key, "1")
    }
}

#[derive(Debug, Clone)]
pub enum DonationStatus {
    Authorizing(DonationProvider),
    Connecting(DonationProvider),
    Connected(DonationProvider),
    Reconnecting {
        provider: DonationProvider,
        error: String,
    },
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
    #[error("{0} authorization expired. Connect again.")]
    ReconnectRequired(String),
    #[error("{0} is not enabled yet.")]
    OAuthNotEnabled(String),
    #[error("{0}")]
    OAuthFailed(String),
    #[error("invalid credentials: {0}")]
    InvalidCredential(String),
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CentrifugoPhase {
    Connecting,
    Authorizing,
    Subscribing,
    Subscribed,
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
        DonationProvider::Streamlabs => normalize_streamlabs_donations(payload, received_at_ms)
            .into_iter()
            .next(),
    }
}

/// Normalizes a Streamlabs Socket API `event` payload, supporting multi-item `message` batches.
pub fn normalize_streamlabs_donations(
    publication: &Value,
    received_at_ms: i64,
) -> Vec<DonationChatEntry> {
    let owned_payload;
    let payload = if let Some(s) = publication.as_str() {
        let Ok(parsed) = serde_json::from_str::<Value>(s) else {
            return Vec::new();
        };
        owned_payload = parsed;
        &owned_payload
    } else {
        publication
    };

    if payload.get("type").and_then(Value::as_str) != Some("donation") {
        return Vec::new();
    }
    if let Some(target) = payload
        .get("for")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && target != "streamlabs"
    {
        return Vec::new();
    }
    let Some(items) = payload.get("message").and_then(Value::as_array) else {
        return Vec::new();
    };
    let event_id = parse_provider_id(payload.get("event_id"));
    let multi = items.len() > 1;

    let mut out = Vec::with_capacity(items.len());
    for (index, item) in items.iter().enumerate() {
        let Some(amount) = parse_amount(item.get("amount")) else {
            continue;
        };
        let Some(currency) = parse_currency(item.get("currency")) else {
            continue;
        };
        let id = parse_provider_id(item.get("id"))
            .or_else(|| parse_provider_id(item.get("_id")))
            .or_else(|| {
                event_id.as_ref().map(|eid| {
                    if multi {
                        format!("{eid}:{index}")
                    } else {
                        eid.clone()
                    }
                })
            });
        let Some(id) = id else {
            continue;
        };
        let username = item
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                item.get("from")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .map(|s| s.chars().take(500).collect())
            .unwrap_or_else(|| "Anonymous".to_string());
        let message = parse_message_text(item.get("message"));
        out.push(DonationChatEntry {
            provider: DonationProvider::Streamlabs,
            id,
            username,
            amount,
            currency,
            message,
            timestamp_ms: received_at_ms,
        });
    }
    out
}

#[derive(Debug, Clone)]
pub struct DonationEndpoints {
    pub donationalerts_api: String,
    pub donationalerts_ws: String,
    pub donationalerts_authorize_url: String,
    pub donatepay_api: String,
    pub donatepay_ws: String,
    pub memealerts_api: String,
    pub memealerts_ws: String,
    pub donatex_hub: String,
    pub donatex_connect_base: String,
    pub streamlabs_ws: String,
}

impl Default for DonationEndpoints {
    fn default() -> Self {
        Self {
            donationalerts_api: DONATIONALERTS_API.to_string(),
            donationalerts_ws: DONATIONALERTS_WS.to_string(),
            donationalerts_authorize_url: DONATIONALERTS_AUTHORIZE.to_string(),
            donatepay_api: DONATEPAY_API.to_string(),
            donatepay_ws: DONATEPAY_WS.to_string(),
            memealerts_api: MEMEALERTS_API.to_string(),
            memealerts_ws: MEMEALERTS_WS.to_string(),
            donatex_hub: DONATEX_HUB.to_string(),
            donatex_connect_base: DONATEX_CONNECT_BASE.to_string(),
            streamlabs_ws: STREAMLABS_WS.to_string(),
        }
    }
}

#[derive(Clone, Default)]
pub struct DonationSupervisorConfig {
    pub endpoints: DonationEndpoints,
    pub db: Option<Database>,
    pub backend_url: Option<String>,
    pub backend_client_secret: Option<String>,
    pub donationalerts_client_id: Option<String>,
    pub donatex_client_id: Option<String>,
}

pub struct DonationConnectorHandle {
    shutdown_tx: Option<watch::Sender<bool>>,
}

impl DonationConnectorHandle {
    pub fn stop(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
    }
}

impl Drop for DonationConnectorHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
    }
}

/// Spawns a supervised live donation connector for a raw token/API key or JSON payload.
pub fn spawn_donation_connector(
    provider: DonationProvider,
    credential: String,
    endpoints: DonationEndpoints,
    donation_tx: mpsc::UnboundedSender<DonationChatEntry>,
    status_tx: mpsc::UnboundedSender<DonationStatus>,
) -> DonationConnectorHandle {
    let parsed = match DonationCredential::parse_stored(provider, &credential) {
        Ok(cred) => cred,
        Err(err) => {
            let _ = status_tx.send(DonationStatus::Disconnected {
                provider,
                error: Some(err.to_string()),
            });
            return DonationConnectorHandle { shutdown_tx: None };
        }
    };
    let cfg = DonationSupervisorConfig {
        endpoints,
        ..DonationSupervisorConfig::default()
    };
    spawn_supervised_donation_connector(parsed, cfg, donation_tx, status_tx)
}

/// Spawns a supervised donation connector with exponential backoff (`1s..60s` + jitter),
/// OAuth expiry checks & refresh (`DonateX`, `MemeAlerts`), and DB credential persistence.
pub fn spawn_supervised_donation_connector(
    credential: DonationCredential,
    config: DonationSupervisorConfig,
    donation_tx: mpsc::UnboundedSender<DonationChatEntry>,
    status_tx: mpsc::UnboundedSender<DonationStatus>,
) -> DonationConnectorHandle {
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    tokio::spawn(async move {
        run_donation_supervisor(credential, config, donation_tx, status_tx, shutdown_rx).await;
    });
    DonationConnectorHandle {
        shutdown_tx: Some(shutdown_tx),
    }
}

/// Spawns a browser OAuth authorization flow for `provider`, persists the resulting credentials
/// to GPUIX's `secret:donations:<slug>` key, and immediately transitions into the supervised
/// live connector loop.
pub fn spawn_oauth_donation_connector<F, Fut>(
    provider: DonationProvider,
    config: DonationSupervisorConfig,
    open_browser: F,
    donation_tx: mpsc::UnboundedSender<DonationChatEntry>,
    status_tx: mpsc::UnboundedSender<DonationStatus>,
) -> DonationConnectorHandle
where
    F: Fn(String) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<(), String>> + Send + 'static,
{
    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    tokio::spawn(async move {
        let _ = status_tx.send(DonationStatus::Authorizing(provider));
        let auth_res = match provider {
            DonationProvider::DonationAlerts => match config.donationalerts_client_id.as_deref() {
                Some(cid) => {
                    authorize_donationalerts_oauth(
                        cid,
                        &config.endpoints.donationalerts_authorize_url,
                        open_browser,
                        &mut shutdown_rx,
                    )
                    .await
                }
                None => Err(DonationError::OAuthNotEnabled(provider.label().to_string())),
            },
            DonationProvider::DonateX => match config.donatex_client_id.as_deref() {
                Some(cid) => {
                    authorize_donatex_oauth(
                        cid,
                        &config.endpoints.donatex_connect_base,
                        open_browser,
                        &mut shutdown_rx,
                    )
                    .await
                }
                None => Err(DonationError::OAuthNotEnabled(provider.label().to_string())),
            },
            DonationProvider::MemeAlerts => {
                match (
                    config.backend_url.as_deref(),
                    config.backend_client_secret.as_deref(),
                ) {
                    (Some(backend_url), Some(secret)) => {
                        authorize_memealerts_oauth(
                            backend_url,
                            secret,
                            open_browser,
                            &mut shutdown_rx,
                        )
                        .await
                    }
                    _ => Err(DonationError::OAuthFailed(
                        "TwirChat backend is not configured for MemeAlerts sign-in.".to_string(),
                    )),
                }
            }
            DonationProvider::DonatePay => Err(DonationError::OAuthFailed(
                "DonatePay uses an API key rather than browser OAuth.".to_string(),
            )),
            DonationProvider::Streamlabs => Err(DonationError::OAuthFailed(
                "Streamlabs uses a Socket API token rather than browser OAuth.".to_string(),
            )),
        };

        if *shutdown_rx.borrow() {
            let _ = status_tx.send(DonationStatus::Disconnected {
                provider,
                error: None,
            });
            return;
        }

        let credential = match auth_res {
            Ok(cred) => cred,
            Err(err) => {
                let _ = status_tx.send(DonationStatus::Disconnected {
                    provider,
                    error: Some(err.to_string()),
                });
                return;
            }
        };

        if let Some(ref db) = config.db
            && let Err(err) = save_donation_credential(db, &credential)
        {
            let _ = status_tx.send(DonationStatus::Disconnected {
                provider,
                error: Some(format!("Failed to save credentials: {err}")),
            });
            return;
        }

        run_donation_supervisor(credential, config, donation_tx, status_tx, shutdown_rx).await;
    });

    DonationConnectorHandle {
        shutdown_tx: Some(shutdown_tx),
    }
}

async fn run_donation_supervisor(
    mut credential: DonationCredential,
    config: DonationSupervisorConfig,
    donation_tx: mpsc::UnboundedSender<DonationChatEntry>,
    status_tx: mpsc::UnboundedSender<DonationStatus>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let provider = credential.provider();
    let http = crate::net::http::shared_no_redirect_http_client();
    let mut reconnect_delay = MIN_RECONNECT_DELAY;
    let mut refresh_after_rejection = false;
    let mut retried_rejected_credential = false;

    while !*shutdown_rx.borrow() {
        let _ = status_tx.send(DonationStatus::Connecting(provider));
        let now_ms = Utc::now().timestamp_millis();

        // 1. Pre-connection expiry check & OAuth token refresh.
        match &credential {
            DonationCredential::DonationAlerts {
                expires_at_ms: Some(exp),
                ..
            } if *exp <= now_ms => {
                let _ = status_tx.send(DonationStatus::Disconnected {
                    provider,
                    error: Some(
                        DonationError::ReconnectRequired(provider.label().to_string()).to_string(),
                    ),
                });
                return;
            }
            DonationCredential::DonateX {
                refresh_token: Some(rt),
                expires_at_ms,
                ..
            } if refresh_after_rejection
                || expires_at_ms.is_some_and(|exp| exp - now_ms < REFRESH_MARGIN_MS) =>
            {
                let refresh_res = match config.donatex_client_id.as_deref() {
                    Some(cid) => {
                        refresh_donatex_tokens(
                            &http,
                            &config.endpoints.donatex_connect_base,
                            cid,
                            rt,
                        )
                        .await
                    }
                    None => Err(DonationError::OAuthNotEnabled(provider.label().to_string())),
                };
                match refresh_res {
                    Ok(updated) => {
                        credential = updated;
                        if let Some(ref db) = config.db {
                            let _ = save_donation_credential(db, &credential);
                        }
                        refresh_after_rejection = false;
                    }
                    Err(
                        err @ (DonationError::ReconnectRequired(_)
                        | DonationError::OAuthNotEnabled(_)),
                    ) => {
                        let _ = status_tx.send(DonationStatus::Disconnected {
                            provider,
                            error: Some(err.to_string()),
                        });
                        return;
                    }
                    Err(err) => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                        let _ = status_tx.send(DonationStatus::Reconnecting {
                            provider,
                            error: err.to_string(),
                        });
                        if !sleep_with_jitter(&mut shutdown_rx, reconnect_delay).await {
                            break;
                        }
                        reconnect_delay = (reconnect_delay * 2).min(MAX_RECONNECT_DELAY);
                        continue;
                    }
                }
            }
            DonationCredential::MemeAlerts {
                refresh_token: Some(rt),
                expires_at_ms,
                ..
            } if refresh_after_rejection
                || expires_at_ms.is_some_and(|exp| exp - now_ms < REFRESH_MARGIN_MS) =>
            {
                let refresh_res = match (
                    config.backend_url.as_deref(),
                    config.backend_client_secret.as_deref(),
                ) {
                    (Some(backend_url), Some(secret)) => {
                        refresh_memealerts_tokens(&http, backend_url, secret, rt).await
                    }
                    _ => Err(DonationError::OAuthFailed(
                        "TwirChat backend is not configured for MemeAlerts token refresh."
                            .to_string(),
                    )),
                };
                match refresh_res {
                    Ok(updated) => {
                        credential = updated;
                        if let Some(ref db) = config.db {
                            let _ = save_donation_credential(db, &credential);
                        }
                        refresh_after_rejection = false;
                    }
                    Err(
                        err @ (DonationError::ReconnectRequired(_)
                        | DonationError::OAuthNotEnabled(_)),
                    ) => {
                        let _ = status_tx.send(DonationStatus::Disconnected {
                            provider,
                            error: Some(err.to_string()),
                        });
                        return;
                    }
                    Err(err) => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                        let _ = status_tx.send(DonationStatus::Reconnecting {
                            provider,
                            error: err.to_string(),
                        });
                        if !sleep_with_jitter(&mut shutdown_rx, reconnect_delay).await {
                            break;
                        }
                        reconnect_delay = (reconnect_delay * 2).min(MAX_RECONNECT_DELAY);
                        continue;
                    }
                }
            }
            _ => {}
        }

        if *shutdown_rx.borrow() {
            break;
        }

        // 2. Run one live connection attempt; reset backoff if it reaches Connected.
        let connected_flag = Arc::new(AtomicBool::new(false));
        let connected_clone = Arc::clone(&connected_flag);
        let status_forward = status_tx.clone();
        let on_connected = move || {
            connected_clone.store(true, Ordering::SeqCst);
            let _ = status_forward.send(DonationStatus::Connected(provider));
        };

        let run_res = run_donation_connector(
            provider,
            credential.access_token(),
            &config.endpoints,
            &donation_tx,
            on_connected,
            shutdown_rx.clone(),
        )
        .await;

        if *shutdown_rx.borrow() {
            break;
        }

        if connected_flag.load(Ordering::SeqCst) {
            reconnect_delay = MIN_RECONNECT_DELAY;
            retried_rejected_credential = false;
        }

        match run_res {
            Ok(()) => break,
            Err(DonationError::CredentialRejected(_)) => {
                if matches!(
                    provider,
                    DonationProvider::DonateX | DonationProvider::MemeAlerts
                ) && !retried_rejected_credential
                    && credential.has_refresh_token()
                {
                    retried_rejected_credential = true;
                    refresh_after_rejection = true;
                    continue;
                }
                let _ = status_tx.send(DonationStatus::CredentialRejected(provider));
                return;
            }
            Err(err) => {
                let _ = status_tx.send(DonationStatus::Reconnecting {
                    provider,
                    error: err.to_string(),
                });
            }
        }

        if !sleep_with_jitter(&mut shutdown_rx, reconnect_delay).await {
            break;
        }
        reconnect_delay = (reconnect_delay * 2).min(MAX_RECONNECT_DELAY);
    }

    let _ = status_tx.send(DonationStatus::Disconnected {
        provider,
        error: None,
    });
}

/// Sleeps for `base + random(0..base/4)`, returning `false` if shutdown was signaled.
async fn sleep_with_jitter(shutdown_rx: &mut watch::Receiver<bool>, base: Duration) -> bool {
    let jitter_max_ms = (base.as_millis() as u64 / 4).max(1);
    let jitter_ms = rand::thread_rng().gen_range(0..=jitter_max_ms);
    let total = base + Duration::from_millis(jitter_ms);
    tokio::select! {
        changed = shutdown_rx.changed() => {
            changed.is_ok() && !*shutdown_rx.borrow()
        }
        () = tokio::time::sleep(total) => {
            !*shutdown_rx.borrow()
        }
    }
}

async fn run_donation_connector<C>(
    provider: DonationProvider,
    credential: &str,
    endpoints: &DonationEndpoints,
    donation_tx: &mpsc::UnboundedSender<DonationChatEntry>,
    on_connected: C,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), DonationError>
where
    C: Fn() + Send + Sync,
{
    let http = crate::net::http::shared_no_redirect_http_client();

    match provider {
        DonationProvider::Streamlabs => {
            run_streamlabs_socketio_loop(
                &endpoints.streamlabs_ws,
                credential,
                donation_tx,
                &on_connected,
                shutdown_rx,
            )
            .await
        }
        DonationProvider::DonatePay => {
            let profile_url = format!(
                "{}/v1/user?access_token={}",
                endpoints.donatepay_api.trim_end_matches('/'),
                urlencoding::encode(credential)
            );
            let profile = select_or_shutdown(
                &mut shutdown_rx,
                fetch_json(
                    &http,
                    reqwest::Method::GET,
                    &profile_url,
                    None,
                    None,
                    provider,
                ),
            )
            .await?;
            let Some(profile) = profile else {
                return Ok(());
            };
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
            let Some(token_res) = select_or_shutdown(
                &mut shutdown_rx,
                fetch_json(
                    &http,
                    reqwest::Method::POST,
                    &token_url,
                    None,
                    Some(json!({ "access_token": credential })),
                    provider,
                ),
            )
            .await?
            else {
                return Ok(());
            };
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
                    on_connected: &on_connected,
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
            let Some(profile) = select_or_shutdown(
                &mut shutdown_rx,
                fetch_json(
                    &http,
                    reqwest::Method::GET,
                    &profile_url,
                    Some(&auth_header),
                    None,
                    provider,
                ),
            )
            .await?
            else {
                return Ok(());
            };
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
                    on_connected: &on_connected,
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
                &on_connected,
                shutdown_rx,
            )
            .await
        }
    }
}

async fn select_or_shutdown<T, Fut>(
    shutdown_rx: &mut watch::Receiver<bool>,
    fut: Fut,
) -> Result<Option<T>, DonationError>
where
    Fut: std::future::Future<Output = Result<T, DonationError>>,
{
    if *shutdown_rx.borrow() {
        return Ok(None);
    }
    tokio::select! {
        _ = shutdown_rx.wait_for(|v| *v) => Ok(None),
        res = fut => res.map(Some),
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
    let mut req = http.request(method, url).timeout(REQUEST_TIMEOUT);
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

type BoxedSubscribeFuture = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<(String, Option<String>), DonationError>> + Send>,
>;
type OAuthResultSlot<T> = Arc<Mutex<Option<oneshot::Sender<Result<T, DonationError>>>>>;

struct CentrifugoLoopConfig<'a, C> {
    provider: DonationProvider,
    protocol: CentrifugoProtocol,
    ws_url: &'a str,
    token: &'a str,
    donation_tx: &'a mpsc::UnboundedSender<DonationChatEntry>,
    on_connected: &'a C,
}

fn parse_expiry_ttl(obj: Option<&Value>) -> Option<Duration> {
    let o = obj?;
    let expires = o.get("expires").and_then(Value::as_bool).unwrap_or(false);
    let ttl = o.get("ttl").and_then(Value::as_u64).unwrap_or(0);
    if expires && ttl > 0 {
        Some(Duration::from_secs(ttl.min(2_147_483)))
    } else {
        None
    }
}

async fn run_centrifugo_loop<F, Fut, C>(
    cfg: CentrifugoLoopConfig<'_, C>,
    subscribe_fn: F,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), DonationError>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<(String, Option<String>), DonationError>>
        + Send
        + 'static,
    C: Fn() + Send + Sync,
{
    let CentrifugoLoopConfig {
        provider,
        protocol,
        ws_url,
        token,
        donation_tx,
        on_connected,
    } = cfg;

    let Some(ws_stream) = select_or_shutdown(&mut shutdown_rx, async {
        let (stream, _) = connect_async(ws_url)
            .await
            .map_err(|e| DonationError::WebSocket(e.to_string()))?;
        Ok(stream)
    })
    .await?
    else {
        return Ok(());
    };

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

    let mut phase = CentrifugoPhase::Connecting;
    let mut subscribed_channel: Option<String> = None;
    let mut pending_sub: Option<BoxedSubscribeFuture> = None;
    let mut ping_interval: Option<Duration> = None;
    let mut needs_pong = false;
    let mut ping_id: u64 = 2;
    let mut awaiting_legacy_ping_id: Option<u64> = None;

    let handshake_deadline = tokio::time::sleep(HANDSHAKE_TIMEOUT);
    tokio::pin!(handshake_deadline);

    // Heartbeat timer:
    // - Legacy: schedules next ping after 25s when idle, or enforces 10s PING_GRACE when awaiting pong.
    // - Modern: enforces `ping_interval + 10s` deadline reset on every incoming frame.
    let heartbeat_sleep = tokio::time::sleep(LEGACY_PING_INTERVAL);
    tokio::pin!(heartbeat_sleep);
    let mut heartbeat_armed = false;

    // Session expiry timer honored from `expires: true, ttl: <secs>` on connect and subscribe replies.
    let expiry_sleep = tokio::time::sleep(Duration::from_secs(3600));
    tokio::pin!(expiry_sleep);
    let mut expiry_deadline: Option<TokioInstant> = None;

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    let _ = write.close().await;
                    return Ok(());
                }
            }
            () = &mut handshake_deadline, if phase != CentrifugoPhase::Subscribed => {
                let _ = write.close().await;
                return Err(DonationError::HandshakeTimeout);
            }
            () = &mut expiry_sleep, if expiry_deadline.is_some() => {
                let _ = write.close().await;
                return Err(DonationError::WebSocket("session expired".to_string()));
            }
            sub_res = async {
                match pending_sub.as_mut() {
                    Some(fut) => fut.await,
                    None => std::future::pending().await,
                }
            }, if pending_sub.is_some() => {
                pending_sub = None;
                if phase == CentrifugoPhase::Authorizing {
                    let (ch, sub_token) = sub_res?;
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
                    subscribed_channel = Some(ch);
                    phase = CentrifugoPhase::Subscribing;
                    write
                        .send(WsMessage::Text(sub_cmd.to_string().into()))
                        .await
                        .map_err(|e| DonationError::WebSocket(e.to_string()))?;
                }
            }
            () = &mut heartbeat_sleep, if heartbeat_armed => {
                if legacy {
                    if awaiting_legacy_ping_id.is_some() {
                        let _ = write.close().await;
                        return Err(DonationError::WebSocket("heartbeat timeout".to_string()));
                    }
                    ping_id += 1;
                    let ping_cmd = json!({ "id": ping_id, "method": 7 });
                    if write.send(WsMessage::Text(ping_cmd.to_string().into())).await.is_err() {
                        return Err(DonationError::WebSocket("ping send failed".to_string()));
                    }
                    awaiting_legacy_ping_id = Some(ping_id);
                    heartbeat_sleep.as_mut().reset(TokioInstant::now() + PING_GRACE);
                } else {
                    let _ = write.close().await;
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
                        if !legacy && let Some(pi) = ping_interval {
                            heartbeat_armed = true;
                            heartbeat_sleep.as_mut().reset(TokioInstant::now() + pi + PING_GRACE);
                        }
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
                            if phase == CentrifugoPhase::Connecting && id == Some(1) {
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
                                        let pi = Duration::from_secs(p.min(3600));
                                        ping_interval = Some(pi);
                                        heartbeat_armed = true;
                                        heartbeat_sleep.as_mut().reset(TokioInstant::now() + pi + PING_GRACE);
                                    }
                                    needs_pong = conn_res
                                        .and_then(|c| c.get("pong"))
                                        .and_then(Value::as_bool)
                                        .unwrap_or(false);
                                }
                                if let Some(ttl) = parse_expiry_ttl(conn_res) {
                                    let target = TokioInstant::now() + ttl;
                                    if expiry_deadline.is_none_or(|cur| target < cur) {
                                        expiry_deadline = Some(target);
                                        expiry_sleep.as_mut().reset(target);
                                    }
                                }
                                phase = CentrifugoPhase::Authorizing;
                                pending_sub = Some(Box::pin(subscribe_fn(client_id)));
                                continue;
                            }
                            if phase == CentrifugoPhase::Subscribing && id == Some(2) {
                                let sub_res = if legacy { val.get("result") } else { val.get("subscribe") };
                                if let Some(ttl) = parse_expiry_ttl(sub_res) {
                                    let target = TokioInstant::now() + ttl;
                                    if expiry_deadline.is_none_or(|cur| target < cur) {
                                        expiry_deadline = Some(target);
                                        expiry_sleep.as_mut().reset(target);
                                    }
                                }
                                phase = CentrifugoPhase::Subscribed;
                                if legacy {
                                    awaiting_legacy_ping_id = None;
                                    heartbeat_armed = true;
                                    heartbeat_sleep
                                        .as_mut()
                                        .reset(TokioInstant::now() + LEGACY_PING_INTERVAL);
                                }
                                on_connected();
                                continue;
                            }
                            if phase != CentrifugoPhase::Subscribed {
                                continue;
                            }
                            let Some(ref target_channel) = subscribed_channel else {
                                continue;
                            };
                            if legacy {
                                if let Some(awaited) = awaiting_legacy_ping_id
                                    && id == Some(awaited)
                                {
                                    awaiting_legacy_ping_id = None;
                                    heartbeat_armed = true;
                                    heartbeat_sleep
                                        .as_mut()
                                        .reset(TokioInstant::now() + LEGACY_PING_INTERVAL);
                                    continue;
                                }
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SocketIoPhase {
    Opening,
    Connecting,
    Connected,
}

fn is_socketio_auth_error(payload: &str) -> bool {
    let lower = payload.to_ascii_lowercase();
    lower.contains("auth") || lower.contains("token") || lower.contains("unauthorized")
}

/// Connects to Streamlabs Socket API using Engine.IO v3 + Socket.IO v2 directly over WebSocket
/// (`?token=<token>&EIO=3&transport=websocket`).
async fn run_streamlabs_socketio_loop<C>(
    ws_url: &str,
    socket_token: &str,
    donation_tx: &mpsc::UnboundedSender<DonationChatEntry>,
    on_connected: &C,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), DonationError>
where
    C: Fn() + Send + Sync,
{
    let mut parsed =
        Url::parse(ws_url).map_err(|e| DonationError::InvalidResponse(e.to_string()))?;
    parsed
        .query_pairs_mut()
        .append_pair("token", socket_token)
        .append_pair("EIO", "3")
        .append_pair("transport", "websocket");

    let ws_req = parsed
        .as_str()
        .into_client_request()
        .map_err(|e| DonationError::WebSocket(e.to_string()))?;
    let Some((ws_stream, _)) = select_or_shutdown(&mut shutdown_rx, async {
        connect_async(ws_req)
            .await
            .map_err(|e| DonationError::WebSocket(e.to_string()))
    })
    .await?
    else {
        return Ok(());
    };
    let (mut ws_sink, mut ws_read) = ws_stream.split();

    let mut phase = SocketIoPhase::Opening;
    let mut ping_interval = Duration::from_secs(25);
    let mut ping_timeout = Duration::from_secs(20);
    let mut handshake_deadline = Some(TokioInstant::now() + HANDSHAKE_TIMEOUT);
    let mut next_ping: Option<TokioInstant> = None;
    let mut pong_deadline: Option<TokioInstant> = None;

    loop {
        let next_deadline = [handshake_deadline, next_ping, pong_deadline]
            .into_iter()
            .flatten()
            .min();
        let sleep_fut = async {
            match next_deadline {
                Some(t) => tokio::time::sleep_until(t).await,
                None => std::future::pending::<()>().await,
            }
        };

        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    let _ = ws_sink.close().await;
                    return Ok(());
                }
            }
            () = sleep_fut => {
                let now = TokioInstant::now();
                if handshake_deadline.is_some_and(|t| now >= t) {
                    let _ = ws_sink.close().await;
                    return Err(DonationError::WebSocket("Streamlabs WebSocket handshake timed out.".to_string()));
                }
                if pong_deadline.is_some_and(|t| now >= t) {
                    let _ = ws_sink.close().await;
                    return Err(DonationError::WebSocket("Streamlabs WebSocket heartbeat timed out.".to_string()));
                }
                if next_ping.is_some_and(|t| now >= t) {
                    next_ping = None;
                    ws_sink
                        .send(WsMessage::Text("2".into()))
                        .await
                        .map_err(|e| DonationError::WebSocket(e.to_string()))?;
                    pong_deadline = Some(TokioInstant::now() + ping_timeout);
                }
            }
            msg = ws_read.next() => {
                let Some(msg) = msg else {
                    return Err(DonationError::WebSocket("Streamlabs WebSocket disconnected.".to_string()));
                };
                let frame = match msg.map_err(|e| DonationError::WebSocket(e.to_string()))? {
                    WsMessage::Text(t) => t,
                    WsMessage::Close(_) => {
                        return Err(DonationError::WebSocket("Streamlabs WebSocket closed.".to_string()));
                    }
                    WsMessage::Ping(p) => {
                        let _ = ws_sink.send(WsMessage::Pong(p)).await;
                        continue;
                    }
                    _ => continue,
                };
                if frame.len() > 1_048_576 {
                    return Err(DonationError::WebSocket("Streamlabs WebSocket frame too large.".to_string()));
                }
                let mut chars = frame.chars();
                let Some(engine_type) = chars.next() else {
                    continue;
                };
                let body = chars.as_str();
                match engine_type {
                    '0' => {
                        if phase != SocketIoPhase::Opening {
                            continue;
                        }
                        let open: Value = serde_json::from_str(body)
                            .map_err(|e| DonationError::WebSocket(e.to_string()))?;
                        let pi = open
                            .get("pingInterval")
                            .and_then(Value::as_u64)
                            .filter(|&v| v > 0 && v <= 300_000)
                            .ok_or_else(|| DonationError::WebSocket("invalid pingInterval".to_string()))?;
                        let pt = open
                            .get("pingTimeout")
                            .and_then(Value::as_u64)
                            .filter(|&v| v > 0 && v <= 300_000)
                            .ok_or_else(|| DonationError::WebSocket("invalid pingTimeout".to_string()))?;
                        ping_interval = Duration::from_millis(pi);
                        ping_timeout = Duration::from_millis(pt);
                        phase = SocketIoPhase::Connecting;
                        next_ping = Some(TokioInstant::now() + ping_interval);
                        pong_deadline = None;
                    }
                    '1' => {
                        return Err(DonationError::WebSocket("Streamlabs WebSocket disconnected.".to_string()));
                    }
                    '2' => {
                        ws_sink
                            .send(WsMessage::Text("3".into()))
                            .await
                            .map_err(|e| DonationError::WebSocket(e.to_string()))?;
                    }
                    '3' => {
                        if phase != SocketIoPhase::Opening {
                            pong_deadline = None;
                            next_ping = Some(TokioInstant::now() + ping_interval);
                        }
                    }
                    '4' => {
                        let mut bchars = body.chars();
                        let Some(socket_type) = bchars.next() else {
                            continue;
                        };
                        let payload = bchars.as_str();
                        match socket_type {
                            '0' => {
                                if phase != SocketIoPhase::Connecting {
                                    continue;
                                }
                                handshake_deadline = None;
                                phase = SocketIoPhase::Connected;
                                on_connected();
                            }
                            '1' => {
                                return Err(DonationError::WebSocket(
                                    "Streamlabs WebSocket disconnected.".to_string(),
                                ));
                            }
                            '4' => {
                                if is_socketio_auth_error(payload) {
                                    return Err(DonationError::CredentialRejected(
                                        DonationProvider::Streamlabs,
                                    ));
                                }
                                return Err(DonationError::WebSocket(
                                    "Streamlabs WebSocket rejected the connection.".to_string(),
                                ));
                            }
                            '2' => {
                                if phase != SocketIoPhase::Connected {
                                    continue;
                                }
                                if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(payload)
                                    && items.first().and_then(Value::as_str) == Some("event")
                                    && let Some(event_data) = items.get(1)
                                {
                                    let now_ms = Utc::now().timestamp_millis();
                                    for entry in normalize_streamlabs_donations(event_data, now_ms) {
                                        let _ = donation_tx.send(entry);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    '6' => {}
                    _ => {}
                }
            }
        }
    }
}

/// Connects to DonateX ASP.NET Core SignalR Hub over WebSockets using the SignalR JSON Hub
/// Protocol (`\x1e` record separator, `/negotiate?negotiateVersion=1`, `DonationCreated` target),
/// handling negotiate redirects (`{"url", "accessToken"}`) and enforcing a 20s handshake timeout.
async fn run_donatex_signalr<C>(
    http: &reqwest::Client,
    hub_url: &str,
    access_token: &str,
    donation_tx: &mpsc::UnboundedSender<DonationChatEntry>,
    on_connected: &C,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), DonationError>
where
    C: Fn() + Send + Sync,
{
    let mut parsed =
        Url::parse(hub_url).map_err(|e| DonationError::InvalidResponse(e.to_string()))?;
    let mut neg_url = parsed.clone();
    let new_path = format!("{}/negotiate", neg_url.path().trim_end_matches('/'));
    neg_url.set_path(&new_path);
    neg_url
        .query_pairs_mut()
        .append_pair("negotiateVersion", "1");

    let initial_auth = format!("Bearer {access_token}");
    let Some(neg_json) = select_or_shutdown(
        &mut shutdown_rx,
        fetch_json(
            http,
            reqwest::Method::POST,
            neg_url.as_str(),
            Some(&initial_auth),
            None,
            DonationProvider::DonateX,
        ),
    )
    .await?
    else {
        return Ok(());
    };

    // Handle SignalR negotiate redirect (`{"url": "...", "accessToken": "..."}`).
    let mut effective_token = access_token.to_string();
    if let Some(redirect_url) = neg_json
        .get("url")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
    {
        parsed = Url::parse(redirect_url)
            .map_err(|e| DonationError::InvalidResponse(format!("invalid negotiate url: {e}")))?;
        if let Some(redir_token) = neg_json
            .get("accessToken")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            effective_token = redir_token.to_string();
        }
    }

    let ws_scheme = match parsed.scheme() {
        "https" => "wss",
        "http" => "ws",
        "ws" => "ws",
        "wss" => "wss",
        _ => "wss",
    };
    let _ = parsed.set_scheme(ws_scheme);
    if let Some(conn_token) = neg_json
        .get("connectionToken")
        .or_else(|| neg_json.get("connectionId"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        parsed.query_pairs_mut().append_pair("id", conn_token);
    }

    let auth_header = format!("Bearer {effective_token}");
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

    let Some(ws_stream) = select_or_shutdown(&mut shutdown_rx, async {
        let (stream, _) = connect_async(req)
            .await
            .map_err(|e| DonationError::WebSocket(e.to_string()))?;
        Ok(stream)
    })
    .await?
    else {
        return Ok(());
    };
    let (mut write, mut read) = ws_stream.split();

    // SignalR handshake request
    let hs = format!(r#"{{"protocol":"json","version":1}}{SIGNALR_RECORD_SEP}"#);
    write
        .send(WsMessage::Text(hs.into()))
        .await
        .map_err(|e| DonationError::WebSocket(e.to_string()))?;

    let mut handshaken = false;
    let handshake_deadline = tokio::time::sleep(HANDSHAKE_TIMEOUT);
    tokio::pin!(handshake_deadline);

    let mut ping_tick = tokio::time::interval(Duration::from_secs(15));
    ping_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            changed = shutdown_rx.changed() => {
                if changed.is_err() || *shutdown_rx.borrow() {
                    let _ = write.close().await;
                    return Ok(());
                }
            }
            () = &mut handshake_deadline, if !handshaken => {
                let _ = write.close().await;
                return Err(DonationError::HandshakeTimeout);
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
                                on_connected();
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

// ============================================================================
// OAuth Token Refresh & Revocation (DonateX + MemeAlerts)
// ============================================================================

async fn request_donatex_tokens(
    http: &reqwest::Client,
    connect_base: &str,
    client_id: &str,
    form_fields: &[(&str, &str)],
    is_refresh: bool,
    previous_refresh: Option<&str>,
) -> Result<DonationCredential, DonationError> {
    let url = format!("{}/token", connect_base.trim_end_matches('/'));
    let encoded = {
        let mut body = url::form_urlencoded::Serializer::new(String::new());
        body.append_pair("client_id", client_id);
        for (k, v) in form_fields {
            body.append_pair(k, v);
        }
        body.finish()
    };

    let resp = http
        .post(&url)
        .timeout(OAUTH_REQUEST_TIMEOUT)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(encoded)
        .send()
        .await
        .map_err(|e| DonationError::Http(e.to_string()))?;

    let status = resp.status();
    let payload: Value = resp.json().await.unwrap_or(Value::Null);

    if !status.is_success() {
        let err_code = payload.get("error").and_then(Value::as_str);
        if is_refresh
            && (status == StatusCode::UNAUTHORIZED
                || matches!(
                    err_code,
                    Some("invalid_grant" | "invalid_token" | "unauthorized_client")
                ))
        {
            return Err(DonationError::ReconnectRequired(
                DonationProvider::DonateX.label().to_string(),
            ));
        }
        return Err(DonationError::OAuthFailed(
            "Could not authorize DonateX. Try again.".to_string(),
        ));
    }

    let token_type = payload
        .get("token_type")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if !token_type.eq_ignore_ascii_case("bearer") {
        return Err(DonationError::InvalidResponse(
            "Invalid DonateX token_type".to_string(),
        ));
    }
    if let Some(scope) = payload.get("scope").and_then(Value::as_str)
        && !scope
            .split_whitespace()
            .any(|s| s == DONATEX_REQUIRED_SCOPE)
    {
        return Err(DonationError::InvalidResponse(
            "DonateX token missing required donations.subscribe scope".to_string(),
        ));
    }
    let access_token = payload
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 8192)
        .ok_or_else(|| {
            DonationError::InvalidResponse("Invalid DonateX authorization response.".to_string())
        })?
        .to_string();
    let expires_in = payload
        .get("expires_in")
        .and_then(Value::as_i64)
        .filter(|&v| v > 0 && v <= 1_000_000_000)
        .ok_or_else(|| DonationError::InvalidResponse("Invalid DonateX expires_in.".to_string()))?;
    let refresh_token = payload
        .get("refresh_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 8192)
        .map(str::to_string)
        .or_else(|| previous_refresh.map(str::to_string))
        .ok_or_else(|| {
            DonationError::InvalidResponse("Missing DonateX refresh_token.".to_string())
        })?;

    Ok(DonationCredential::DonateX {
        access_token,
        refresh_token: Some(refresh_token),
        expires_at_ms: Some(Utc::now().timestamp_millis() + expires_in * 1000),
    })
}

pub async fn refresh_donatex_tokens(
    http: &reqwest::Client,
    connect_base: &str,
    client_id: &str,
    refresh_token: &str,
) -> Result<DonationCredential, DonationError> {
    request_donatex_tokens(
        http,
        connect_base,
        client_id,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ],
        true,
        Some(refresh_token),
    )
    .await
}

/// Best-effort revocation of a DonateX refresh token on disconnect.
pub async fn revoke_donatex_token(connect_base: &str, client_id: &str, refresh_token: &str) {
    let http = crate::net::http::shared_no_redirect_http_client();
    let url = format!("{}/revoke", connect_base.trim_end_matches('/'));
    let body = {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        ser.append_pair("token", refresh_token);
        ser.append_pair("client_id", client_id);
        ser.finish()
    };
    let _ = http
        .post(&url)
        .timeout(OAUTH_REQUEST_TIMEOUT)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await;
}

fn is_secure_backend_url(backend_url: &str) -> bool {
    let Ok(url) = Url::parse(backend_url) else {
        return false;
    };
    match url.scheme() {
        "https" => true,
        "http" => matches!(
            url.host_str(),
            Some("127.0.0.1" | "localhost" | "[::1]" | "::1")
        ),
        _ => false,
    }
}

async fn request_memealerts_backend(
    http: &reqwest::Client,
    backend_url: &str,
    client_secret: &str,
    endpoint: &str,
    body: Value,
) -> Result<Value, DonationError> {
    if !is_secure_backend_url(backend_url) {
        return Err(DonationError::OAuthFailed(
            "Donation sign-in requires an HTTPS TwirChat backend.".to_string(),
        ));
    }
    let url = format!(
        "{}/api/auth/donations/memealerts/{endpoint}",
        backend_url.trim_end_matches('/')
    );
    let resp = http
        .post(&url)
        .timeout(OAUTH_REQUEST_TIMEOUT)
        .header(DESKTOP_CLIENT_SECRET_HEADER, client_secret)
        .json(&body)
        .send()
        .await
        .map_err(|_| {
            DonationError::OAuthFailed("Could not reach the TwirChat backend. Try again.".into())
        })?;
    let status = resp.status();
    let payload: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        match payload.get("error").and_then(Value::as_str) {
            Some("unconfigured") => {
                return Err(DonationError::OAuthNotEnabled(
                    DonationProvider::MemeAlerts.label().to_string(),
                ));
            }
            Some("invalid_session") => {
                return Err(DonationError::OAuthFailed(
                    "MemeAlerts sign-in expired. Try again.".to_string(),
                ));
            }
            Some("refresh_rejected") if endpoint == "refresh" => {
                return Err(DonationError::ReconnectRequired(
                    DonationProvider::MemeAlerts.label().to_string(),
                ));
            }
            _ => {
                return Err(DonationError::OAuthFailed(
                    "Could not authorize MemeAlerts. Try again.".to_string(),
                ));
            }
        }
    }
    Ok(payload)
}

pub async fn refresh_memealerts_tokens(
    http: &reqwest::Client,
    backend_url: &str,
    client_secret: &str,
    refresh_token: &str,
) -> Result<DonationCredential, DonationError> {
    let payload = request_memealerts_backend(
        http,
        backend_url,
        client_secret,
        "refresh",
        json!({ "refreshToken": refresh_token }),
    )
    .await?;
    parse_memealerts_oauth_tokens(&payload)
}

fn parse_memealerts_oauth_tokens(payload: &Value) -> Result<DonationCredential, DonationError> {
    let access_token = payload
        .get("accessToken")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 4096)
        .ok_or_else(|| {
            DonationError::InvalidResponse("Invalid MemeAlerts authorization response.".to_string())
        })?
        .to_string();
    let refresh_token = payload
        .get("refreshToken")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 4096)
        .ok_or_else(|| {
            DonationError::InvalidResponse("Invalid MemeAlerts refreshToken.".to_string())
        })?
        .to_string();
    let expires_at_ms = payload
        .get("expiresAt")
        .and_then(Value::as_i64)
        .filter(|&v| v > 0)
        .ok_or_else(|| {
            DonationError::InvalidResponse("Invalid MemeAlerts expiresAt.".to_string())
        })?;
    Ok(DonationCredential::MemeAlerts {
        access_token,
        refresh_token: Some(refresh_token),
        expires_at_ms: Some(expires_at_ms),
    })
}

// ============================================================================
// Browser OAuth Flows (DonationAlerts implicit, DonateX PKCE, MemeAlerts relay)
// ============================================================================

fn private_text_response(status: StatusCode, body: &'static str) -> Response {
    let mut resp = (status, body).into_response();
    let headers = resp.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::CONNECTION, HeaderValue::from_static("close"));
    resp
}

#[derive(Clone)]
struct DaOAuthState {
    expected_state: String,
    nonce: String,
    result_tx: OAuthResultSlot<DonationCredential>,
}

async fn da_callback_get(State(st): State<DaOAuthState>, headers: HeaderMap) -> Response {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    if host != format!("localhost:{DONATIONALERTS_OAUTH_PORT}")
        && host != format!("127.0.0.1:{DONATIONALERTS_OAUTH_PORT}")
    {
        return private_text_response(StatusCode::NOT_FOUND, "Not found.");
    }
    if st.result_tx.lock().await.is_none() {
        return private_text_response(StatusCode::GONE, "This sign-in has ended.");
    }
    let nonce = &st.nonce;
    let html = format!(
        r#"<!doctype html>
<html lang="en"><meta charset="utf-8"><title>TwirChat DonationAlerts sign-in</title>
<body>Completing DonationAlerts sign-in…
<script nonce="{nonce}">
  const form = new URLSearchParams(location.hash.slice(1));
  if (!location.hash) {{
    const query = new URLSearchParams(location.search);
    if (query.has('error')) {{
      form.set('error', 'access_denied');
      form.set('state', query.get('state') ?? '');
    }}
  }}
  history.replaceState(null, '', location.pathname);
  fetch(location.pathname, {{ method: 'POST', body: form }}).then((response) => {{
    document.body.textContent = response.ok
      ? 'Sign-in received. You can close this tab and return to TwirChat.'
      : 'Sign-in did not complete. Return to TwirChat to try again.';
  }}).catch(() => {{
    document.body.textContent = 'Return to TwirChat to check your sign-in.';
  }});
</script></body></html>"#
    );
    let mut resp = (StatusCode::OK, html).into_response();
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(header::CONNECTION, HeaderValue::from_static("close"));
    if let Ok(csp) = HeaderValue::from_str(&format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"
    )) {
        h.insert(header::CONTENT_SECURITY_POLICY, csp);
    }
    resp
}

async fn da_callback_post(
    State(st): State<DaOAuthState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let expected_host = format!("localhost:{DONATIONALERTS_OAUTH_PORT}");
    let expected_origin = format!("http://{expected_host}");
    if host != expected_host && host != format!("127.0.0.1:{DONATIONALERTS_OAUTH_PORT}") {
        return private_text_response(StatusCode::NOT_FOUND, "Not found.");
    }
    if origin != expected_origin
        && origin != format!("http://127.0.0.1:{DONATIONALERTS_OAUTH_PORT}")
    {
        return private_text_response(StatusCode::FORBIDDEN, "Invalid sign-in request.");
    }
    if body.len() > 16_384 {
        return private_text_response(StatusCode::PAYLOAD_TOO_LARGE, "Invalid sign-in request.");
    }

    let params: HashMap<String, String> = url::form_urlencoded::parse(&body).into_owned().collect();
    if params.get("state").map(String::as_str) != Some(st.expected_state.as_str()) {
        return private_text_response(StatusCode::BAD_REQUEST, "Invalid sign-in state.");
    }

    let Some(tx) = st.result_tx.lock().await.take() else {
        return private_text_response(StatusCode::GONE, "This sign-in has ended.");
    };

    let token_ok = !params.contains_key("error")
        && params
            .get("token_type")
            .is_some_and(|t| t.eq_ignore_ascii_case("bearer"));
    let access_token = params
        .get("access_token")
        .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.chars().any(char::is_whitespace));
    let expires_in = params
        .get("expires_in")
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&v| v > 0 && v <= 1_000_000_000);

    if let (true, Some(tok), Some(exp)) = (token_ok, access_token, expires_in) {
        let cred = DonationCredential::DonationAlerts {
            access_token: tok.clone(),
            expires_at_ms: Some(Utc::now().timestamp_millis() + exp * 1000),
        };
        let _ = tx.send(Ok(cred));
        private_text_response(StatusCode::OK, "Sign-in received.")
    } else {
        let _ = tx.send(Err(DonationError::OAuthFailed(
            "DonationAlerts sign-in did not complete.".to_string(),
        )));
        private_text_response(StatusCode::BAD_REQUEST, "Sign-in did not complete.")
    }
}

pub async fn authorize_donationalerts_oauth<F, Fut>(
    client_id: &str,
    authorize_base: &str,
    open_browser: F,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> Result<DonationCredential, DonationError>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>> + Send,
{
    let listener = TcpListener::bind(("127.0.0.1", DONATIONALERTS_OAUTH_PORT))
        .await
        .map_err(|_| {
            DonationError::OAuthFailed(format!(
                "Could not open the local DonationAlerts sign-in port {DONATIONALERTS_OAUTH_PORT}. Try again."
            ))
        })?;

    let state = generate_state();
    let nonce = generate_state();
    let (result_tx, result_rx) = oneshot::channel();
    let shared = DaOAuthState {
        expected_state: state.clone(),
        nonce,
        result_tx: Arc::new(Mutex::new(Some(result_tx))),
    };

    let app = Router::new()
        .route(
            DONATIONALERTS_CALLBACK_PATH,
            get(da_callback_get).post(da_callback_post),
        )
        .with_state(shared);

    let (server_stop_tx, server_stop_rx) = oneshot::channel::<()>();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = server_stop_rx.await;
            })
            .await;
    });

    let redirect_uri =
        format!("http://localhost:{DONATIONALERTS_OAUTH_PORT}{DONATIONALERTS_CALLBACK_PATH}");
    let mut url = Url::parse(authorize_base)
        .map_err(|e| DonationError::OAuthFailed(format!("Invalid DonationAlerts URL: {e}")))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "token")
        .append_pair("scope", "oauth-user-show oauth-donation-subscribe")
        .append_pair("state", &state);

    if let Err(err) = open_browser(url.to_string()).await {
        let _ = server_stop_tx.send(());
        let _ = server_task.await;
        return Err(DonationError::OAuthFailed(format!(
            "Could not open your browser: {err}"
        )));
    }

    let outcome = tokio::select! {
        changed = shutdown_rx.changed() => {
            let _ = changed;
            Err(DonationError::OAuthFailed("Sign-in cancelled.".to_string()))
        }
        () = tokio::time::sleep(SIGN_IN_TIMEOUT) => {
            Err(DonationError::OAuthFailed("DonationAlerts sign-in timed out. Try again.".to_string()))
        }
        res = result_rx => match res {
            Ok(inner) => inner,
            Err(_) => Err(DonationError::OAuthFailed("DonationAlerts sign-in closed unexpectedly.".to_string())),
        }
    };

    let _ = server_stop_tx.send(());
    let _ = server_task.await;
    outcome
}

#[derive(Clone)]
struct DonateXOAuthState {
    expected_state: String,
    result_tx: OAuthResultSlot<String>,
}

async fn donatex_callback_get(
    State(st): State<DonateXOAuthState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if params.get("state").map(String::as_str) != Some(st.expected_state.as_str()) {
        return private_text_response(StatusCode::BAD_REQUEST, "Invalid sign-in state.");
    }
    let Some(tx) = st.result_tx.lock().await.take() else {
        return private_text_response(StatusCode::GONE, "This sign-in has ended.");
    };
    if params.contains_key("error") {
        let _ = tx.send(Err(DonationError::OAuthFailed(
            "DonateX sign-in did not complete.".to_string(),
        )));
        return private_text_response(
            StatusCode::BAD_REQUEST,
            "Sign-in did not complete. Return to TwirChat to try again.",
        );
    }
    if let Some(code) = params
        .get("code")
        .filter(|c| !c.is_empty() && c.len() <= 4096)
    {
        let _ = tx.send(Ok(code.clone()));
        private_text_response(
            StatusCode::OK,
            "Sign-in received. You can close this tab and return to TwirChat.",
        )
    } else {
        let _ = tx.send(Err(DonationError::OAuthFailed(
            "DonateX sign-in did not complete.".to_string(),
        )));
        private_text_response(
            StatusCode::BAD_REQUEST,
            "Sign-in did not complete. Return to TwirChat to try again.",
        )
    }
}

pub async fn authorize_donatex_oauth<F, Fut>(
    client_id: &str,
    connect_base: &str,
    open_browser: F,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> Result<DonationCredential, DonationError>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>> + Send,
{
    let listener = TcpListener::bind(("127.0.0.1", DONATEX_OAUTH_PORT))
        .await
        .map_err(|_| {
            DonationError::OAuthFailed(format!(
                "Could not open the local DonateX sign-in port {DONATEX_OAUTH_PORT}. Try again."
            ))
        })?;

    let state = generate_state();
    let verifier = generate_code_verifier();
    let challenge = generate_code_challenge(&verifier);
    let (result_tx, result_rx) = oneshot::channel();
    let shared = DonateXOAuthState {
        expected_state: state.clone(),
        result_tx: Arc::new(Mutex::new(Some(result_tx))),
    };

    let app = Router::new()
        .route(DONATEX_CALLBACK_PATH, get(donatex_callback_get))
        .with_state(shared);

    let (server_stop_tx, server_stop_rx) = oneshot::channel::<()>();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = server_stop_rx.await;
            })
            .await;
    });

    let redirect_uri = format!("http://127.0.0.1:{DONATEX_OAUTH_PORT}{DONATEX_CALLBACK_PATH}");
    let authorize_url = format!("{}/authorize", connect_base.trim_end_matches('/'));
    let mut url = Url::parse(&authorize_url)
        .map_err(|e| DonationError::OAuthFailed(format!("Invalid DonateX URL: {e}")))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("response_type", "code")
        .append_pair("scope", DONATEX_SCOPE)
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");

    if let Err(err) = open_browser(url.to_string()).await {
        let _ = server_stop_tx.send(());
        let _ = server_task.await;
        return Err(DonationError::OAuthFailed(format!(
            "Could not open your browser: {err}"
        )));
    }

    let code_res = tokio::select! {
        changed = shutdown_rx.changed() => {
            let _ = changed;
            Err(DonationError::OAuthFailed("Sign-in cancelled.".to_string()))
        }
        () = tokio::time::sleep(SIGN_IN_TIMEOUT) => {
            Err(DonationError::OAuthFailed("DonateX sign-in timed out. Try again.".to_string()))
        }
        res = result_rx => match res {
            Ok(inner) => inner,
            Err(_) => Err(DonationError::OAuthFailed("DonateX sign-in closed unexpectedly.".to_string())),
        }
    };

    let _ = server_stop_tx.send(());
    let _ = server_task.await;

    let code = code_res?;
    let http = crate::net::http::shared_no_redirect_http_client();
    request_donatex_tokens(
        &http,
        connect_base,
        client_id,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", &redirect_uri),
            ("code_verifier", &verifier),
        ],
        false,
        None,
    )
    .await
}

#[derive(Clone)]
struct MemeAlertsOAuthState {
    expected_state: Arc<Mutex<Option<String>>>,
    result_tx: OAuthResultSlot<String>,
}

async fn memealerts_callback_get(
    State(st): State<MemeAlertsOAuthState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let expected = st.expected_state.lock().await.clone();
    if expected.is_none() || params.get("state").map(String::as_str) != expected.as_deref() {
        return private_text_response(
            StatusCode::BAD_REQUEST,
            "This TwirChat sign-in request is invalid or expired.",
        );
    }
    let Some(tx) = st.result_tx.lock().await.take() else {
        return private_text_response(
            StatusCode::BAD_REQUEST,
            "This TwirChat sign-in request is invalid or expired.",
        );
    };
    if params.contains_key("error") {
        let _ = tx.send(Err(DonationError::OAuthFailed(
            "MemeAlerts sign-in did not complete.".to_string(),
        )));
        return private_text_response(
            StatusCode::BAD_REQUEST,
            "Sign-in did not complete. Return to TwirChat to try again.",
        );
    }
    if let Some(ticket) = params.get("ticket").filter(|t| {
        t.len() >= 39
            && t.len() <= 5500
            && t.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }) {
        let _ = tx.send(Ok(ticket.clone()));
        private_text_response(
            StatusCode::OK,
            "Sign-in received. You can close this tab and return to TwirChat.",
        )
    } else {
        let _ = tx.send(Err(DonationError::OAuthFailed(
            "MemeAlerts sign-in did not complete.".to_string(),
        )));
        private_text_response(
            StatusCode::BAD_REQUEST,
            "Sign-in did not complete. Return to TwirChat to try again.",
        )
    }
}

pub async fn authorize_memealerts_oauth<F, Fut>(
    backend_url: &str,
    client_secret: &str,
    open_browser: F,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> Result<DonationCredential, DonationError>
where
    F: Fn(String) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>> + Send,
{
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| DonationError::OAuthFailed(format!("Could not bind callback port: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| DonationError::OAuthFailed(e.to_string()))?
        .port();

    let verifier = generate_code_verifier();
    let challenge = generate_code_challenge(&verifier);

    let (result_tx, result_rx) = oneshot::channel();
    let expected_state = Arc::new(Mutex::new(None));
    let shared = MemeAlertsOAuthState {
        expected_state: Arc::clone(&expected_state),
        result_tx: Arc::new(Mutex::new(Some(result_tx))),
    };

    let app = Router::new()
        .route(MEMEALERTS_CALLBACK_PATH, get(memealerts_callback_get))
        .with_state(shared);

    let (server_stop_tx, server_stop_rx) = oneshot::channel::<()>();
    let server_task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = server_stop_rx.await;
            })
            .await;
    });

    let http = crate::net::http::shared_no_redirect_http_client();
    let start_res = request_memealerts_backend(
        &http,
        backend_url,
        client_secret,
        "start",
        json!({ "codeChallenge": challenge, "port": port }),
    )
    .await;

    let start_payload = match start_res {
        Ok(p) => p,
        Err(err) => {
            let _ = server_stop_tx.send(());
            let _ = server_task.await;
            return Err(err);
        }
    };

    let start_url = start_payload
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(|| DonationError::InvalidResponse("Invalid MemeAlerts start URL.".to_string()));
    let state = start_payload
        .get("state")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .ok_or_else(|| DonationError::InvalidResponse("Invalid MemeAlerts state.".to_string()));

    let (start_url, state) = match (start_url, state) {
        (Ok(u), Ok(s)) => (u.to_string(), s.to_string()),
        (Err(e), _) | (_, Err(e)) => {
            let _ = server_stop_tx.send(());
            let _ = server_task.await;
            return Err(e);
        }
    };

    let parsed_auth = Url::parse(&start_url).ok();
    let valid_auth = parsed_auth.as_ref().is_some_and(|u| {
        u.origin().ascii_serialization() == MEMEALERTS_ORIGIN
            && u.path() == "/oauth/authorize"
            && u.username().is_empty()
            && u.password().is_none()
            && u.query_pairs()
                .any(|(k, v)| k == "state" && v.as_ref() == state.as_str())
    });
    if !valid_auth {
        let _ = server_stop_tx.send(());
        let _ = server_task.await;
        return Err(DonationError::OAuthFailed(
            "Invalid MemeAlerts authorization URL.".to_string(),
        ));
    }

    *expected_state.lock().await = Some(state.clone());

    if let Err(err) = open_browser(start_url).await {
        let _ = server_stop_tx.send(());
        let _ = server_task.await;
        return Err(DonationError::OAuthFailed(format!(
            "Could not open your browser: {err}"
        )));
    }

    let ticket_res = tokio::select! {
        changed = shutdown_rx.changed() => {
            let _ = changed;
            Err(DonationError::OAuthFailed("Sign-in cancelled.".to_string()))
        }
        () = tokio::time::sleep(SIGN_IN_TIMEOUT) => {
            Err(DonationError::OAuthFailed("MemeAlerts sign-in timed out. Try again.".to_string()))
        }
        res = result_rx => match res {
            Ok(inner) => inner,
            Err(_) => Err(DonationError::OAuthFailed("MemeAlerts sign-in closed unexpectedly.".to_string())),
        }
    };

    let _ = server_stop_tx.send(());
    let _ = server_task.await;

    let ticket = ticket_res?;
    let exchange_payload = request_memealerts_backend(
        &http,
        backend_url,
        client_secret,
        "exchange",
        json!({
            "codeVerifier": verifier,
            "state": state,
            "ticket": ticket,
        }),
    )
    .await?;
    parse_memealerts_oauth_tokens(&exchange_payload)
}
