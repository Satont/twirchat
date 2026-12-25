use reqwest::Client;
use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::model::{Platform, StreamStatus};
use crate::net::backend_ws::BackendClient;
use crate::net::error::NetError;
use crate::net::http::build_http_client;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KickSubscriberBadge {
    pub months: u32,
    pub image_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KickResolvedChannel {
    pub slug: String,
    pub chatroom_id: u64,
    pub broadcaster_user_id: u64,
    pub avatar_url: Option<String>,
    pub subscriber_badges: Vec<KickSubscriberBadge>,
    pub stream_status: Option<StreamStatus>,
}

#[derive(Debug, Deserialize)]
struct KickV2ChannelResponse {
    #[serde(default)]
    user_id: Option<u64>,
    #[serde(default)]
    chatroom: Option<KickV2Chatroom>,
    #[serde(default)]
    user: Option<KickV2User>,
    #[serde(default)]
    subscriber_badges: Vec<KickV2SubBadge>,
    #[serde(default)]
    livestream: Option<KickV2Livestream>,
}

#[derive(Debug, Deserialize)]
struct KickV2Chatroom {
    id: u64,
}

#[derive(Debug, Deserialize)]
struct KickV2User {
    #[serde(default)]
    profile_pic: Option<String>,
}

#[derive(Debug, Deserialize)]
struct KickV2SubBadge {
    months: u32,
    badge_image: KickV2BadgeImage,
}

#[derive(Debug, Deserialize)]
struct KickV2BadgeImage {
    src: String,
}

#[derive(Debug, Deserialize)]
struct KickV2Livestream {
    #[serde(default)]
    is_live: bool,
    #[serde(default)]
    session_title: String,
    #[serde(default)]
    viewer_count: Option<u64>,
    #[serde(default)]
    categories: Vec<KickV2Category>,
}

#[derive(Debug, Deserialize)]
struct KickV2Category {
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    name: String,
}

#[derive(Clone)]
pub struct KickChannelResolver {
    kick_api_url: String,
    backend: Option<BackendClient>,
    http: Client,
}

impl KickChannelResolver {
    pub fn new(kick_api_url: String, backend: Option<BackendClient>) -> Result<Self, NetError> {
        Ok(Self {
            kick_api_url: kick_api_url.trim_end_matches('/').to_string(),
            backend,
            http: build_http_client()?,
        })
    }

    /// Resolves a Kick channel slug to `chatroom_id`, `broadcaster_user_id`, `avatar_url`,
    /// `subscriber_badges`, and optional live `StreamStatus`.
    /// Tries direct `GET {kick_api_url}/api/v2/channels/{slug}` first and falls back to
    /// backend `GET /api/kick/chatroom?slug={slug}` when unavailable.
    pub async fn resolve(&self, raw_slug: &str) -> Result<KickResolvedChannel, NetError> {
        let slug = Platform::Kick.normalize_channel_id(raw_slug);
        if slug.is_empty() {
            return Err(NetError::InvalidArgument(
                "Kick channel slug cannot be empty".to_string(),
            ));
        }

        match self.fetch_v2_direct(&slug).await {
            Ok(resolved) => Ok(resolved),
            Err(direct_err) => {
                if let Some(backend) = &self.backend {
                    debug!(slug = %slug, error = %direct_err, "direct Kick v2 lookup failed; trying backend fallback");
                    let info = backend.fetch_kick_chatroom(&slug).await?;
                    Ok(KickResolvedChannel {
                        slug,
                        chatroom_id: info.chatroom_id,
                        broadcaster_user_id: info.broadcaster_user_id,
                        avatar_url: info.avatar_url,
                        subscriber_badges: Vec::new(),
                        stream_status: None,
                    })
                } else {
                    Err(direct_err)
                }
            }
        }
    }

    pub async fn fetch_v2_direct(&self, slug: &str) -> Result<KickResolvedChannel, NetError> {
        let url = format!(
            "{}/api/v2/channels/{}",
            self.kick_api_url,
            urlencoding::encode(slug)
        );
        let resp = self
            .http
            .get(&url)
            .header("Accept", "application/json")
            .header(
                "User-Agent",
                "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36",
            )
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
        let parsed: KickV2ChannelResponse = serde_json::from_str(&body)?;
        let chatroom_id = parsed
            .chatroom
            .map(|c| c.id)
            .ok_or_else(|| NetError::Protocol("Kick v2 channel missing chatroom.id".to_string()))?;
        let broadcaster_user_id = parsed
            .user_id
            .ok_or_else(|| NetError::Protocol("Kick v2 channel missing user_id".to_string()))?;
        let avatar_url = parsed
            .user
            .and_then(|u| u.profile_pic)
            .filter(|s| !s.is_empty());
        let mut subscriber_badges: Vec<KickSubscriberBadge> = parsed
            .subscriber_badges
            .into_iter()
            .filter(|b| !b.badge_image.src.is_empty())
            .map(|b| KickSubscriberBadge {
                months: b.months,
                image_url: b.badge_image.src,
            })
            .collect();
        subscriber_badges.sort_by_key(|b| b.months);

        let stream_status = Some(match parsed.livestream {
            Some(ls) => {
                let first_cat = ls.categories.into_iter().next();
                StreamStatus {
                    platform: Platform::Kick,
                    channel_id: slug.to_string(),
                    is_live: ls.is_live,
                    title: ls.session_title,
                    category_id: first_cat
                        .as_ref()
                        .and_then(|c| c.id)
                        .map(|id| id.to_string()),
                    category_name: first_cat.map(|c| c.name).filter(|n| !n.is_empty()),
                    viewer_count: ls.viewer_count,
                }
            }
            None => StreamStatus {
                platform: Platform::Kick,
                channel_id: slug.to_string(),
                is_live: false,
                title: String::new(),
                category_id: None,
                category_name: None,
                viewer_count: None,
            },
        });

        Ok(KickResolvedChannel {
            slug: slug.to_string(),
            chatroom_id,
            broadcaster_user_id,
            avatar_url,
            subscriber_badges,
            stream_status,
        })
    }
}
