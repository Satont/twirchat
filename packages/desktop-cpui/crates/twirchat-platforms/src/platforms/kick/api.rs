use reqwest::Client;
use serde::{Deserialize, Serialize};

use crate::net::auth::KickAuth;
use crate::net::error::NetError;
use crate::net::http::{build_http_client, now_unix_secs};
use crate::store::AccountStore;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KickSendReceipt {
    pub channel_id: String,
    pub message_id: Option<String>,
}

#[derive(Debug, Serialize)]
struct KickSendBody<'a> {
    broadcaster_user_id: u64,
    content: &'a str,
    #[serde(rename = "type")]
    msg_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    reply_to_message_id: Option<&'a str>,
}

#[derive(Debug, Deserialize)]
struct KickSendAck {
    data: KickSendAckData,
}

#[derive(Debug, Deserialize)]
struct KickSendAckData {
    #[serde(default)]
    is_sent: Option<bool>,
    #[serde(default)]
    message_id: Option<String>,
}

#[derive(Clone)]
pub struct KickApiClient {
    public_api_url: String,
    http: Client,
    accounts: AccountStore,
    auth: Option<KickAuth>,
}

impl KickApiClient {
    pub fn new(
        public_api_url: String,
        accounts: AccountStore,
        auth: Option<KickAuth>,
    ) -> Result<Self, NetError> {
        Ok(Self {
            public_api_url: public_api_url.trim_end_matches('/').to_string(),
            http: build_http_client()?,
            accounts,
            auth,
        })
    }

    async fn resolve_token(
        &self,
        account_id: &str,
        force_refresh: bool,
    ) -> Result<String, NetError> {
        let tokens = self.accounts.get_tokens(account_id)?.ok_or_else(|| {
            NetError::AuthRequired(format!("no stored Kick tokens for {account_id}"))
        })?;
        let expiring_soon = tokens
            .expires_at
            .is_some_and(|exp| exp <= now_unix_secs() + 300);

        if (force_refresh || expiring_soon)
            && let Some(auth) = &self.auth
        {
            match auth.refresh_token(account_id).await {
                Ok(fresh) => return Ok(fresh),
                Err(err) if force_refresh => return Err(err),
                Err(_) => {}
            }
        }
        Ok(tokens.access_token)
    }

    /// Sends a Kick chat message (`POST {kick_public_api_url}/chat`) with automatic 401 refresh retry.
    pub async fn send_message(
        &self,
        account_id: &str,
        broadcaster_user_id: u64,
        content: &str,
        reply_to_message_id: Option<&str>,
    ) -> Result<KickSendReceipt, NetError> {
        if content.trim().is_empty() {
            return Err(NetError::InvalidArgument(
                "Kick message cannot be empty".to_string(),
            ));
        }
        let body = KickSendBody {
            broadcaster_user_id,
            content,
            msg_type: "user",
            reply_to_message_id: reply_to_message_id.filter(|s| !s.is_empty()),
        };
        let url = format!("{}/chat", self.public_api_url);

        let mut token = self.resolve_token(account_id, false).await?;
        let mut resp = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {token}"))
            .json(&body)
            .send()
            .await?;

        if resp.status().as_u16() == 401 && self.auth.is_some() {
            token = self.resolve_token(account_id, true).await?;
            resp = self
                .http
                .post(&url)
                .header("Authorization", format!("Bearer {token}"))
                .json(&body)
                .send()
                .await?;
        }

        let status = resp.status();
        let text = resp.text().await?;
        if status.as_u16() == 401 {
            return Err(NetError::AuthRequired(
                "Kick credentials were rejected".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: text,
            });
        }
        let ack: KickSendAck = serde_json::from_str(&text)?;
        if ack.data.is_sent == Some(false) {
            return Err(NetError::Protocol(
                "Kick reported that the message was not sent".to_string(),
            ));
        }
        if ack.data.is_sent != Some(true) && ack.data.message_id.is_none() {
            return Err(NetError::Protocol(
                "Kick send delivery was not confirmed".to_string(),
            ));
        }
        Ok(KickSendReceipt {
            channel_id: broadcaster_user_id.to_string(),
            message_id: ack.data.message_id,
        })
    }

    /// Deletes a Kick chat message (`DELETE {kick_public_api_url}/chat/{id}`).
    pub async fn delete_message(&self, account_id: &str, message_id: &str) -> Result<(), NetError> {
        let url = format!(
            "{}/chat/{}",
            self.public_api_url,
            urlencoding::encode(message_id)
        );
        self.authed_request(account_id, reqwest::Method::DELETE, &url, None)
            .await
    }

    /// Bans or times out a user (`POST {kick_public_api_url}/moderation/bans`).
    /// `duration_minutes`: `None` for permanent ban, `Some(1..=10080)` for timeout.
    pub async fn ban_or_timeout_user(
        &self,
        account_id: &str,
        broadcaster_user_id: u64,
        target_user_id: u64,
        duration_minutes: Option<u32>,
        reason: Option<&str>,
    ) -> Result<(), NetError> {
        let mut body = serde_json::json!({
            "broadcaster_user_id": broadcaster_user_id,
            "user_id": target_user_id,
        });
        if let Some(mins) = duration_minutes {
            body["duration"] = serde_json::json!(mins.clamp(1, 10_080));
        }
        if let Some(r) = reason.filter(|s| !s.is_empty()) {
            body["reason"] = serde_json::json!(r);
        }
        let url = format!("{}/moderation/bans", self.public_api_url);
        self.authed_request(account_id, reqwest::Method::POST, &url, Some(&body))
            .await
    }

    /// Unbans or untimes out a user (`DELETE {kick_public_api_url}/moderation/bans`).
    pub async fn unban_user(
        &self,
        account_id: &str,
        broadcaster_user_id: u64,
        target_user_id: u64,
    ) -> Result<(), NetError> {
        let body = serde_json::json!({
            "broadcaster_user_id": broadcaster_user_id,
            "user_id": target_user_id,
        });
        let url = format!("{}/moderation/bans", self.public_api_url);
        self.authed_request(account_id, reqwest::Method::DELETE, &url, Some(&body))
            .await
    }

    async fn authed_request(
        &self,
        account_id: &str,
        method: reqwest::Method,
        url: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<(), NetError> {
        let mut token = self.resolve_token(account_id, false).await?;
        let mut req = self
            .http
            .request(method.clone(), url)
            .header("Authorization", format!("Bearer {token}"));
        if let Some(b) = body {
            req = req.json(b);
        }
        let mut resp = req.send().await?;

        if resp.status().as_u16() == 401 && self.auth.is_some() {
            token = self.resolve_token(account_id, true).await?;
            let mut retry = self
                .http
                .request(method, url)
                .header("Authorization", format!("Bearer {token}"));
            if let Some(b) = body {
                retry = retry.json(b);
            }
            resp = retry.send().await?;
        }

        let status = resp.status();
        if status.as_u16() == 401 {
            return Err(NetError::AuthRequired(
                "Kick credentials were rejected".to_string(),
            ));
        }
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }
        Ok(())
    }
}
