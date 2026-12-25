use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::Client;
use serde::Deserialize;
use tokio::sync::Mutex;
use tracing::{info, warn};
use url::Url;

use super::AuthSignInEvent;
use crate::config::AppConfig;
use crate::model::{AccountUpsert, Platform};
use crate::net::error::NetError;
use crate::net::http::{build_http_client, token_expires_at};
use crate::net::pkce::{generate_code_challenge, generate_code_verifier, generate_state};
use crate::store::{AccountStore, ChannelStore, Database};

pub const DEFAULT_YOUTUBE_AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
pub const DEFAULT_YOUTUBE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
pub const DEFAULT_YOUTUBE_API_BASE: &str = "https://www.googleapis.com";

const YOUTUBE_SCOPES: [&str; 4] = [
    "openid",
    "profile",
    "https://www.googleapis.com/auth/youtube.readonly",
    "https://www.googleapis.com/auth/youtube.force-ssl",
];
const SESSION_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone)]
struct PendingPkceSession {
    code_verifier: String,
    expires_at: Instant,
}

#[derive(Debug, Deserialize)]
struct GoogleTokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
    #[serde(default)]
    scope: Option<String>,
}

#[derive(Debug, Deserialize)]
struct YouTubeChannelsResponse {
    #[serde(default)]
    items: Vec<YouTubeChannelItem>,
}

#[derive(Debug, Deserialize)]
struct YouTubeChannelItem {
    id: String,
    snippet: YouTubeChannelSnippet,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct YouTubeChannelSnippet {
    title: String,
    #[serde(default)]
    custom_url: Option<String>,
    #[serde(default)]
    thumbnails: Option<YouTubeThumbnails>,
}

#[derive(Debug, Deserialize)]
struct YouTubeThumbnails {
    #[serde(default)]
    default: Option<YouTubeThumbnail>,
}

#[derive(Debug, Deserialize)]
struct YouTubeThumbnail {
    url: String,
}

#[derive(Debug, Deserialize)]
struct GoogleUserInfo {
    sub: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    given_name: Option<String>,
    #[serde(default)]
    picture: Option<String>,
}

#[derive(Clone)]
pub struct YouTubeAuth {
    auth_url: String,
    token_url: String,
    api_base: String,
    redirect_uri: String,
    client_id: Option<String>,
    client_secret: Option<String>,
    http: Client,
    accounts: AccountStore,
    channels: ChannelStore,
    pending_sessions: Arc<Mutex<HashMap<String, PendingPkceSession>>>,
    refresh_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
}

impl YouTubeAuth {
    pub fn new(config: &AppConfig, db: Database) -> Result<Self, NetError> {
        Ok(Self {
            auth_url: DEFAULT_YOUTUBE_AUTH_URL.to_string(),
            token_url: DEFAULT_YOUTUBE_TOKEN_URL.to_string(),
            api_base: DEFAULT_YOUTUBE_API_BASE.to_string(),
            redirect_uri: config.youtube_redirect_uri(),
            client_id: config.oauth_clients.youtube_client_id.clone(),
            client_secret: config.oauth_clients.youtube_client_secret.clone(),
            http: build_http_client()?,
            accounts: AccountStore::new(db.clone()),
            channels: ChannelStore::new(db),
            pending_sessions: Arc::new(Mutex::new(HashMap::new())),
            refresh_locks: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn with_endpoints(
        mut self,
        auth_url: String,
        token_url: String,
        api_base: String,
        redirect_uri: String,
    ) -> Self {
        self.auth_url = auth_url;
        self.token_url = token_url;
        self.api_base = api_base.trim_end_matches('/').to_string();
        self.redirect_uri = redirect_uri;
        self
    }

    fn credentials(&self) -> Result<(&str, &str), NetError> {
        let client_id = self.client_id.as_deref().ok_or_else(|| {
            NetError::OAuth(
                "TWIRCHAT_YOUTUBE_CLIENT_ID is not configured for YouTube OAuth".to_string(),
            )
        })?;
        let client_secret = self.client_secret.as_deref().ok_or_else(|| {
            NetError::OAuth(
                "TWIRCHAT_YOUTUBE_CLIENT_SECRET is not configured for YouTube OAuth".to_string(),
            )
        })?;
        Ok((client_id, client_secret))
    }

    pub async fn start_auth(&self) -> Result<(String, String), NetError> {
        let (client_id, _) = self.credentials()?;
        let code_verifier = generate_code_verifier();
        let code_challenge = generate_code_challenge(&code_verifier);
        let state = generate_state();
        let now = Instant::now();

        {
            let mut sessions = self.pending_sessions.lock().await;
            sessions.retain(|_, s| s.expires_at > now);
            sessions.insert(
                state.clone(),
                PendingPkceSession {
                    code_verifier,
                    expires_at: now + SESSION_TTL,
                },
            );
        }

        let mut url = Url::parse(&self.auth_url)?;
        url.query_pairs_mut()
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", &YOUTUBE_SCOPES.join(" "))
            .append_pair("state", &state)
            .append_pair("code_challenge", &code_challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent select_account");

        Ok((url.to_string(), state))
    }

    pub async fn handle_callback(
        &self,
        code: &str,
        state: &str,
    ) -> Result<AuthSignInEvent, NetError> {
        let (client_id, client_secret) = self.credentials()?;
        let session = {
            let mut sessions = self.pending_sessions.lock().await;
            sessions.remove(state)
        }
        .ok_or_else(|| NetError::OAuth("unknown or expired YouTube OAuth state".to_string()))?;

        if Instant::now() > session.expires_at {
            return Err(NetError::OAuth("YouTube OAuth session expired".to_string()));
        }

        let form: Vec<(&str, &str)> = vec![
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", &session.code_verifier),
            ("redirect_uri", &self.redirect_uri),
        ];

        let resp = self.http.post(&self.token_url).form(&form).send().await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        let tokens: GoogleTokenResponse = serde_json::from_str(&body)?;

        let (user_id, username, display_name, avatar_url) =
            self.fetch_profile(&tokens.access_token).await?;

        let scopes: Vec<String> = tokens
            .scope
            .as_deref()
            .map(|s| s.split_whitespace().map(str::to_string).collect())
            .unwrap_or_else(|| YOUTUBE_SCOPES.iter().map(|s| (*s).to_string()).collect());

        let account_id = format!("youtube:{user_id}");
        self.accounts.upsert(&AccountUpsert {
            id: account_id.clone(),
            platform: Platform::YouTube,
            platform_user_id: user_id,
            username: username.clone(),
            display_name: display_name.clone(),
            avatar_url,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            expires_at: token_expires_at(tokens.expires_in),
            scopes,
        })?;
        self.channels.save(Platform::YouTube, &username)?;

        info!(username = %username, "YouTube account signed in via PKCE");
        Ok(AuthSignInEvent {
            platform: Platform::YouTube,
            account_id,
            channel_slug: username.clone(),
            username,
            display_name,
        })
    }

    async fn fetch_profile(
        &self,
        access_token: &str,
    ) -> Result<(String, String, String, Option<String>), NetError> {
        let channels_url = format!(
            "{}/youtube/v3/channels?part=snippet&mine=true",
            self.api_base
        );
        let resp = self
            .http
            .get(&channels_url)
            .header("Authorization", format!("Bearer {access_token}"))
            .send()
            .await?;

        if resp.status().is_success() {
            let parsed: YouTubeChannelsResponse = resp.json().await?;
            if let Some(channel) = parsed.items.into_iter().next() {
                let username = channel
                    .snippet
                    .custom_url
                    .unwrap_or_else(|| channel.id.clone());
                let avatar = channel
                    .snippet
                    .thumbnails
                    .and_then(|t| t.default)
                    .map(|t| t.url);
                return Ok((channel.id, username, channel.snippet.title, avatar));
            }
            return Err(NetError::OAuth(
                "YouTube account does not have a channel".to_string(),
            ));
        }

        // Fallback to Google OIDC userinfo endpoint.
        let userinfo_url = format!("{}/oauth2/v3/userinfo", self.api_base);
        let info_resp = self
            .http
            .get(&userinfo_url)
            .header("Authorization", format!("Bearer {access_token}"))
            .send()
            .await?;
        let status = info_resp.status();
        let body = info_resp.text().await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        let info: GoogleUserInfo = serde_json::from_str(&body)?;
        let display_name = info
            .name
            .or(info.given_name)
            .unwrap_or_else(|| info.sub.clone());
        Ok((info.sub.clone(), info.sub, display_name, info.picture))
    }

    pub async fn refresh_token(&self, account_id: &str) -> Result<String, NetError> {
        let initial_access = self
            .accounts
            .get_tokens(account_id)?
            .map(|t| t.access_token);

        let lock = {
            let mut map = self.refresh_locks.lock().await;
            map.entry(account_id.to_string())
                .or_insert_with(|| Arc::new(Mutex::new(())))
                .clone()
        };
        let _guard = lock.lock().await;

        let current = self.accounts.get_tokens(account_id)?.ok_or_else(|| {
            NetError::AuthRequired(format!("no stored tokens for YouTube account {account_id}"))
        })?;
        if initial_access.as_deref() != Some(current.access_token.as_str())
            && !current.access_token.is_empty()
        {
            return Ok(current.access_token);
        }

        let refresh_token = current
            .refresh_token
            .ok_or_else(|| NetError::InvalidRefreshToken {
                platform: "youtube".to_string(),
            })?;
        let (client_id, client_secret) = self.credentials()?;
        let form: Vec<(&str, &str)> = vec![
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("grant_type", "refresh_token"),
            ("refresh_token", &refresh_token),
        ];

        let resp = self.http.post(&self.token_url).form(&form).send().await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            if (status.as_u16() == 400 || status.as_u16() == 401)
                && body.to_ascii_lowercase().contains("invalid_grant")
            {
                warn!(account_id, "YouTube refresh token revoked; clearing tokens");
                let _ = self.accounts.clear_tokens(account_id);
                return Err(NetError::InvalidRefreshToken {
                    platform: "youtube".to_string(),
                });
            }
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        let refreshed: GoogleTokenResponse = serde_json::from_str(&body)?;
        let next_refresh = refreshed.refresh_token.as_deref().or(Some(&refresh_token));
        let expires_at = token_expires_at(refreshed.expires_in);
        self.accounts.update_tokens(
            account_id,
            &refreshed.access_token,
            next_refresh,
            expires_at,
        )?;
        Ok(refreshed.access_token)
    }
}
