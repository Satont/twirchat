use std::collections::HashSet;
use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;

use crate::model::{
    ChannelChatters, ChatterGroup, ChatterRole, ChatterUser, ChattersSource, Platform,
};
use crate::net::error::NetError;
use crate::net::http::shared_no_redirect_http_client;
use crate::platforms::kick::KickChannelResolver;

pub const DEFAULT_KICK_ACTIVE_CHATTERS_URL: &str = "https://web.kick.com/api/v1/channels";
const KICK_CHATTERS_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_KICK_CHATTERS_BODY_BYTES: usize = 4 * 1024 * 1024;
const KICK_BROWSER_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36";

#[derive(Debug, Deserialize)]
struct KickActiveChattersResponse {
    data: Option<KickActiveChattersData>,
}

#[derive(Debug, Deserialize)]
struct KickActiveChattersData {
    #[serde(default)]
    moderators: Option<Vec<KickRawChatter>>,
    #[serde(default)]
    vips: Option<Vec<KickRawChatter>>,
    #[serde(default)]
    ogs: Option<Vec<KickRawChatter>>,
    #[serde(default)]
    bots: Option<Vec<KickRawChatter>>,
    #[serde(default)]
    chatters: Option<Vec<KickRawChatter>>,
}

#[derive(Debug, Deserialize)]
struct KickRawChatter {
    #[serde(default)]
    slug: Option<String>,
    #[serde(default)]
    username: Option<String>,
    #[serde(default, alias = "profilePicture")]
    profile_picture: Option<String>,
}

/// Resolves a Kick channel slug to its broadcaster ID and fetches active chatters from Kick's
/// `GET https://web.kick.com/api/v1/channels/{broadcasterId}/chat/active-chatters` endpoint.
pub async fn fetch_kick_chatters(
    resolver: &KickChannelResolver,
    channel_slug: &str,
    active_chatters_url: Option<&str>,
) -> Result<ChannelChatters, NetError> {
    let slug = Platform::Kick.normalize_channel_id(channel_slug);
    if slug.is_empty() {
        return Err(NetError::InvalidArgument(
            "Kick channel slug cannot be empty".to_string(),
        ));
    }

    let resolved = resolver.resolve(&slug).await?;
    if resolved.broadcaster_user_id == 0 {
        return Err(NetError::Protocol(
            "Kick channel lookup returned no broadcaster ID".to_string(),
        ));
    }

    let http = shared_no_redirect_http_client();
    let base_url = active_chatters_url.unwrap_or(DEFAULT_KICK_ACTIVE_CHATTERS_URL);
    fetch_kick_active_chatters_by_id(&http, base_url, &slug, resolved.broadcaster_user_id).await
}

/// Fetches active chatters for a known Kick `broadcaster_user_id`.
pub async fn fetch_kick_active_chatters_by_id(
    http: &Client,
    base_url: &str,
    channel_slug: &str,
    broadcaster_user_id: u64,
) -> Result<ChannelChatters, NetError> {
    let slug = Platform::Kick.normalize_channel_id(channel_slug);
    if slug.is_empty() {
        return Err(NetError::InvalidArgument(
            "Kick channel slug cannot be empty".to_string(),
        ));
    }

    let endpoint = format!(
        "{}/{}/chat/active-chatters",
        base_url.trim_end_matches('/'),
        broadcaster_user_id
    );
    let mut resp = http
        .get(&endpoint)
        .timeout(KICK_CHATTERS_TIMEOUT)
        .header("User-Agent", KICK_BROWSER_USER_AGENT)
        .header("Accept", "application/json")
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Origin", "https://kick.com")
        .header("Referer", format!("https://kick.com/{slug}"))
        .send()
        .await?;

    let status = resp.status();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if body.len().saturating_add(chunk.len()) > MAX_KICK_CHATTERS_BODY_BYTES {
            return Err(NetError::Protocol(
                "Kick chatters response exceeded 4 MiB limit".to_string(),
            ));
        }
        body.extend_from_slice(&chunk);
    }

    if !status.is_success() {
        return Err(NetError::HttpStatus {
            status: status.as_u16(),
            body: format!("Kick chatters returned HTTP {}", status.as_u16()),
        });
    }

    let first_non_ws = body.iter().copied().find(|b| !b.is_ascii_whitespace());
    if content_type.contains("text/html") || first_non_ws == Some(b'<') {
        return Err(NetError::Protocol(
            "Kick chatters upstream returned an HTML challenge page".to_string(),
        ));
    }

    parse_kick_active_chatters(&slug, broadcaster_user_id, &body)
}

/// Parses and normalizes Kick's `active-chatters` JSON payload into role-grouped chatters.
pub fn parse_kick_active_chatters(
    channel_slug: &str,
    broadcaster_user_id: u64,
    body: &[u8],
) -> Result<ChannelChatters, NetError> {
    let parsed: KickActiveChattersResponse = serde_json::from_slice(body)?;
    let Some(data) = parsed.data else {
        return Err(NetError::Protocol(
            "Kick chatters response is missing data object".to_string(),
        ));
    };

    let buckets: [(ChatterRole, Option<Vec<KickRawChatter>>); 5] = [
        (ChatterRole::Moderator, data.moderators),
        (ChatterRole::Vip, data.vips),
        (ChatterRole::Og, data.ogs),
        (ChatterRole::Bot, data.bots),
        (ChatterRole::Chatter, data.chatters),
    ];

    let mut seen: HashSet<String> = HashSet::new();
    let mut groups: Vec<ChatterGroup> = Vec::with_capacity(buckets.len());

    for (role, raw_users) in buckets {
        let mut users = Vec::new();
        for raw in raw_users.unwrap_or_default() {
            let slug = raw.slug.as_deref().map(str::trim).filter(|s| !s.is_empty());
            let name = raw
                .username
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());

            let Some(identity) = slug.or(name) else {
                continue;
            };
            let dedup_key = identity.to_ascii_lowercase();
            if !seen.insert(dedup_key) {
                continue;
            }
            let display_name = name.unwrap_or(identity).to_string();
            let username = identity.to_string();
            let avatar_url = raw
                .profile_picture
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            users.push(ChatterUser {
                user_id: None,
                username,
                display_name,
                avatar_url,
            });
        }
        groups.push(ChatterGroup { role, users });
    }

    Ok(ChannelChatters {
        platform: Platform::Kick,
        channel_id: Some(broadcaster_user_id.to_string()),
        channel_slug: channel_slug.to_string(),
        total: seen.len(),
        groups,
        source: ChattersSource::Official,
        error: None,
    })
}
