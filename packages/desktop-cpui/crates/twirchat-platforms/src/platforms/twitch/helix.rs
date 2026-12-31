use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::domain::sanitize_display_text;
use crate::model::{Platform, StreamStatus};
use crate::net::auth::TwitchAuth;
use crate::net::error::NetError;
use crate::net::http::{build_http_client, now_unix_secs};
use crate::platforms::events::PinnedChatMessage;
use crate::store::AccountStore;

#[derive(Debug, Clone)]
pub struct TwitchHelixCredentials {
    pub access_token: String,
    pub client_id: String,
    pub user_id: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixUser {
    pub id: String,
    pub login: String,
    pub display_name: String,
    #[serde(default)]
    pub profile_image_url: String,
    #[serde(default)]
    pub offline_image_url: String,
    #[serde(default)]
    pub broadcaster_type: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixStream {
    pub id: String,
    pub user_id: String,
    pub user_login: String,
    pub user_name: String,
    pub game_id: String,
    pub game_name: String,
    pub title: String,
    pub viewer_count: u64,
    pub started_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixChannelInfo {
    pub broadcaster_id: String,
    pub broadcaster_login: String,
    pub broadcaster_name: String,
    pub title: String,
    pub game_id: String,
    pub game_name: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixCategory {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub box_art_url: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixChatter {
    pub user_id: String,
    pub user_login: String,
    pub user_name: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixChattersPage {
    pub total: u64,
    pub chatters: Vec<HelixChatter>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixRoleUser {
    pub user_id: String,
    pub user_login: String,
    pub user_name: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixBlockedTerm {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixChatSettings {
    pub slow_mode: bool,
    #[serde(default)]
    pub slow_mode_wait_time: Option<u32>,
    pub follower_mode: bool,
    #[serde(default)]
    pub follower_mode_duration: Option<u32>,
    pub subscriber_mode: bool,
    pub emote_mode: bool,
    pub unique_chat_mode: bool,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ChatSettingsPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slow_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slow_mode_wait_time: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follower_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follower_mode_duration: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subscriber_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emote_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unique_chat_mode: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixFollowRelation {
    pub user_id: String,
    pub user_login: String,
    pub user_name: String,
    pub followed_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixFollowedChannel {
    pub broadcaster_id: String,
    pub broadcaster_login: String,
    pub broadcaster_name: String,
    pub followed_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixUserCardInfo {
    pub user: HelixUser,
    pub followed_at: Option<String>,
    pub subscription_tier: Option<String>,
    pub is_gift_sub: bool,
    pub chat_color: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixPollChoice {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub votes: u64,
    #[serde(default)]
    pub channel_points_votes: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixPoll {
    pub id: String,
    pub broadcaster_id: String,
    pub title: String,
    pub status: String,
    pub duration: u32,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub ended_at: Option<String>,
    #[serde(default)]
    pub choices: Vec<HelixPollChoice>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixPredictionOutcome {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub users: u64,
    #[serde(default)]
    pub channel_points: u64,
    #[serde(default)]
    pub color: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixPrediction {
    pub id: String,
    pub broadcaster_id: String,
    pub title: String,
    pub status: String,
    #[serde(default)]
    pub winning_outcome_id: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub locked_at: Option<String>,
    #[serde(default)]
    pub outcomes: Vec<HelixPredictionOutcome>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct HelixRewardImage {
    #[serde(default)]
    pub url_1x: Option<String>,
    #[serde(default)]
    pub url_2x: Option<String>,
    #[serde(default)]
    pub url_4x: Option<String>,
}

impl HelixRewardImage {
    pub fn best_url(&self) -> Option<&str> {
        self.url_2x
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.url_4x
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .or_else(|| {
                self.url_1x
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixCustomReward {
    pub id: String,
    pub title: String,
    pub cost: u64,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub is_enabled: bool,
    #[serde(default)]
    pub is_paused: bool,
    #[serde(default)]
    pub is_user_input_required: bool,
    #[serde(default = "default_true")]
    pub is_in_stock: bool,
    #[serde(default)]
    pub background_color: Option<String>,
    #[serde(default)]
    pub image: Option<HelixRewardImage>,
    #[serde(default)]
    pub default_image: Option<HelixRewardImage>,
    /// Resolved reward artwork URL (populated from GQL or Helix image fields).
    #[serde(default)]
    pub image_url: Option<String>,
    /// Twitch automatic reward type (e.g. `SEND_HIGHLIGHTED_MESSAGE`) when loaded via GQL.
    #[serde(default)]
    pub automatic_type: Option<String>,
    /// Whether Twitch hides this automatic reward from channel subscribers.
    #[serde(default)]
    pub is_hidden_for_subs: bool,
    /// Optional ISO-8601 cooldown expiration timestamp.
    #[serde(default)]
    pub cooldown_expires_at: Option<String>,
}

impl HelixCustomReward {
    pub fn resolved_image_url(&self) -> Option<&str> {
        self.image_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| self.image.as_ref().and_then(HelixRewardImage::best_url))
            .or_else(|| {
                self.default_image
                    .as_ref()
                    .and_then(HelixRewardImage::best_url)
            })
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixRewardRedemption {
    pub id: String,
    pub reward: HelixRedemptionRewardRef,
    pub user_id: String,
    pub user_login: String,
    pub user_name: String,
    #[serde(default)]
    pub user_input: String,
    pub status: String,
    pub redeemed_at: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixRedemptionRewardRef {
    pub id: String,
    pub title: String,
    pub cost: u64,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HelixEventSubSubscription {
    pub id: String,
    #[serde(rename = "type")]
    pub sub_type: String,
    pub status: String,
}

#[derive(Debug, Deserialize)]
struct DataEnvelope<T> {
    #[serde(default = "Vec::new")]
    data: Vec<T>,
    #[serde(default)]
    total: Option<u64>,
    #[serde(default)]
    pagination: Option<Pagination>,
}

#[derive(Debug, Deserialize)]
struct Pagination {
    #[serde(default)]
    cursor: Option<String>,
}

#[derive(Clone)]
pub struct TwitchHelixClient {
    base_url: String,
    http: Client,
    accounts: Option<AccountStore>,
    twitch_auth: Option<TwitchAuth>,
}

impl TwitchHelixClient {
    pub fn new(base_url: String) -> Result<Self, NetError> {
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            http: build_http_client()?,
            accounts: None,
            twitch_auth: None,
        })
    }

    pub fn with_auth(mut self, accounts: AccountStore, twitch_auth: Option<TwitchAuth>) -> Self {
        self.accounts = Some(accounts);
        self.twitch_auth = twitch_auth;
        self
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    fn resolve_account_id_for_user(&self, user_id: &str) -> Option<String> {
        let store = self.accounts.as_ref()?;
        let direct = format!("twitch:{user_id}");
        if store.find_by_id(&direct).ok().flatten().is_some() {
            return Some(direct);
        }
        store
            .find_all()
            .ok()?
            .into_iter()
            .find(|a| a.platform == Platform::Twitch && a.platform_user_id == user_id)
            .map(|a| a.id)
    }

    async fn resolve_effective_token(
        &self,
        creds: &TwitchHelixCredentials,
        account_id: Option<&str>,
        force_refresh: bool,
    ) -> Result<String, NetError> {
        let Some(acc_id) = account_id else {
            return Ok(creds.access_token.clone());
        };
        let Some(store) = &self.accounts else {
            return Ok(creds.access_token.clone());
        };
        let Ok(Some(tokens)) = store.get_tokens(acc_id) else {
            return Ok(creds.access_token.clone());
        };
        let expiring_soon = tokens
            .expires_at
            .is_some_and(|exp| exp <= now_unix_secs() + 300);
        if (force_refresh || expiring_soon)
            && let Some(auth) = &self.twitch_auth
        {
            match auth.refresh_token(acc_id).await {
                Ok(fresh) => return Ok(fresh),
                Err(err) if force_refresh => return Err(err),
                Err(err) => {
                    warn!(account_id = acc_id, error = %err, "proactive Helix token refresh failed");
                }
            }
        }
        if !tokens.access_token.is_empty() {
            Ok(tokens.access_token)
        } else {
            Ok(creds.access_token.clone())
        }
    }

    async fn request_json<T: for<'de> Deserialize<'de>>(
        &self,
        method: Method,
        path_and_query: &str,
        creds: &TwitchHelixCredentials,
        body: Option<&serde_json::Value>,
    ) -> Result<T, NetError> {
        let text = self
            .request_raw(method, path_and_query, creds, body)
            .await?;
        serde_json::from_str(&text).map_err(NetError::from)
    }

    async fn request_empty(
        &self,
        method: Method,
        path_and_query: &str,
        creds: &TwitchHelixCredentials,
        body: Option<&serde_json::Value>,
    ) -> Result<(), NetError> {
        let _ = self
            .request_raw(method, path_and_query, creds, body)
            .await?;
        Ok(())
    }

    async fn request_raw(
        &self,
        method: Method,
        path_and_query: &str,
        creds: &TwitchHelixCredentials,
        body: Option<&serde_json::Value>,
    ) -> Result<String, NetError> {
        let url = format!("{}{}", self.base_url, path_and_query);
        let account_id = self.resolve_account_id_for_user(&creds.user_id);
        let mut token = self
            .resolve_effective_token(creds, account_id.as_deref(), false)
            .await?;

        let mut req = self
            .http
            .request(method.clone(), &url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Client-Id", &creds.client_id);
        if let Some(json_body) = body {
            req = req.json(json_body);
        }
        let mut resp = req.send().await?;

        if resp.status().as_u16() == 401 && self.twitch_auth.is_some() && account_id.is_some() {
            token = self
                .resolve_effective_token(creds, account_id.as_deref(), true)
                .await?;
            let mut retry = self
                .http
                .request(method, &url)
                .header("Authorization", format!("Bearer {token}"))
                .header("Client-Id", &creds.client_id);
            if let Some(json_body) = body {
                retry = retry.json(json_body);
            }
            resp = retry.send().await?;
        }

        let status = resp.status();
        let text = resp.text().await?;
        if status.as_u16() == 401 {
            return Err(NetError::AuthRequired(format!("Twitch Helix 401: {text}")));
        }
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: text,
            });
        }
        Ok(text)
    }

    // ---- Users ----

    pub async fn get_users_by_login(
        &self,
        creds: &TwitchHelixCredentials,
        logins: &[String],
    ) -> Result<Vec<HelixUser>, NetError> {
        if logins.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for chunk in logins.chunks(100) {
            let qs = chunk
                .iter()
                .map(|l| format!("login={}", urlencoding::encode(&l.to_lowercase())))
                .collect::<Vec<_>>()
                .join("&");
            let env: DataEnvelope<HelixUser> = self
                .request_json(Method::GET, &format!("/users?{qs}"), creds, None)
                .await?;
            out.extend(env.data);
        }
        Ok(out)
    }

    pub async fn get_users_by_id(
        &self,
        creds: &TwitchHelixCredentials,
        ids: &[String],
    ) -> Result<Vec<HelixUser>, NetError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for chunk in ids.chunks(100) {
            let qs = chunk
                .iter()
                .map(|id| format!("id={}", urlencoding::encode(id)))
                .collect::<Vec<_>>()
                .join("&");
            let env: DataEnvelope<HelixUser> = self
                .request_json(Method::GET, &format!("/users?{qs}"), creds, None)
                .await?;
            out.extend(env.data);
        }
        Ok(out)
    }

    pub async fn resolve_user_id(
        &self,
        creds: &TwitchHelixCredentials,
        login_or_id: &str,
    ) -> Result<String, NetError> {
        let cleaned = login_or_id
            .trim()
            .trim_start_matches('@')
            .trim_start_matches('#');
        if cleaned.is_empty() {
            return Err(NetError::InvalidArgument(
                "username cannot be empty".to_string(),
            ));
        }
        let users = self
            .get_users_by_login(creds, &[cleaned.to_lowercase()])
            .await?;
        users
            .into_iter()
            .next()
            .map(|u| u.id)
            .ok_or_else(|| NetError::NotFound(format!("Twitch user '{cleaned}' not found")))
    }

    // ---- Moderation ----

    pub async fn ban_user(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        target_user_id: &str,
        reason: Option<&str>,
    ) -> Result<(), NetError> {
        let mut data = serde_json::json!({ "user_id": target_user_id });
        if let Some(r) = reason.filter(|s| !s.is_empty()) {
            data["reason"] = serde_json::json!(r);
        }
        let path = format!(
            "/moderation/bans?broadcaster_id={}&moderator_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        self.request_empty(
            Method::POST,
            &path,
            creds,
            Some(&serde_json::json!({ "data": data })),
        )
        .await
    }

    pub async fn timeout_user(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        target_user_id: &str,
        duration_secs: u32,
        reason: Option<&str>,
    ) -> Result<(), NetError> {
        let clamped = duration_secs.clamp(1, 1_209_600);
        let mut data = serde_json::json!({
            "user_id": target_user_id,
            "duration": clamped,
        });
        if let Some(r) = reason.filter(|s| !s.is_empty()) {
            data["reason"] = serde_json::json!(r);
        }
        let path = format!(
            "/moderation/bans?broadcaster_id={}&moderator_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        self.request_empty(
            Method::POST,
            &path,
            creds,
            Some(&serde_json::json!({ "data": data })),
        )
        .await
    }

    pub async fn unban_user(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        target_user_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/moderation/bans?broadcaster_id={}&moderator_id={}&user_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id),
            urlencoding::encode(target_user_id)
        );
        self.request_empty(Method::DELETE, &path, creds, None).await
    }

    pub async fn delete_message(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        message_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/moderation/chat?broadcaster_id={}&moderator_id={}&message_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id),
            urlencoding::encode(message_id)
        );
        self.request_empty(Method::DELETE, &path, creds, None).await
    }

    pub async fn clear_chat(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/moderation/chat?broadcaster_id={}&moderator_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        self.request_empty(Method::DELETE, &path, creds, None).await
    }

    pub async fn get_chat_settings(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<HelixChatSettings, NetError> {
        let path = format!(
            "/chat/settings?broadcaster_id={}",
            urlencoding::encode(broadcaster_id)
        );
        let env: DataEnvelope<HelixChatSettings> =
            self.request_json(Method::GET, &path, creds, None).await?;
        env.data
            .into_iter()
            .next()
            .ok_or_else(|| NetError::NotFound("chat settings unavailable".to_string()))
    }

    pub async fn update_chat_settings(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        patch: &ChatSettingsPatch,
    ) -> Result<HelixChatSettings, NetError> {
        let path = format!(
            "/chat/settings?broadcaster_id={}&moderator_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        let body = serde_json::to_value(patch)?;
        let env: DataEnvelope<HelixChatSettings> = self
            .request_json(Method::PATCH, &path, creds, Some(&body))
            .await?;
        env.data
            .into_iter()
            .next()
            .ok_or_else(|| NetError::Protocol("empty chat settings response".to_string()))
    }

    pub async fn send_announcement(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        message: &str,
        color: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/chat/announcements?broadcaster_id={}&moderator_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        let body = serde_json::json!({ "message": message, "color": color });
        self.request_empty(Method::POST, &path, creds, Some(&body))
            .await
    }

    pub async fn warn_user(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        target_user_id: &str,
        reason: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/moderation/warnings?broadcaster_id={}&moderator_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        let body = serde_json::json!({
            "data": { "user_id": target_user_id, "reason": reason }
        });
        self.request_empty(Method::POST, &path, creds, Some(&body))
            .await
    }

    pub async fn set_shield_mode(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        is_active: bool,
    ) -> Result<(), NetError> {
        let path = format!(
            "/moderation/shield_mode?broadcaster_id={}&moderator_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        let body = serde_json::json!({ "is_active": is_active });
        self.request_empty(Method::PUT, &path, creds, Some(&body))
            .await
    }

    pub async fn get_blocked_terms(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<Vec<HelixBlockedTerm>, NetError> {
        let path = format!(
            "/moderation/blocked_terms?broadcaster_id={}&moderator_id={}&first=100",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        let env: DataEnvelope<HelixBlockedTerm> =
            self.request_json(Method::GET, &path, creds, None).await?;
        Ok(env.data)
    }

    pub async fn add_blocked_term(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        text: &str,
    ) -> Result<HelixBlockedTerm, NetError> {
        let path = format!(
            "/moderation/blocked_terms?broadcaster_id={}&moderator_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        let body = serde_json::json!({ "text": text });
        let env: DataEnvelope<HelixBlockedTerm> = self
            .request_json(Method::POST, &path, creds, Some(&body))
            .await?;
        env.data
            .into_iter()
            .next()
            .ok_or_else(|| NetError::Protocol("empty blocked term response".to_string()))
    }

    pub async fn remove_blocked_term(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        term_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/moderation/blocked_terms?broadcaster_id={}&moderator_id={}&id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id),
            urlencoding::encode(term_id)
        );
        self.request_empty(Method::DELETE, &path, creds, None).await
    }

    pub async fn manage_automod_message(
        &self,
        creds: &TwitchHelixCredentials,
        msg_id: &str,
        allow: bool,
    ) -> Result<(), NetError> {
        let body = serde_json::json!({
            "user_id": creds.user_id,
            "msg_id": msg_id,
            "action": if allow { "ALLOW" } else { "DENY" },
        });
        self.request_empty(
            Method::POST,
            "/moderation/automod/message",
            creds,
            Some(&body),
        )
        .await
    }

    pub async fn set_suspicious_user(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        target_user_id: &str,
        status: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/moderation/suspicious_users?broadcaster_id={}&moderator_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        let body = serde_json::json!({
            "user_id": target_user_id,
            "status": status,
        });
        self.request_empty(Method::POST, &path, creds, Some(&body))
            .await
    }

    pub async fn remove_suspicious_user(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        target_user_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/moderation/suspicious_users?broadcaster_id={}&moderator_id={}&user_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id),
            urlencoding::encode(target_user_id)
        );
        self.request_empty(Method::DELETE, &path, creds, None).await
    }

    // ---- Roles, Raids, Broadcast, Clips, Markers ----

    pub async fn add_moderator(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        user_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/moderation/moderators?broadcaster_id={}&user_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(user_id)
        );
        self.request_empty(Method::POST, &path, creds, None).await
    }

    pub async fn remove_moderator(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        user_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/moderation/moderators?broadcaster_id={}&user_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(user_id)
        );
        self.request_empty(Method::DELETE, &path, creds, None).await
    }

    async fn get_paginated_role_users(
        &self,
        creds: &TwitchHelixCredentials,
        endpoint: &str,
        broadcaster_id: &str,
    ) -> Result<Vec<HelixRoleUser>, NetError> {
        const MAX_ROLE_PAGES: usize = 20;
        let mut users = Vec::new();
        let mut seen_cursors = std::collections::HashSet::new();
        let mut cursor: Option<String> = None;

        for _ in 0..MAX_ROLE_PAGES {
            let mut path = format!(
                "{endpoint}?broadcaster_id={}&first=100",
                urlencoding::encode(broadcaster_id)
            );
            if let Some(c) = cursor.as_deref() {
                path.push_str("&after=");
                path.push_str(&urlencoding::encode(c));
            }
            let env: DataEnvelope<HelixRoleUser> =
                self.request_json(Method::GET, &path, creds, None).await?;
            users.extend(env.data);

            let Some(next) = env
                .pagination
                .and_then(|p| p.cursor)
                .filter(|c| !c.is_empty())
            else {
                break;
            };
            if !seen_cursors.insert(next.clone()) {
                return Err(NetError::Protocol(
                    "Twitch role list repeated a pagination cursor".to_string(),
                ));
            }
            cursor = Some(next);
        }
        Ok(users)
    }

    pub async fn get_moderators(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<Vec<HelixRoleUser>, NetError> {
        self.get_paginated_role_users(creds, "/moderation/moderators", broadcaster_id)
            .await
    }

    pub async fn add_vip(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        user_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/channels/vips?broadcaster_id={}&user_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(user_id)
        );
        self.request_empty(Method::POST, &path, creds, None).await
    }

    pub async fn remove_vip(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        user_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/channels/vips?broadcaster_id={}&user_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(user_id)
        );
        self.request_empty(Method::DELETE, &path, creds, None).await
    }

    pub async fn get_vips(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<Vec<HelixRoleUser>, NetError> {
        self.get_paginated_role_users(creds, "/channels/vips", broadcaster_id)
            .await
    }

    pub async fn start_raid(
        &self,
        creds: &TwitchHelixCredentials,
        from_broadcaster_id: &str,
        to_broadcaster_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/raids?from_broadcaster_id={}&to_broadcaster_id={}",
            urlencoding::encode(from_broadcaster_id),
            urlencoding::encode(to_broadcaster_id)
        );
        self.request_empty(Method::POST, &path, creds, None).await
    }

    pub async fn cancel_raid(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/raids?broadcaster_id={}",
            urlencoding::encode(broadcaster_id)
        );
        self.request_empty(Method::DELETE, &path, creds, None).await
    }

    pub async fn send_shoutout(
        &self,
        creds: &TwitchHelixCredentials,
        from_broadcaster_id: &str,
        to_broadcaster_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/chat/shoutouts?from_broadcaster_id={}&to_broadcaster_id={}&moderator_id={}",
            urlencoding::encode(from_broadcaster_id),
            urlencoding::encode(to_broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        self.request_empty(Method::POST, &path, creds, None).await
    }

    pub async fn start_commercial(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        length_secs: u32,
    ) -> Result<(), NetError> {
        let body = serde_json::json!({
            "broadcaster_id": broadcaster_id,
            "length": length_secs.clamp(30, 180),
        });
        self.request_empty(Method::POST, "/channels/commercial", creds, Some(&body))
            .await
    }

    pub async fn create_clip(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<String, NetError> {
        #[derive(Deserialize)]
        struct ClipEntry {
            edit_url: String,
        }
        let path = format!(
            "/clips?broadcaster_id={}",
            urlencoding::encode(broadcaster_id)
        );
        let env: DataEnvelope<ClipEntry> =
            self.request_json(Method::POST, &path, creds, None).await?;
        env.data
            .into_iter()
            .next()
            .map(|c| c.edit_url)
            .ok_or_else(|| NetError::Protocol("empty clip response".to_string()))
    }

    pub async fn create_stream_marker(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        description: Option<&str>,
    ) -> Result<(), NetError> {
        let mut body = serde_json::json!({ "user_id": broadcaster_id });
        if let Some(desc) = description.filter(|s| !s.is_empty()) {
            body["description"] = serde_json::json!(desc);
        }
        self.request_empty(Method::POST, "/streams/markers", creds, Some(&body))
            .await
    }

    pub async fn get_channels(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_ids: &[String],
    ) -> Result<Vec<HelixChannelInfo>, NetError> {
        if broadcaster_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for chunk in broadcaster_ids.chunks(100) {
            let qs = chunk
                .iter()
                .map(|id| format!("broadcaster_id={}", urlencoding::encode(id)))
                .collect::<Vec<_>>()
                .join("&");
            let env: DataEnvelope<HelixChannelInfo> = self
                .request_json(Method::GET, &format!("/channels?{qs}"), creds, None)
                .await?;
            out.extend(env.data);
        }
        Ok(out)
    }

    pub async fn update_channel_info(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        title: Option<&str>,
        game_id: Option<&str>,
    ) -> Result<(), NetError> {
        let mut body = serde_json::Map::new();
        if let Some(t) = title {
            body.insert("title".to_string(), serde_json::json!(t));
        }
        if let Some(g) = game_id {
            body.insert("game_id".to_string(), serde_json::json!(g));
        }
        let path = format!(
            "/channels?broadcaster_id={}",
            urlencoding::encode(broadcaster_id)
        );
        self.request_empty(
            Method::PATCH,
            &path,
            creds,
            Some(&serde_json::Value::Object(body)),
        )
        .await
    }

    pub async fn search_categories(
        &self,
        creds: &TwitchHelixCredentials,
        query: &str,
    ) -> Result<Vec<HelixCategory>, NetError> {
        let path = format!(
            "/search/categories?query={}&first=10",
            urlencoding::encode(query)
        );
        let env: DataEnvelope<HelixCategory> =
            self.request_json(Method::GET, &path, creds, None).await?;
        Ok(env.data)
    }

    pub async fn get_streams(
        &self,
        creds: &TwitchHelixCredentials,
        user_ids: &[String],
    ) -> Result<Vec<HelixStream>, NetError> {
        if user_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for chunk in user_ids.chunks(100) {
            let qs = chunk
                .iter()
                .map(|id| format!("user_id={}", urlencoding::encode(id)))
                .collect::<Vec<_>>()
                .join("&");
            let env: DataEnvelope<HelixStream> = self
                .request_json(
                    Method::GET,
                    &format!("/streams?{qs}&first=100"),
                    creds,
                    None,
                )
                .await?;
            out.extend(env.data);
        }
        Ok(out)
    }

    pub async fn get_bulk_stream_statuses(
        &self,
        creds: &TwitchHelixCredentials,
        logins: &[String],
    ) -> Result<Vec<StreamStatus>, NetError> {
        let users = self.get_users_by_login(creds, logins).await?;
        let ids: Vec<String> = users.iter().map(|u| u.id.clone()).collect();
        let (streams, channels) = tokio::try_join!(
            self.get_streams(creds, &ids),
            self.get_channels(creds, &ids)
        )?;

        let stream_map: std::collections::HashMap<String, HelixStream> = streams
            .into_iter()
            .map(|s| (s.user_id.clone(), s))
            .collect();
        let channel_map: std::collections::HashMap<String, HelixChannelInfo> = channels
            .into_iter()
            .map(|c| (c.broadcaster_id.clone(), c))
            .collect();

        let mut statuses = Vec::with_capacity(users.len());
        for user in users {
            if let Some(live) = stream_map.get(&user.id) {
                statuses.push(StreamStatus {
                    platform: Platform::Twitch,
                    channel_id: user.login.to_lowercase(),
                    is_live: true,
                    title: live.title.clone(),
                    category_id: Some(live.game_id.clone()).filter(|s| !s.is_empty()),
                    category_name: Some(live.game_name.clone()).filter(|s| !s.is_empty()),
                    viewer_count: Some(live.viewer_count),
                });
            } else {
                let ch = channel_map.get(&user.id);
                statuses.push(StreamStatus {
                    platform: Platform::Twitch,
                    channel_id: user.login.to_lowercase(),
                    is_live: false,
                    title: ch.map(|c| c.title.clone()).unwrap_or_default(),
                    category_id: ch.map(|c| c.game_id.clone()).filter(|s| !s.is_empty()),
                    category_name: ch.map(|c| c.game_name.clone()).filter(|s| !s.is_empty()),
                    viewer_count: None,
                });
            }
        }
        Ok(statuses)
    }

    // ---- User Chat Color, Blocks, Whispers, Chatters, User Card, Followed ----

    /// Fetches the active pinned chat message via Helix `GET /chat/pins` (requires
    /// `moderator:read:chat_messages` or `user:read:chat` on the broadcaster's channel).
    pub async fn get_pinned_chat_message(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<Option<PinnedChatMessage>, NetError> {
        let path = format!(
            "/chat/pins?broadcaster_id={}&moderator_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        let val: serde_json::Value = self.request_json(Method::GET, &path, creds, None).await?;
        Ok(parse_helix_pinned_chat_response(&val))
    }

    pub async fn update_chat_color(
        &self,
        creds: &TwitchHelixCredentials,
        color: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/chat/color?user_id={}&color={}",
            urlencoding::encode(&creds.user_id),
            urlencoding::encode(color)
        );
        self.request_empty(Method::PUT, &path, creds, None).await
    }

    pub async fn get_chat_color(
        &self,
        creds: &TwitchHelixCredentials,
        user_id: &str,
    ) -> Result<Option<String>, NetError> {
        #[derive(Deserialize)]
        struct ColorRow {
            #[serde(default)]
            color: String,
        }
        let path = format!("/chat/color?user_id={}", urlencoding::encode(user_id));
        let env: DataEnvelope<ColorRow> =
            self.request_json(Method::GET, &path, creds, None).await?;
        Ok(env
            .data
            .into_iter()
            .next()
            .map(|r| r.color)
            .filter(|c| !c.is_empty()))
    }

    pub async fn block_user(
        &self,
        creds: &TwitchHelixCredentials,
        target_user_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/users/blocks?target_user_id={}",
            urlencoding::encode(target_user_id)
        );
        self.request_empty(Method::PUT, &path, creds, None).await
    }

    pub async fn unblock_user(
        &self,
        creds: &TwitchHelixCredentials,
        target_user_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/users/blocks?target_user_id={}",
            urlencoding::encode(target_user_id)
        );
        self.request_empty(Method::DELETE, &path, creds, None).await
    }

    pub async fn send_whisper(
        &self,
        creds: &TwitchHelixCredentials,
        to_user_id: &str,
        message: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/whispers?from_user_id={}&to_user_id={}",
            urlencoding::encode(&creds.user_id),
            urlencoding::encode(to_user_id)
        );
        let body = serde_json::json!({ "message": message });
        self.request_empty(Method::POST, &path, creds, Some(&body))
            .await
    }

    pub async fn get_chatters(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        cursor: Option<&str>,
    ) -> Result<HelixChattersPage, NetError> {
        let mut path = format!(
            "/chat/chatters?broadcaster_id={}&moderator_id={}&first=1000",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(&creds.user_id)
        );
        if let Some(c) = cursor {
            path.push_str("&after=");
            path.push_str(&urlencoding::encode(c));
        }
        let env: DataEnvelope<HelixChatter> =
            self.request_json(Method::GET, &path, creds, None).await?;
        Ok(HelixChattersPage {
            total: env.total.unwrap_or(env.data.len() as u64),
            chatters: env.data,
            cursor: env.pagination.and_then(|p| p.cursor),
        })
    }

    pub async fn get_followed_channels(
        &self,
        creds: &TwitchHelixCredentials,
        user_id: &str,
    ) -> Result<Vec<HelixFollowedChannel>, NetError> {
        let path = format!(
            "/channels/followed?user_id={}&first=100",
            urlencoding::encode(user_id)
        );
        let env: DataEnvelope<HelixFollowedChannel> =
            self.request_json(Method::GET, &path, creds, None).await?;
        Ok(env.data)
    }

    pub async fn get_channel_follower(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        user_id: &str,
    ) -> Result<Option<HelixFollowRelation>, NetError> {
        let path = format!(
            "/channels/followers?broadcaster_id={}&user_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(user_id)
        );
        let env: DataEnvelope<HelixFollowRelation> =
            self.request_json(Method::GET, &path, creds, None).await?;
        Ok(env.data.into_iter().next())
    }

    pub async fn get_channel_followers_total(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<u64, NetError> {
        let path = format!(
            "/channels/followers?broadcaster_id={}&first=1",
            urlencoding::encode(broadcaster_id)
        );
        let env: DataEnvelope<HelixFollowRelation> =
            self.request_json(Method::GET, &path, creds, None).await?;
        Ok(env.total.unwrap_or(env.data.len() as u64))
    }

    pub async fn check_user_subscription(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        user_id: &str,
    ) -> Result<Option<(String, bool)>, NetError> {
        #[derive(Deserialize)]
        struct SubEntry {
            tier: String,
            #[serde(default)]
            is_gift: bool,
        }
        let broadcaster_path = format!(
            "/subscriptions?broadcaster_id={}&user_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(user_id)
        );
        match self
            .request_json::<DataEnvelope<SubEntry>>(Method::GET, &broadcaster_path, creds, None)
            .await
        {
            Ok(env) => return Ok(env.data.into_iter().next().map(|s| (s.tier, s.is_gift))),
            Err(NetError::HttpStatus { status: 404, .. }) => return Ok(None),
            Err(NetError::HttpStatus {
                status: 401 | 403, ..
            })
            | Err(NetError::AuthRequired(_))
                if broadcaster_id != creds.user_id => {}
            Err(err) => return Err(err),
        }

        let user_path = format!(
            "/subscriptions/user?broadcaster_id={}&user_id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(user_id)
        );
        match self
            .request_json::<DataEnvelope<SubEntry>>(Method::GET, &user_path, creds, None)
            .await
        {
            Ok(env) => Ok(env.data.into_iter().next().map(|s| (s.tier, s.is_gift))),
            Err(NetError::HttpStatus { status: 404, .. }) => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub async fn get_user_card_info(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        target_login: &str,
    ) -> Result<HelixUserCardInfo, NetError> {
        let user = self
            .get_users_by_login(creds, &[target_login.to_lowercase()])
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| NetError::NotFound(format!("user '{target_login}' not found")))?;

        let (follow_res, sub_res, color_res) = tokio::join!(
            self.get_channel_follower(creds, broadcaster_id, &user.id),
            self.check_user_subscription(creds, broadcaster_id, &user.id),
            self.get_chat_color(creds, &user.id),
        );
        let followed_at = follow_res.ok().flatten().map(|f| f.followed_at);
        let (subscription_tier, is_gift_sub) = match sub_res.ok().flatten() {
            Some((tier, is_gift)) => (Some(tier), is_gift),
            None => (None, false),
        };
        let chat_color = color_res.ok().flatten();

        Ok(HelixUserCardInfo {
            user,
            followed_at,
            subscription_tier,
            is_gift_sub,
            chat_color,
        })
    }

    // ---- Polls, Predictions, Custom Rewards, EventSub ----

    pub async fn get_polls(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<Vec<HelixPoll>, NetError> {
        let path = format!(
            "/polls?broadcaster_id={}&first=20",
            urlencoding::encode(broadcaster_id)
        );
        let env: DataEnvelope<HelixPoll> =
            self.request_json(Method::GET, &path, creds, None).await?;
        Ok(env.data)
    }

    pub async fn create_poll(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        title: &str,
        choices: &[String],
        duration_secs: u32,
    ) -> Result<HelixPoll, NetError> {
        let choice_objs: Vec<serde_json::Value> = choices
            .iter()
            .map(|c| serde_json::json!({ "title": c }))
            .collect();
        let body = serde_json::json!({
            "broadcaster_id": broadcaster_id,
            "title": title,
            "choices": choice_objs,
            "duration": duration_secs.clamp(15, 1800),
        });
        let env: DataEnvelope<HelixPoll> = self
            .request_json(Method::POST, "/polls", creds, Some(&body))
            .await?;
        env.data
            .into_iter()
            .next()
            .ok_or_else(|| NetError::Protocol("empty poll response".to_string()))
    }

    pub async fn end_poll(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        poll_id: &str,
        status: &str,
    ) -> Result<HelixPoll, NetError> {
        let body = serde_json::json!({
            "broadcaster_id": broadcaster_id,
            "id": poll_id,
            "status": status,
        });
        let env: DataEnvelope<HelixPoll> = self
            .request_json(Method::PATCH, "/polls", creds, Some(&body))
            .await?;
        env.data
            .into_iter()
            .next()
            .ok_or_else(|| NetError::Protocol("empty end poll response".to_string()))
    }

    pub async fn get_predictions(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<Vec<HelixPrediction>, NetError> {
        let path = format!(
            "/predictions?broadcaster_id={}&first=20",
            urlencoding::encode(broadcaster_id)
        );
        let env: DataEnvelope<HelixPrediction> =
            self.request_json(Method::GET, &path, creds, None).await?;
        Ok(env.data)
    }

    pub async fn create_prediction(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        title: &str,
        outcomes: &[String],
        prediction_window_secs: u32,
    ) -> Result<HelixPrediction, NetError> {
        let outcome_objs: Vec<serde_json::Value> = outcomes
            .iter()
            .map(|o| serde_json::json!({ "title": o }))
            .collect();
        let body = serde_json::json!({
            "broadcaster_id": broadcaster_id,
            "title": title,
            "outcomes": outcome_objs,
            "prediction_window": prediction_window_secs.clamp(30, 1800),
        });
        let env: DataEnvelope<HelixPrediction> = self
            .request_json(Method::POST, "/predictions", creds, Some(&body))
            .await?;
        env.data
            .into_iter()
            .next()
            .ok_or_else(|| NetError::Protocol("empty prediction response".to_string()))
    }

    pub async fn end_prediction(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        prediction_id: &str,
        status: &str,
        winning_outcome_id: Option<&str>,
    ) -> Result<HelixPrediction, NetError> {
        let mut body = serde_json::json!({
            "broadcaster_id": broadcaster_id,
            "id": prediction_id,
            "status": status,
        });
        if let Some(winner) = winning_outcome_id {
            body["winning_outcome_id"] = serde_json::json!(winner);
        }
        let env: DataEnvelope<HelixPrediction> = self
            .request_json(Method::PATCH, "/predictions", creds, Some(&body))
            .await?;
        env.data
            .into_iter()
            .next()
            .ok_or_else(|| NetError::Protocol("empty end prediction response".to_string()))
    }

    pub async fn get_custom_rewards(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
    ) -> Result<Vec<HelixCustomReward>, NetError> {
        let path = format!(
            "/channel_points/custom_rewards?broadcaster_id={}",
            urlencoding::encode(broadcaster_id)
        );
        let env: DataEnvelope<HelixCustomReward> =
            self.request_json(Method::GET, &path, creds, None).await?;
        Ok(env.data)
    }

    pub async fn update_custom_reward(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        reward_id: &str,
        is_paused: Option<bool>,
        is_enabled: Option<bool>,
    ) -> Result<HelixCustomReward, NetError> {
        let path = format!(
            "/channel_points/custom_rewards?broadcaster_id={}&id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(reward_id)
        );
        let mut body = serde_json::Map::new();
        if let Some(p) = is_paused {
            body.insert("is_paused".to_string(), serde_json::json!(p));
        }
        if let Some(e) = is_enabled {
            body.insert("is_enabled".to_string(), serde_json::json!(e));
        }
        let env: DataEnvelope<HelixCustomReward> = self
            .request_json(
                Method::PATCH,
                &path,
                creds,
                Some(&serde_json::Value::Object(body)),
            )
            .await?;
        env.data
            .into_iter()
            .next()
            .ok_or_else(|| NetError::Protocol("empty custom reward response".to_string()))
    }

    pub async fn get_reward_redemptions(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        reward_id: &str,
        status: &str,
    ) -> Result<Vec<HelixRewardRedemption>, NetError> {
        let path = format!(
            "/channel_points/custom_rewards/redemptions?broadcaster_id={}&reward_id={}&status={}&first=50",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(reward_id),
            urlencoding::encode(status),
        );
        let env: DataEnvelope<HelixRewardRedemption> =
            self.request_json(Method::GET, &path, creds, None).await?;
        Ok(env.data)
    }

    pub async fn update_redemption_status(
        &self,
        creds: &TwitchHelixCredentials,
        broadcaster_id: &str,
        reward_id: &str,
        redemption_id: &str,
        status: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/channel_points/custom_rewards/redemptions?broadcaster_id={}&reward_id={}&id={}",
            urlencoding::encode(broadcaster_id),
            urlencoding::encode(reward_id),
            urlencoding::encode(redemption_id),
        );
        let body = serde_json::json!({ "status": status });
        self.request_empty(Method::PATCH, &path, creds, Some(&body))
            .await
    }

    pub async fn create_eventsub_subscription(
        &self,
        creds: &TwitchHelixCredentials,
        sub_type: &str,
        version: &str,
        condition: serde_json::Value,
        session_id: &str,
    ) -> Result<HelixEventSubSubscription, NetError> {
        let body = serde_json::json!({
            "type": sub_type,
            "version": version,
            "condition": condition,
            "transport": {
                "method": "websocket",
                "session_id": session_id,
            }
        });
        let env: DataEnvelope<HelixEventSubSubscription> = self
            .request_json(Method::POST, "/eventsub/subscriptions", creds, Some(&body))
            .await?;
        env.data
            .into_iter()
            .next()
            .ok_or_else(|| NetError::Protocol("empty EventSub subscription response".to_string()))
    }

    pub async fn delete_eventsub_subscription(
        &self,
        creds: &TwitchHelixCredentials,
        subscription_id: &str,
    ) -> Result<(), NetError> {
        let path = format!(
            "/eventsub/subscriptions?id={}",
            urlencoding::encode(subscription_id)
        );
        self.request_empty(Method::DELETE, &path, creds, None).await
    }
}

/// Parses a Helix `GET /chat/pins` JSON envelope into an optional `PinnedChatMessage`.
pub fn parse_helix_pinned_chat_response(val: &serde_json::Value) -> Option<PinnedChatMessage> {
    let pin = val.get("data")?.as_array()?.first()?;
    let msg_id = pin
        .get("message_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let raw_text = pin
        .pointer("/message/text")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let text = sanitize_display_text(raw_text).trim().to_string();
    if text.is_empty() {
        return None;
    }
    let raw_author = pin
        .get("sender_user_name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            pin.get("sender_user_login")
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("");
    let author_name = sanitize_display_text(raw_author).trim().to_string();
    let pinned_at = pin
        .get("starts_at")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let expires_at = pin
        .get("ends_at")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Some(PinnedChatMessage {
        id: if msg_id.is_empty() {
            text.clone()
        } else {
            msg_id.to_string()
        },
        message_id: msg_id.to_string(),
        author_name,
        text,
        pinned_at,
        expires_at,
    })
}
