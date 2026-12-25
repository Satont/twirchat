use thiserror::Error;

use crate::store::StoreError;

#[derive(Debug, Error)]
pub enum NetError {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("WebSocket error: {0}")]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),
    #[error("URL parse error: {0}")]
    Url(#[from] url::ParseError),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("store error: {0}")]
    Store(#[from] StoreError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("HTTP status {status}: {body}")]
    HttpStatus { status: u16, body: String },
    #[error("authentication required: {0}")]
    AuthRequired(String),
    #[error("OAuth error: {0}")]
    OAuth(String),
    #[error("invalid refresh token for {platform}")]
    InvalidRefreshToken { platform: String },
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("rate limited: {0}")]
    RateLimited(String),
    #[error("timeout: {0}")]
    Timeout(String),
    #[error("channel or resource not found: {0}")]
    NotFound(String),
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("disconnected: {0}")]
    Disconnected(String),
    #[error("cancelled")]
    Cancelled,
}

impl NetError {
    pub fn is_invalid_refresh_token(&self) -> bool {
        matches!(self, NetError::InvalidRefreshToken { .. })
    }
}
