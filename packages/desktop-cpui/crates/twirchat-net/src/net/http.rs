use std::sync::OnceLock;
use std::time::Duration;

use reqwest::Client;

use super::error::NetError;

pub const DEFAULT_HTTP_TIMEOUT: Duration = Duration::from_secs(15);
pub const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) TwirChat/1.0";

static SHARED_HTTP_CLIENT: OnceLock<Client> = OnceLock::new();
static SHARED_NO_REDIRECT_HTTP_CLIENT: OnceLock<Client> = OnceLock::new();

/// Returns the process-wide shared HTTP client with redirects enabled and bounded idle pooling.
pub fn shared_http_client() -> Client {
    crate::ensure_rustls_crypto_provider();
    SHARED_HTTP_CLIENT
        .get_or_init(|| {
            Client::builder()
                .timeout(DEFAULT_HTTP_TIMEOUT)
                .user_agent(DEFAULT_USER_AGENT)
                .pool_max_idle_per_host(4)
                .pool_idle_timeout(Duration::from_secs(30))
                .build()
                .unwrap_or_else(|_| Client::new())
        })
        .clone()
}

/// Returns the process-wide shared HTTP client with automatic redirects disabled.
pub fn shared_no_redirect_http_client() -> Client {
    crate::ensure_rustls_crypto_provider();
    SHARED_NO_REDIRECT_HTTP_CLIENT
        .get_or_init(|| {
            Client::builder()
                .timeout(DEFAULT_HTTP_TIMEOUT)
                .user_agent(DEFAULT_USER_AGENT)
                .redirect(reqwest::redirect::Policy::none())
                .pool_max_idle_per_host(4)
                .pool_idle_timeout(Duration::from_secs(30))
                .build()
                .unwrap_or_else(|_| Client::new())
        })
        .clone()
}

pub fn build_http_client() -> Result<Client, NetError> {
    Ok(shared_no_redirect_http_client())
}

pub fn build_http_client_with_redirects() -> Result<Client, NetError> {
    Ok(shared_http_client())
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
