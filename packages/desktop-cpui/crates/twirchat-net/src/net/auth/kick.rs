use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::Client;
use serde::Deserialize;
use tokio::sync::Mutex;
use tracing::{info, warn};

use super::AuthSignInEvent;
use crate::config::AppConfig;
use crate::model::{AccountUpsert, Platform};
use crate::net::backend_ws::{BackendClient, KickAuthExchangeRequest, KickAuthStartRequest};
use crate::net::error::NetError;
use crate::net::http::{build_http_client, token_expires_at};
use crate::net::pkce::{generate_code_challenge, generate_code_verifier, generate_state};
use crate::store::{AccountStore, ChannelStore, Database};

const SESSION_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone)]
struct PendingPkceSession {
    code_verifier: String,
    expires_at: Instant,
}

#[derive(Debug, Deserialize)]
struct KickUsersResponse {
    #[serde(default)]
    data: Vec<KickUserEntry>,
}

#[derive(Debug, Deserialize)]
struct KickUserEntry {
    user_id: u64,
    name: String,
    #[serde(default)]
    profile_picture: Option<String>,
}

#[derive(Clone)]
pub struct KickAuth {
    backend: BackendClient,
    kick_public_api_url: String,
    redirect_uri: String,
    http: Client,
    accounts: AccountStore,
    channels: ChannelStore,
    pending_sessions: Arc<Mutex<HashMap<String, PendingPkceSession>>>,
    refresh_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
}

impl KickAuth {
    pub fn new(config: &AppConfig, db: Database, backend: BackendClient) -> Result<Self, NetError> {
        Ok(Self {
            backend,
            kick_public_api_url: config
                .endpoints
                .kick_public_api_url
                .trim_end_matches('/')
                .to_string(),
            redirect_uri: config.kick_redirect_uri(),
            http: build_http_client()?,
            accounts: AccountStore::new(db.clone()),
            channels: ChannelStore::new(db),
            pending_sessions: Arc::new(Mutex::new(HashMap::new())),
            refresh_locks: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn with_redirect_uri(mut self, redirect_uri: String) -> Self {
        self.redirect_uri = redirect_uri;
        self
    }

    pub async fn start_auth(&self) -> Result<(String, String), NetError> {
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

        let resp = self
            .backend
            .kick_auth_start(&KickAuthStartRequest {
                code_challenge,
                state: state.clone(),
                redirect_uri: self.redirect_uri.clone(),
            })
            .await?;

        Ok((resp.url, state))
    }

    pub async fn handle_callback(
        &self,
        code: &str,
        state: &str,
    ) -> Result<AuthSignInEvent, NetError> {
        let session = {
            let mut sessions = self.pending_sessions.lock().await;
            sessions.remove(state)
        }
        .ok_or_else(|| NetError::OAuth("unknown or expired Kick OAuth state".to_string()))?;

        if Instant::now() > session.expires_at {
            return Err(NetError::OAuth("Kick OAuth session expired".to_string()));
        }

        let tokens = self
            .backend
            .kick_auth_exchange(&KickAuthExchangeRequest {
                code: code.to_string(),
                code_verifier: session.code_verifier,
                redirect_uri: self.redirect_uri.clone(),
            })
            .await?;

        let user_url = format!("{}/users", self.kick_public_api_url);
        let resp = self
            .http
            .get(&user_url)
            .header("Authorization", format!("Bearer {}", tokens.access_token))
            .send()
            .await?;
        let status = resp.status();
        let body = resp.text().await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body,
            });
        }
        let users: KickUsersResponse = serde_json::from_str(&body)?;
        let user = users
            .data
            .into_iter()
            .next()
            .ok_or_else(|| NetError::OAuth("Kick user info response was empty".to_string()))?;

        let account_id = format!("kick:{}", user.user_id);
        self.accounts.upsert(&AccountUpsert {
            id: account_id.clone(),
            platform: Platform::Kick,
            platform_user_id: user.user_id.to_string(),
            username: user.name.clone(),
            display_name: user.name.clone(),
            avatar_url: user.profile_picture,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            expires_at: token_expires_at(tokens.expires_in),
            scopes: tokens.scope,
        })?;
        self.channels.save(Platform::Kick, &user.name)?;

        info!(username = %user.name, "Kick account signed in via PKCE");
        Ok(AuthSignInEvent {
            platform: Platform::Kick,
            account_id,
            channel_slug: user.name.clone(),
            username: user.name.clone(),
            display_name: user.name,
        })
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
            NetError::AuthRequired(format!("no stored tokens for Kick account {account_id}"))
        })?;
        if initial_access.as_deref() != Some(current.access_token.as_str())
            && !current.access_token.is_empty()
        {
            return Ok(current.access_token);
        }

        let refresh_token = current
            .refresh_token
            .ok_or_else(|| NetError::InvalidRefreshToken {
                platform: "kick".to_string(),
            })?;
        match self.backend.kick_auth_refresh(&refresh_token).await {
            Ok(refreshed) => {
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
            Err(NetError::HttpStatus { status, body })
                if (status == 400 || status == 401)
                    && body.to_ascii_lowercase().contains("invalid") =>
            {
                warn!(account_id, "Kick refresh token rejected; clearing tokens");
                let _ = self.accounts.clear_tokens(account_id);
                Err(NetError::InvalidRefreshToken {
                    platform: "kick".to_string(),
                })
            }
            Err(err) => Err(err),
        }
    }
}
