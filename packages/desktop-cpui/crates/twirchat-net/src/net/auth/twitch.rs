use std::collections::HashMap;
use std::sync::{Arc, RwLock as StdRwLock};
use std::time::{Duration, Instant};

use reqwest::Client;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, watch};
use tracing::{info, warn};
use url::Url;
use uuid::Uuid;

use super::{AuthSignInEvent, DeviceCodePrompt, DeviceCodePurpose};
use crate::config::AppConfig;
use crate::model::{AccountUpsert, Platform};
use crate::net::error::NetError;
use crate::net::http::{build_http_client, token_expires_at};
use crate::store::{AccountStore, ChannelStore, Database};

pub const TWITCH_TV_CLIENT_ID: &str = "ue6666qo983tsx6so1t0vnawi233wa";
pub const TWITCH_WEB_CLIENT_ID: &str = "kimne78kx3ncx6brgo4mv6wki5h1ko";
pub const TWITCH_POINTS_SCOPES: &str = "channel:read:redemptions channel:manage:redemptions";
pub const TWITCH_DEVICE_GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:device_code";
pub const SECRET_TWITCH_WEB_SESSION: &str = "twitch_web_session";
pub const SECRET_TWITCH_POINTS_SESSION: &str = "twitch_points_session";
pub const LEGACY_SECRET_TWITCH_WEB_SESSION_PREFIX: &str = "twitch-web-session";
pub const LEGACY_SECRET_TWITCH_POINTS_SESSION_PREFIX: &str = "twitch-points-session";
pub const KEY_TWITCH_OAUTH_CLIENT_ID: &str = "twitch_oauth_client_id";

pub const TWITCH_SCOPES: [&str; 44] = [
    "chat:read",
    "chat:edit",
    "user:read:chat",
    "user:write:chat",
    "user:read:emotes",
    "channel:read:subscriptions",
    "channel:read:redemptions",
    "moderator:read:followers",
    "moderator:read:moderators",
    "moderator:read:vips",
    "moderator:read:unban_requests",
    "moderator:read:chatters",
    "moderator:manage:chat_messages",
    "moderator:manage:banned_users",
    "moderator:manage:chat_settings",
    "moderator:manage:announcements",
    "moderator:manage:shoutouts",
    "channel:manage:moderators",
    "channel:manage:vips",
    "channel:read:vips",
    "moderation:read",
    "user:manage:chat_color",
    "channel:edit:commercial",
    "channel:manage:raids",
    "user:manage:blocked_users",
    "user:manage:whispers",
    "user:read:moderated_channels",
    "user:read:follows",
    "channel:read:polls",
    "channel:manage:polls",
    "channel:read:predictions",
    "channel:manage:predictions",
    "channel:manage:redemptions",
    "moderator:read:chat_messages",
    "bits:read",
    "channel:manage:broadcast",
    "channel:read:editors",
    "clips:edit",
    "moderator:manage:automod",
    "moderator:manage:blocked_terms",
    "moderator:manage:shield_mode",
    "moderator:manage:suspicious_users",
    "moderator:manage:warnings",
    "moderator:read:blocked_terms",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwitchWebSession {
    pub token: String,
    pub user_id: String,
    pub username: String,
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwitchDeviceAttempt {
    pub client_id: String,
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval_secs: u64,
    pub deadline: Instant,
    pub purpose: DeviceCodePurpose,
    pub scopes: String,
}

impl TwitchDeviceAttempt {
    pub fn prompt(&self) -> DeviceCodePrompt {
        DeviceCodePrompt {
            url: self.verification_uri.clone(),
            user_code: self.user_code.clone(),
            purpose: self.purpose,
            expires_in: self.expires_in,
            interval_secs: self.interval_secs,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TwitchTokenValidation {
    pub client_id: String,
    pub login: String,
    pub user_id: String,
    #[serde(default)]
    pub scopes: Vec<String>,
    #[serde(default)]
    pub expires_in: u64,
}

#[derive(Debug, Deserialize)]
struct DeviceCodeResponse {
    device_code: String,
    expires_in: u64,
    interval: u64,
    user_code: String,
    verification_uri: String,
}

#[derive(Debug, Deserialize)]
struct OAuthTokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct OAuthErrorResponse {
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
struct HelixUsersResponse {
    #[serde(default)]
    data: Vec<HelixUserEntry>,
}

#[derive(Debug, Deserialize)]
struct HelixUserEntry {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    profile_image_url: Option<String>,
}

#[derive(Clone)]
pub struct TwitchAuth {
    auth_base_url: String,
    helix_base_url: String,
    client_id: Arc<StdRwLock<Option<String>>>,
    http: Client,
    db: Database,
    accounts: AccountStore,
    channels: ChannelStore,
    device_id: String,
    refresh_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    poll_min_interval: Option<Duration>,
}

/// Reads the persisted Twitch OAuth client ID from SQLite `client_identity`, if any.
pub fn load_persisted_twitch_client_id(db: &Database) -> Option<String> {
    let conn = db.lock().ok()?;
    conn.query_row(
        "SELECT value FROM client_identity WHERE key = ?1",
        [KEY_TWITCH_OAUTH_CLIENT_ID],
        |row| row.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .map(|v| v.trim().to_string())
    .filter(|v| !v.is_empty())
}

/// Persists a discovered Twitch OAuth client ID into SQLite `client_identity` so refreshes
/// continue working across restarts even when `TWIRCHAT_TWITCH_CLIENT_ID` is unset.
pub fn persist_twitch_client_id(db: &Database, client_id: &str) {
    let trimmed = client_id.trim();
    if trimmed.is_empty() || trimmed == TWITCH_WEB_CLIENT_ID || trimmed == TWITCH_TV_CLIENT_ID {
        return;
    }
    if let Ok(conn) = db.lock() {
        let _ = conn.execute(
            "INSERT INTO client_identity (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [KEY_TWITCH_OAUTH_CLIENT_ID, trimmed],
        );
    }
}

impl TwitchAuth {
    pub fn new(config: &AppConfig, db: Database) -> Result<Self, NetError> {
        let initial_client_id = config
            .oauth_clients
            .twitch_client_id
            .clone()
            .or_else(|| load_persisted_twitch_client_id(&db));
        Self::with_shared_client_id(config, db, Arc::new(StdRwLock::new(initial_client_id)))
    }

    pub fn with_shared_client_id(
        config: &AppConfig,
        db: Database,
        client_id: Arc<StdRwLock<Option<String>>>,
    ) -> Result<Self, NetError> {
        // Hydrate the shared slot from persisted client_identity if still empty.
        if client_id.read().ok().and_then(|g| g.clone()).is_none()
            && let Some(persisted) = load_persisted_twitch_client_id(&db)
            && let Ok(mut guard) = client_id.write()
        {
            *guard = Some(persisted);
        }
        let http = build_http_client()?;
        let accounts = AccountStore::new(db.clone());
        let channels = ChannelStore::new(db.clone());
        Ok(Self {
            auth_base_url: config
                .endpoints
                .twitch_auth_url
                .trim_end_matches('/')
                .to_string(),
            helix_base_url: config
                .endpoints
                .twitch_helix_url
                .trim_end_matches('/')
                .to_string(),
            client_id,
            http,
            db,
            accounts,
            channels,
            device_id: Uuid::new_v4().simple().to_string(),
            refresh_locks: Arc::new(Mutex::new(HashMap::new())),
            poll_min_interval: None,
        })
    }

    /// Overrides the minimum sleep interval during device-code polling (useful for fast local tests).
    pub fn with_poll_override(mut self, interval: Duration) -> Self {
        self.poll_min_interval = Some(interval);
        self
    }

    pub fn client_id(&self) -> Result<String, NetError> {
        self.client_id
            .read()
            .ok()
            .and_then(|guard| guard.clone())
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| {
                NetError::OAuth(
                    "TWIRCHAT_TWITCH_CLIENT_ID is not configured for Twitch OAuth".to_string(),
                )
            })
    }

    pub fn set_client_id(&self, client_id: &str) {
        let trimmed = client_id.trim();
        if trimmed.is_empty() || trimmed == TWITCH_WEB_CLIENT_ID || trimmed == TWITCH_TV_CLIENT_ID {
            return;
        }
        if let Ok(mut guard) = self.client_id.write() {
            *guard = Some(trimmed.to_string());
        }
        persist_twitch_client_id(&self.db, trimmed);
    }

    pub async fn request_device_code(&self) -> Result<TwitchDeviceAttempt, NetError> {
        let client_id = self.client_id()?;
        let scopes = TWITCH_SCOPES.join(" ");
        self.request_device_code_inner(&client_id, &scopes, DeviceCodePurpose::TwitchMain, false)
            .await
    }

    pub async fn request_points_device_code(&self) -> Result<TwitchDeviceAttempt, NetError> {
        self.request_device_code_inner(
            TWITCH_TV_CLIENT_ID,
            TWITCH_POINTS_SCOPES,
            DeviceCodePurpose::TwitchPoints,
            true,
        )
        .await
    }

    async fn request_device_code_inner(
        &self,
        client_id: &str,
        scopes: &str,
        purpose: DeviceCodePurpose,
        android_tv: bool,
    ) -> Result<TwitchDeviceAttempt, NetError> {
        let url = format!("{}/device", self.auth_base_url);
        let mut req = self
            .http
            .post(&url)
            .form(&[("client_id", client_id), ("scopes", scopes)]);
        if android_tv {
            req = self.apply_android_tv_headers(req);
        }
        let resp = req.send().await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        let parsed: DeviceCodeResponse = serde_json::from_str(&body)?;
        validate_verification_uri(&parsed.verification_uri, &self.auth_base_url)?;
        if parsed.device_code.is_empty()
            || parsed.user_code.is_empty()
            || parsed.user_code.len() > 32
        {
            return Err(NetError::OAuth(
                "Twitch device code response had invalid fields".to_string(),
            ));
        }

        let expires_in = parsed.expires_in.clamp(1, 7200);
        let interval_secs = parsed.interval.clamp(1, 120);
        Ok(TwitchDeviceAttempt {
            client_id: client_id.to_string(),
            device_code: parsed.device_code,
            user_code: parsed.user_code,
            verification_uri: parsed.verification_uri,
            expires_in,
            interval_secs,
            deadline: Instant::now() + Duration::from_secs(expires_in),
            purpose,
            scopes: scopes.to_string(),
        })
    }

    pub async fn complete_device_login(
        &self,
        attempt: &TwitchDeviceAttempt,
        cancel_rx: Option<watch::Receiver<bool>>,
    ) -> Result<AuthSignInEvent, NetError> {
        let tokens = self.poll_device_token(attempt, false, cancel_rx).await?;
        let refresh_token = tokens.refresh_token.ok_or_else(|| {
            NetError::OAuth("Twitch device token response omitted refresh_token".to_string())
        })?;
        let validation = self.validate_token(&tokens.access_token).await?;
        if validation.client_id != attempt.client_id {
            return Err(NetError::OAuth(
                "Twitch token client_id did not match desktop client".to_string(),
            ));
        }

        let profile = self
            .fetch_user_profile(
                &tokens.access_token,
                &validation.client_id,
                &validation.user_id,
            )
            .await
            .ok()
            .flatten();

        let display_name = profile
            .as_ref()
            .and_then(|p| p.display_name.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| validation.login.clone());
        let avatar_url = profile.and_then(|p| p.profile_image_url);
        let account_id = format!("twitch:{}", validation.user_id);

        self.accounts.upsert(&AccountUpsert {
            id: account_id.clone(),
            platform: Platform::Twitch,
            platform_user_id: validation.user_id.clone(),
            username: validation.login.clone(),
            display_name: display_name.clone(),
            avatar_url,
            access_token: tokens.access_token,
            refresh_token: Some(refresh_token),
            expires_at: token_expires_at(
                Some(validation.expires_in)
                    .filter(|&v| v > 0)
                    .or(tokens.expires_in),
            ),
            scopes: validation.scopes,
        })?;
        self.channels.save(Platform::Twitch, &validation.login)?;

        info!(username = %validation.login, "Twitch account signed in via device code flow");
        Ok(AuthSignInEvent {
            platform: Platform::Twitch,
            account_id,
            channel_slug: validation.login.clone(),
            username: validation.login,
            display_name,
        })
    }

    pub async fn complete_points_device_login(
        &self,
        attempt: &TwitchDeviceAttempt,
        expected_user_id: &str,
        cancel_rx: Option<watch::Receiver<bool>>,
    ) -> Result<TwitchWebSession, NetError> {
        let tokens = self.poll_device_token(attempt, true, cancel_rx).await?;
        let session = self
            .validate_points_session(tokens, expected_user_id)
            .await?;
        let raw = serde_json::to_string(&session)?;
        self.db
            .set_encrypted_secret(SECRET_TWITCH_POINTS_SESSION, &raw)?;
        Ok(session)
    }

    pub fn load_points_session(&self) -> Result<Option<TwitchWebSession>, NetError> {
        let active_uid = self
            .accounts
            .find_by_platform(Platform::Twitch)
            .ok()
            .flatten()
            .map(|a| a.platform_user_id);
        self.load_points_session_for_user(active_uid.as_deref())
    }

    pub fn load_points_session_for_user(
        &self,
        user_id: Option<&str>,
    ) -> Result<Option<TwitchWebSession>, NetError> {
        if let Some(raw) = self.db.get_encrypted_secret(SECRET_TWITCH_POINTS_SESSION)? {
            return Ok(Some(serde_json::from_str(&raw)?));
        }
        if let Some(uid) = user_id.filter(|s| !s.is_empty()) {
            let scoped = format!(
                "{LEGACY_SECRET_TWITCH_POINTS_SESSION_PREFIX}:{}",
                urlencoding::encode(uid)
            );
            if let Some(raw) = self.db.get_encrypted_secret(&scoped)? {
                return Ok(Some(serde_json::from_str(&raw)?));
            }
        }
        if let Some(raw) = self
            .db
            .get_encrypted_secret(LEGACY_SECRET_TWITCH_POINTS_SESSION_PREFIX)?
        {
            return Ok(Some(serde_json::from_str(&raw)?));
        }
        Ok(None)
    }

    pub fn clear_points_session(&self) -> Result<(), NetError> {
        self.db
            .delete_encrypted_secret(SECRET_TWITCH_POINTS_SESSION)?;
        let _ = self
            .db
            .delete_encrypted_secret(LEGACY_SECRET_TWITCH_POINTS_SESSION_PREFIX);
        if let Ok(Some(acc)) = self.accounts.find_by_platform(Platform::Twitch) {
            let scoped = format!(
                "{LEGACY_SECRET_TWITCH_POINTS_SESSION_PREFIX}:{}",
                urlencoding::encode(&acc.platform_user_id)
            );
            let _ = self.db.delete_encrypted_secret(&scoped);
        }
        Ok(())
    }

    pub async fn refresh_points_session(
        &self,
        expected_user_id: &str,
    ) -> Result<TwitchWebSession, NetError> {
        let current = self
            .load_points_session()?
            .ok_or_else(|| NetError::AuthRequired("no Twitch Points session stored".to_string()))?;
        let refresh_token = current
            .refresh_token
            .ok_or_else(|| NetError::InvalidRefreshToken {
                platform: "twitch-points".to_string(),
            })?;
        let url = format!("{}/token", self.auth_base_url);
        let req = self.apply_android_tv_headers(self.http.post(&url).form(&[
            ("client_id", TWITCH_TV_CLIENT_ID),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token.as_str()),
        ]));
        let resp = req.send().await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            if is_invalid_refresh_body(status.as_u16(), &body) {
                let _ = self.clear_points_session();
                return Err(NetError::InvalidRefreshToken {
                    platform: "twitch-points".to_string(),
                });
            }
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        let mut tokens: OAuthTokenResponse = serde_json::from_str(&body)?;
        if tokens.refresh_token.is_none() {
            tokens.refresh_token = Some(refresh_token);
        }
        let session = self
            .validate_points_session(tokens, expected_user_id)
            .await?;
        let raw = serde_json::to_string(&session)?;
        self.db
            .set_encrypted_secret(SECRET_TWITCH_POINTS_SESSION, &raw)?;
        Ok(session)
    }

    async fn validate_points_session(
        &self,
        tokens: OAuthTokenResponse,
        expected_user_id: &str,
    ) -> Result<TwitchWebSession, NetError> {
        let validation = self.validate_token(&tokens.access_token).await?;
        if validation.client_id != TWITCH_TV_CLIENT_ID {
            return Err(NetError::OAuth(
                "Twitch points token client_id mismatch".to_string(),
            ));
        }
        if validation.user_id != expected_user_id {
            return Err(NetError::OAuth(
                "Twitch points token belongs to a different user".to_string(),
            ));
        }
        Ok(TwitchWebSession {
            token: tokens.access_token,
            user_id: validation.user_id,
            username: validation.login,
            client_id: validation.client_id,
            expires_at: token_expires_at(
                Some(validation.expires_in)
                    .filter(|&v| v > 0)
                    .or(tokens.expires_in),
            ),
            refresh_token: tokens.refresh_token,
        })
    }

    /// Validates a manually pasted Twitch Web OAuth token (`kimne78kx3ncx6brgo4mv6wki5h1ko`)
    /// and stores it AES-256-GCM encrypted in SQLite `client_identity`.
    pub async fn save_manual_web_session(
        &self,
        raw_token: &str,
        expected_user_id: Option<&str>,
    ) -> Result<TwitchWebSession, NetError> {
        let token = raw_token.trim().trim_start_matches("oauth:").trim();
        if token.is_empty() {
            return Err(NetError::InvalidArgument(
                "Twitch web session token cannot be empty".to_string(),
            ));
        }
        let validation = self.validate_token(token).await?;
        if validation.client_id != TWITCH_WEB_CLIENT_ID {
            return Err(NetError::OAuth(
                "token does not belong to the Twitch web client".to_string(),
            ));
        }
        if let Some(expected) = expected_user_id
            && validation.user_id != expected
        {
            return Err(NetError::OAuth(
                "Twitch web session belongs to a different Twitch account".to_string(),
            ));
        }
        let session = TwitchWebSession {
            token: token.to_string(),
            user_id: validation.user_id,
            username: validation.login,
            client_id: validation.client_id,
            expires_at: token_expires_at(Some(validation.expires_in).filter(|&v| v > 0)),
            refresh_token: None,
        };
        let encoded = serde_json::to_string(&session)?;
        self.db
            .set_encrypted_secret(SECRET_TWITCH_WEB_SESSION, &encoded)?;
        Ok(session)
    }

    pub fn load_web_session(&self) -> Result<Option<TwitchWebSession>, NetError> {
        let active_uid = self
            .accounts
            .find_by_platform(Platform::Twitch)
            .ok()
            .flatten()
            .map(|a| a.platform_user_id);
        self.load_web_session_for_user(active_uid.as_deref())
    }

    pub fn load_web_session_for_user(
        &self,
        user_id: Option<&str>,
    ) -> Result<Option<TwitchWebSession>, NetError> {
        if let Some(raw) = self.db.get_encrypted_secret(SECRET_TWITCH_WEB_SESSION)? {
            return Ok(Some(serde_json::from_str(&raw)?));
        }
        if let Some(uid) = user_id.filter(|s| !s.is_empty()) {
            let scoped = format!(
                "{LEGACY_SECRET_TWITCH_WEB_SESSION_PREFIX}:{}",
                urlencoding::encode(uid)
            );
            if let Some(raw) = self.db.get_encrypted_secret(&scoped)? {
                return Ok(Some(serde_json::from_str(&raw)?));
            }
        }
        if let Some(raw) = self
            .db
            .get_encrypted_secret(LEGACY_SECRET_TWITCH_WEB_SESSION_PREFIX)?
        {
            return Ok(Some(serde_json::from_str(&raw)?));
        }
        Ok(None)
    }

    pub fn clear_web_session(&self) -> Result<(), NetError> {
        self.db.delete_encrypted_secret(SECRET_TWITCH_WEB_SESSION)?;
        let _ = self
            .db
            .delete_encrypted_secret(LEGACY_SECRET_TWITCH_WEB_SESSION_PREFIX);
        if let Ok(Some(acc)) = self.accounts.find_by_platform(Platform::Twitch) {
            let scoped = format!(
                "{LEGACY_SECRET_TWITCH_WEB_SESSION_PREFIX}:{}",
                urlencoding::encode(&acc.platform_user_id)
            );
            let _ = self.db.delete_encrypted_secret(&scoped);
        }
        Ok(())
    }

    pub async fn validate_token(
        &self,
        access_token: &str,
    ) -> Result<TwitchTokenValidation, NetError> {
        let url = format!("{}/validate", self.auth_base_url);
        let resp = self
            .http
            .get(&url)
            .header("Authorization", format!("OAuth {access_token}"))
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await?;
        if status.as_u16() == 401 {
            return Err(NetError::AuthRequired(
                "Twitch access token is invalid or expired".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        let validation: TwitchTokenValidation = serde_json::from_str(&body)?;
        // Persist any discovered desktop OAuth client_id so refreshes survive restarts even
        // when TWIRCHAT_TWITCH_CLIENT_ID is not set in the environment.
        let cid = validation.client_id.trim();
        if !cid.is_empty() && cid != TWITCH_WEB_CLIENT_ID && cid != TWITCH_TV_CLIENT_ID {
            persist_twitch_client_id(&self.db, cid);
            if let Ok(mut guard) = self.client_id.write()
                && guard.is_none()
            {
                *guard = Some(cid.to_string());
            }
        }
        Ok(validation)
    }

    /// Single-flight per-account Twitch OAuth `refresh_token` refresh.
    /// Concurrent callers for the same `account_id` serialize and reuse the refreshed token.
    pub async fn refresh_token(&self, account_id: &str) -> Result<String, NetError> {
        let initial_access = self
            .accounts
            .get_tokens(account_id)?
            .map(|t| t.access_token);

        let lock = self.account_refresh_lock(account_id).await;
        let _guard = lock.lock().await;

        let current = self.accounts.get_tokens(account_id)?.ok_or_else(|| {
            NetError::AuthRequired(format!("no stored tokens for account {account_id}"))
        })?;

        // Another concurrent task already refreshed this account while we waited.
        if initial_access.as_deref() != Some(current.access_token.as_str())
            && !current.access_token.is_empty()
        {
            return Ok(current.access_token);
        }

        let refresh_token = current
            .refresh_token
            .ok_or_else(|| NetError::InvalidRefreshToken {
                platform: "twitch".to_string(),
            })?;
        let client_id = self.client_id()?;
        let url = format!("{}/token", self.auth_base_url);
        let resp = self
            .http
            .post(&url)
            .form(&[
                ("client_id", client_id.as_str()),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token.as_str()),
            ])
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            if is_invalid_refresh_body(status.as_u16(), &body) {
                warn!(
                    account_id,
                    "Twitch refresh token invalid; clearing stored tokens"
                );
                let _ = self.accounts.clear_tokens(account_id);
                return Err(NetError::InvalidRefreshToken {
                    platform: "twitch".to_string(),
                });
            }
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        let refreshed: OAuthTokenResponse = serde_json::from_str(&body)?;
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

    async fn account_refresh_lock(&self, account_id: &str) -> Arc<Mutex<()>> {
        let mut map = self.refresh_locks.lock().await;
        map.entry(account_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    async fn poll_device_token(
        &self,
        attempt: &TwitchDeviceAttempt,
        android_tv: bool,
        mut cancel_rx: Option<watch::Receiver<bool>>,
    ) -> Result<OAuthTokenResponse, NetError> {
        let mut interval = self
            .poll_min_interval
            .unwrap_or_else(|| Duration::from_secs(attempt.interval_secs));
        let token_url = format!("{}/token", self.auth_base_url);

        while Instant::now() < attempt.deadline {
            let remaining = attempt.deadline.saturating_duration_since(Instant::now());
            let sleep_for = interval.min(remaining);
            if let Some(rx) = cancel_rx.as_mut() {
                if *rx.borrow() {
                    return Err(NetError::Cancelled);
                }
                tokio::select! {
                    _ = tokio::time::sleep(sleep_for) => {}
                    changed = rx.changed() => {
                        if changed.is_err() || *rx.borrow() {
                            return Err(NetError::Cancelled);
                        }
                    }
                }
            } else {
                tokio::time::sleep(sleep_for).await;
            }

            if Instant::now() >= attempt.deadline {
                break;
            }

            let mut form: Vec<(&str, &str)> = vec![
                ("client_id", &attempt.client_id),
                ("device_code", &attempt.device_code),
                ("grant_type", TWITCH_DEVICE_GRANT_TYPE),
            ];
            if !android_tv {
                form.push(("scopes", &attempt.scopes));
            }
            let mut req = self.http.post(&token_url).form(&form);
            if android_tv {
                req = self.apply_android_tv_headers(req);
            }
            let resp = req.send().await?;
            let status = resp.status();
            let body = resp.text().await?;
            if status.is_success() {
                return serde_json::from_str::<OAuthTokenResponse>(&body).map_err(NetError::from);
            }

            let parsed = serde_json::from_str::<OAuthErrorResponse>(&body).ok();
            let reason = parsed
                .as_ref()
                .and_then(|e| e.message.as_deref().or(e.error.as_deref()))
                .unwrap_or("");
            match reason {
                "authorization_pending" => continue,
                "slow_down" => {
                    interval += Duration::from_secs(5);
                    continue;
                }
                "access_denied" => {
                    return Err(NetError::OAuth(
                        "Twitch authorization was declined by the user".to_string(),
                    ));
                }
                "expired_token" | "invalid device code" => break,
                _ if status.as_u16() == 429 => {
                    interval += Duration::from_secs(5);
                    continue;
                }
                _ => {
                    return Err(NetError::HttpStatus {
                        status: status.as_u16(),
                        body,
                    });
                }
            }
        }

        Err(NetError::Timeout(
            "Twitch device code authorization expired".to_string(),
        ))
    }

    async fn fetch_user_profile(
        &self,
        access_token: &str,
        client_id: &str,
        user_id: &str,
    ) -> Result<Option<HelixUserEntry>, NetError> {
        let url = format!(
            "{}/users?id={}",
            self.helix_base_url,
            urlencoding::encode(user_id)
        );
        let resp = self
            .http
            .get(&url)
            .header("Authorization", format!("Bearer {access_token}"))
            .header("Client-Id", client_id)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Ok(None);
        }
        let parsed: HelixUsersResponse = resp.json().await?;
        Ok(parsed.data.into_iter().next())
    }

    fn apply_android_tv_headers(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        req.header("Client-Id", TWITCH_TV_CLIENT_ID)
            .header("Origin", "https://android.tv.twitch.tv")
            .header("Referer", "https://android.tv.twitch.tv/")
            .header(
                "User-Agent",
                "Mozilla/5.0 (Linux; Android 7.1; Smart Box C1) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36",
            )
            .header("X-Device-Id", &self.device_id)
    }
}

fn validate_verification_uri(uri: &str, auth_base_url: &str) -> Result<(), NetError> {
    let parsed = Url::parse(uri)?;
    let origin = parsed.origin().ascii_serialization();
    if origin == "https://www.twitch.tv" || origin == "https://twitch.tv" {
        return Ok(());
    }
    if let Ok(auth_url) = Url::parse(auth_base_url)
        && is_loopback_host(auth_url.host_str())
        && parsed.origin() == auth_url.origin()
    {
        return Ok(());
    }
    Err(NetError::OAuth(format!(
        "unexpected Twitch verification_uri origin: {origin}"
    )))
}

fn is_loopback_host(host: Option<&str>) -> bool {
    matches!(host, Some("127.0.0.1" | "localhost" | "::1"))
}

fn is_invalid_refresh_body(status: u16, body: &str) -> bool {
    if status != 400 && status != 401 {
        return false;
    }
    let lower = body.to_ascii_lowercase();
    lower.contains("invalid refresh token") || lower.contains("invalid_grant")
}
