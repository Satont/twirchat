use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::Client;
use serde::Deserialize;
use tokio::sync::Mutex;
use tracing::info;
use url::Url;

use super::AuthSignInEvent;
use crate::config::AppConfig;
use crate::model::{AccountUpsert, Platform};
use crate::net::error::NetError;
use crate::net::http::{build_http_client, now_unix_secs};
use crate::net::pkce::generate_state;
use crate::store::{AccountStore, ChannelStore, Database};

pub const DEFAULT_VKPLAY_AUTH_URL: &str = "https://auth.live.vkvideo.ru/app/oauth2/authorize";
pub const DEFAULT_VKPLAY_DEV_API_BASE: &str = "https://apidev.live.vkvideo.ru";
pub const VKPLAY_SCOPE: &str = "chat:message:send";

const SESSION_TTL: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Deserialize)]
struct VkPlayCurrentUserEnvelope {
    data: VkPlayCurrentUserData,
}

#[derive(Debug, Deserialize)]
struct VkPlayCurrentUserData {
    #[serde(default)]
    channel: Option<VkPlayChannelRef>,
    #[serde(default)]
    channels: Vec<VkPlayChannelRef>,
    user: VkPlayUserEntry,
}

#[derive(Debug, Deserialize)]
struct VkPlayChannelRef {
    url: String,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum VkPlayUserId {
    Num(i64),
    Str(String),
}

impl VkPlayUserId {
    fn into_string(self) -> String {
        match self {
            VkPlayUserId::Num(n) => n.to_string(),
            VkPlayUserId::Str(s) => s,
        }
    }
}

#[derive(Debug, Deserialize)]
struct VkPlayUserEntry {
    id: VkPlayUserId,
    nick: String,
    #[serde(default)]
    avatar_url: Option<String>,
}

#[derive(Clone)]
pub struct VkPlayAuth {
    auth_url: String,
    api_base: String,
    redirect_uri: String,
    client_id: Option<String>,
    http: Client,
    accounts: AccountStore,
    channels: ChannelStore,
    pending_sessions: Arc<Mutex<HashMap<String, Instant>>>,
}

impl VkPlayAuth {
    pub fn new(config: &AppConfig, db: Database) -> Result<Self, NetError> {
        Ok(Self {
            auth_url: DEFAULT_VKPLAY_AUTH_URL.to_string(),
            api_base: DEFAULT_VKPLAY_DEV_API_BASE.to_string(),
            redirect_uri: config.vkplay_redirect_uri(),
            client_id: config.oauth_clients.vkplay_client_id.clone(),
            http: build_http_client()?,
            accounts: AccountStore::new(db.clone()),
            channels: ChannelStore::new(db),
            pending_sessions: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn with_endpoints(
        mut self,
        auth_url: String,
        api_base: String,
        redirect_uri: String,
    ) -> Self {
        self.auth_url = auth_url;
        self.api_base = api_base.trim_end_matches('/').to_string();
        self.redirect_uri = redirect_uri;
        self
    }

    pub async fn start_auth(&self) -> Result<(String, String), NetError> {
        let client_id = self.client_id.as_deref().ok_or_else(|| {
            NetError::OAuth(
                "TWIRCHAT_VKPLAY_CLIENT_ID is not configured for VK Play Live OAuth".to_string(),
            )
        })?;
        let state = generate_state();
        let now = Instant::now();
        {
            let mut sessions = self.pending_sessions.lock().await;
            sessions.retain(|_, exp| *exp > now);
            sessions.insert(state.clone(), now + SESSION_TTL);
        }

        let mut url = Url::parse(&self.auth_url)?;
        url.query_pairs_mut()
            .append_pair("client_id", client_id)
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("response_type", "token")
            .append_pair("scope", VKPLAY_SCOPE)
            .append_pair("state", &state);

        Ok((url.to_string(), state))
    }

    pub async fn handle_token_params(
        &self,
        params: &HashMap<String, String>,
    ) -> Result<AuthSignInEvent, NetError> {
        if let Some(err) = params.get("error") {
            let desc = params
                .get("error_description")
                .map(String::as_str)
                .unwrap_or("");
            return Err(NetError::OAuth(format!(
                "VK Play Live OAuth error: {err} {desc}"
            )));
        }

        let state = params
            .get("state")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| NetError::OAuth("missing state in VK Play callback".to_string()))?;
        let access_token = params
            .get("access_token")
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                NetError::OAuth("missing access_token in VK Play callback".to_string())
            })?;
        let token_type = params
            .get("token_type")
            .ok_or_else(|| NetError::OAuth("missing token_type in VK Play callback".to_string()))?;
        if !token_type.eq_ignore_ascii_case("bearer") {
            return Err(NetError::OAuth(
                "VK Play Live returned a non-bearer token".to_string(),
            ));
        }
        let expire_time: i64 = params
            .get("expire_time")
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| {
                NetError::OAuth("invalid expire_time in VK Play callback".to_string())
            })?;
        if expire_time <= now_unix_secs() {
            return Err(NetError::OAuth(
                "VK Play Live returned an expired token".to_string(),
            ));
        }

        let expires_at = {
            let mut sessions = self.pending_sessions.lock().await;
            sessions.remove(state)
        }
        .ok_or_else(|| NetError::OAuth("unknown or expired VK Play OAuth state".to_string()))?;
        if Instant::now() > expires_at {
            return Err(NetError::OAuth(
                "VK Play Live OAuth session expired".to_string(),
            ));
        }

        let url = format!("{}/v1/current_user", self.api_base);
        let resp = self
            .http
            .get(&url)
            .header("Authorization", format!("Bearer {access_token}"))
            .header("Origin", "https://live.vkvideo.ru")
            .header("User-Agent", "TwirChat")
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
        let parsed: VkPlayCurrentUserEnvelope = serde_json::from_str(&body)?;
        let channel_slug = parsed
            .data
            .channel
            .map(|c| c.url)
            .or_else(|| parsed.data.channels.into_iter().next().map(|c| c.url))
            .unwrap_or_else(|| parsed.data.user.nick.clone());
        let user_id = parsed.data.user.id.into_string();
        let display_name = parsed.data.user.nick;
        let account_id = format!("vkplay:{user_id}");

        self.accounts.upsert(&AccountUpsert {
            id: account_id.clone(),
            platform: Platform::VkPlay,
            platform_user_id: user_id,
            username: channel_slug.clone(),
            display_name: display_name.clone(),
            avatar_url: parsed.data.user.avatar_url,
            access_token: access_token.clone(),
            refresh_token: None,
            expires_at: Some(expire_time),
            scopes: vec![VKPLAY_SCOPE.to_string()],
        })?;
        self.channels.save(Platform::VkPlay, &channel_slug)?;

        info!(channel = %channel_slug, "VK Play Live account signed in");
        Ok(AuthSignInEvent {
            platform: Platform::VkPlay,
            account_id,
            channel_slug: channel_slug.clone(),
            username: channel_slug,
            display_name,
        })
    }
}
