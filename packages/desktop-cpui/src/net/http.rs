use std::time::Duration;

use reqwest::Client;

use super::error::NetError;

pub const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(15);
pub const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) TwirChat/1.0";

pub fn build_http_client() -> Result<Client, NetError> {
    Client::builder()
        .timeout(DEFAULT_HTTP_TIMEOUT)
        .user_agent(DEFAULT_USER_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(NetError::from)
}

pub fn build_http_client_with_redirects() -> Result<Client, NetError> {
    Client::builder()
        .timeout(DEFAULT_HTTP_TIMEOUT)
        .user_agent(DEFAULT_USER_AGENT)
        .build()
        .map_err(NetError::from)
}

pub fn now_unix_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn now_unix_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn token_expires_at(expires_in: Option<u64>) -> Option<i64> {
    expires_in
        .filter(|&v| v > 0)
        .map(|secs| now_unix_secs() + i64::try_from(secs).unwrap_or(i64::MAX / 2))
}
