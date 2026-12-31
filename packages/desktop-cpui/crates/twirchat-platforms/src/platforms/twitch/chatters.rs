use std::collections::{HashMap, HashSet};
use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;

use crate::model::{
    ChannelChatters, ChatterGroup, ChatterRole, ChatterUser, ChattersSource, Platform,
    is_valid_twitch_login,
};
use crate::net::error::NetError;
use crate::net::http::shared_no_redirect_http_client;
use crate::platforms::twitch::{HelixChatter, TwitchHelixClient, TwitchHelixCredentials};

pub const DEFAULT_COMMUNITY_TWITCH_CHATTERS_URL: &str = "https://api.tackling.cc/twitch/Chatters";
const COMMUNITY_VIEWER_LIMIT: usize = 1000;
const COMMUNITY_RESPONSE_LIMIT: usize = 1024 * 1024;
const COMMUNITY_TIMEOUT: Duration = Duration::from_secs(5);
const ROLE_LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_HELIX_CHATTER_PAGES: usize = 50;
const MAX_AVATAR_LOOKUP_IDS: usize = 1000;

#[derive(Debug, Deserialize)]
struct CommunityChattersResponse {
    #[serde(default)]
    broadcasters: Option<Vec<String>>,
    #[serde(default)]
    staff: Option<Vec<String>>,
    #[serde(default)]
    moderators: Option<Vec<String>>,
    #[serde(default)]
    vips: Option<Vec<String>>,
    #[serde(default)]
    chatbots: Option<Vec<String>>,
    #[serde(default)]
    viewers: Option<Vec<String>>,
}

/// Fetches Twitch chatters for `channel_login`.
///
/// Uses official Helix `/chat/chatters` (with pagination, avatars, and broadcaster/mod/VIP roles)
/// when `creds` are provided and authorized (`moderator:read:chatters`). Falls back to the public
/// community endpoint (`api.tackling.cc/twitch/Chatters`) when unauthenticated, missing the scope,
/// or rejected with HTTP 401/403.
pub async fn fetch_twitch_chatters(
    helix: &TwitchHelixClient,
    channel_login: &str,
    creds: Option<&TwitchHelixCredentials>,
    account_scopes: &[String],
    community_url: Option<&str>,
) -> Result<ChannelChatters, NetError> {
    let login = Platform::Twitch.normalize_channel_id(channel_login);
    if !is_valid_twitch_login(&login) {
        return Err(NetError::NotFound(format!(
            "Invalid Twitch channel login '{channel_login}'"
        )));
    }

    let has_chatter_scope = account_scopes.is_empty()
        || account_scopes
            .iter()
            .any(|s| s == "moderator:read:chatters");
    if let Some(creds) = creds
        && has_chatter_scope
        && let Some(helix_result) =
            try_fetch_helix_chatters(helix, creds, account_scopes, &login).await?
    {
        return Ok(helix_result);
    }

    let http = shared_no_redirect_http_client();
    let endpoint = community_url.unwrap_or(DEFAULT_COMMUNITY_TWITCH_CHATTERS_URL);
    fetch_community_twitch_chatters(&http, endpoint, &login).await
}

async fn try_fetch_helix_chatters(
    helix: &TwitchHelixClient,
    creds: &TwitchHelixCredentials,
    account_scopes: &[String],
    login: &str,
) -> Result<Option<ChannelChatters>, NetError> {
    let broadcaster_id = match helix.resolve_user_id(creds, login).await {
        Ok(id) => id,
        Err(NetError::AuthRequired(_))
        | Err(NetError::HttpStatus {
            status: 401 | 403, ..
        }) => return Ok(None),
        Err(err) => return Err(err),
    };

    let mut ordered_chatters: Vec<HelixChatter> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut seen_cursors: HashSet<String> = HashSet::new();
    let mut cursor: Option<String> = None;

    for _ in 0..MAX_HELIX_CHATTER_PAGES {
        let page = match helix
            .get_chatters(creds, &broadcaster_id, cursor.as_deref())
            .await
        {
            Ok(page) => page,
            Err(NetError::AuthRequired(_))
            | Err(NetError::HttpStatus {
                status: 401 | 403, ..
            }) => return Ok(None),
            Err(err) => return Err(err),
        };

        for chatter in page.chatters {
            if seen_ids.insert(chatter.user_id.clone()) {
                ordered_chatters.push(chatter);
            }
        }

        let Some(next_cursor) = page.cursor.filter(|c| !c.is_empty()) else {
            break;
        };
        if !seen_cursors.insert(next_cursor.clone()) {
            return Err(NetError::Protocol(
                "Twitch chatters response repeated a pagination cursor".to_string(),
            ));
        }
        cursor = Some(next_cursor);
    }

    let is_owner = creds.user_id == broadcaster_id;
    let can_read_mods = is_owner
        && (account_scopes.is_empty()
            || account_scopes
                .iter()
                .any(|s| s == "moderation:read" || s == "channel:manage:moderators"));
    let can_read_vips = is_owner
        && (account_scopes.is_empty()
            || account_scopes
                .iter()
                .any(|s| s == "channel:read:vips" || s == "channel:manage:vips"));

    let avatar_ids: Vec<String> = ordered_chatters
        .iter()
        .take(MAX_AVATAR_LOOKUP_IDS)
        .map(|c| c.user_id.clone())
        .collect();

    let (avatars_res, mods_res, vips_res) = tokio::join!(
        async {
            if avatar_ids.is_empty() {
                Ok(Vec::new())
            } else {
                helix.get_users_by_id(creds, &avatar_ids).await
            }
        },
        async {
            if can_read_mods {
                tokio::time::timeout(
                    ROLE_LOOKUP_TIMEOUT,
                    helix.get_moderators(creds, &broadcaster_id),
                )
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default()
            } else {
                Vec::new()
            }
        },
        async {
            if can_read_vips {
                tokio::time::timeout(ROLE_LOOKUP_TIMEOUT, helix.get_vips(creds, &broadcaster_id))
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .unwrap_or_default()
            } else {
                Vec::new()
            }
        },
    );

    let avatar_map: HashMap<String, String> = avatars_res
        .unwrap_or_default()
        .into_iter()
        .filter(|u| !u.profile_image_url.is_empty())
        .map(|u| (u.id, u.profile_image_url))
        .collect();
    let mod_ids: HashSet<String> = mods_res.into_iter().map(|u| u.user_id).collect();
    let vip_ids: HashSet<String> = vips_res.into_iter().map(|u| u.user_id).collect();

    let mut broadcaster_users = Vec::new();
    let mut moderator_users = Vec::new();
    let mut vip_users = Vec::new();
    let mut chatter_users = Vec::new();

    for c in ordered_chatters {
        let avatar_url = avatar_map.get(&c.user_id).cloned();
        let role = if c.user_id == broadcaster_id {
            ChatterRole::Broadcaster
        } else if mod_ids.contains(&c.user_id) {
            ChatterRole::Moderator
        } else if vip_ids.contains(&c.user_id) {
            ChatterRole::Vip
        } else {
            ChatterRole::Chatter
        };
        let user = ChatterUser {
            user_id: Some(c.user_id),
            username: c.user_login,
            display_name: c.user_name,
            avatar_url,
        };
        match role {
            ChatterRole::Broadcaster => broadcaster_users.push(user),
            ChatterRole::Moderator => moderator_users.push(user),
            ChatterRole::Vip => vip_users.push(user),
            _ => chatter_users.push(user),
        }
    }

    let total =
        broadcaster_users.len() + moderator_users.len() + vip_users.len() + chatter_users.len();
    let groups = vec![
        ChatterGroup {
            role: ChatterRole::Broadcaster,
            users: broadcaster_users,
        },
        ChatterGroup {
            role: ChatterRole::Moderator,
            users: moderator_users,
        },
        ChatterGroup {
            role: ChatterRole::Vip,
            users: vip_users,
        },
        ChatterGroup {
            role: ChatterRole::Bot,
            users: Vec::new(),
        },
        ChatterGroup {
            role: ChatterRole::Chatter,
            users: chatter_users,
        },
    ];

    Ok(Some(ChannelChatters {
        platform: Platform::Twitch,
        channel_id: Some(login.to_string()),
        channel_slug: login.to_string(),
        total,
        groups,
        source: ChattersSource::Official,
        error: None,
    }))
}

/// Fetches Twitch chatters anonymously from the community endpoint (`api.tackling.cc`).
pub async fn fetch_community_twitch_chatters(
    http: &Client,
    base_url: &str,
    channel_login: &str,
) -> Result<ChannelChatters, NetError> {
    let login = Platform::Twitch.normalize_channel_id(channel_login);
    if !is_valid_twitch_login(&login) {
        return Err(NetError::NotFound(format!(
            "Invalid Twitch channel login '{channel_login}'"
        )));
    }

    let url = format!(
        "{}?login={}&limit={}",
        base_url.trim_end_matches('?'),
        urlencoding::encode(&login),
        COMMUNITY_VIEWER_LIMIT
    );
    let mut resp = http
        .get(&url)
        .timeout(COMMUNITY_TIMEOUT)
        .header("Accept", "application/json")
        .send()
        .await?;

    let status = resp.status();
    if !status.is_success() {
        return Err(NetError::HttpStatus {
            status: status.as_u16(),
            body: format!(
                "Community chatters request failed: HTTP {}",
                status.as_u16()
            ),
        });
    }

    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if body.len().saturating_add(chunk.len()) > COMMUNITY_RESPONSE_LIMIT {
            return Err(NetError::Protocol(
                "Community chatters response exceeded 1 MiB limit".to_string(),
            ));
        }
        body.extend_from_slice(&chunk);
    }

    if body.is_empty() {
        return Err(NetError::Protocol(
            "Community chatters response is empty".to_string(),
        ));
    }

    parse_community_twitch_chatters(&login, &body)
}

/// Parses and normalizes a community Twitch chatters JSON payload into role-grouped chatters.
pub fn parse_community_twitch_chatters(
    login: &str,
    body: &[u8],
) -> Result<ChannelChatters, NetError> {
    let parsed: CommunityChattersResponse = serde_json::from_slice(body)?;
    if parsed.broadcasters.is_none() && parsed.viewers.is_none() {
        return Err(NetError::Protocol(
            "Community chatters response is missing expected groups".to_string(),
        ));
    }

    let buckets: [(&Option<Vec<String>>, ChatterRole); 6] = [
        (&parsed.broadcasters, ChatterRole::Broadcaster),
        (&parsed.moderators, ChatterRole::Moderator),
        (&parsed.vips, ChatterRole::Vip),
        (&parsed.chatbots, ChatterRole::Bot),
        (&parsed.staff, ChatterRole::Chatter),
        (&parsed.viewers, ChatterRole::Chatter),
    ];

    let mut seen: HashSet<String> = HashSet::new();
    let mut broadcaster_users = Vec::new();
    let mut moderator_users = Vec::new();
    let mut vip_users = Vec::new();
    let mut bot_users = Vec::new();
    let mut chatter_users = Vec::new();

    'outer: for (entries, role) in buckets {
        let Some(entries) = entries.as_ref() else {
            continue;
        };
        for raw in entries {
            if seen.len() >= COMMUNITY_VIEWER_LIMIT {
                break 'outer;
            }
            let username = raw.trim().to_ascii_lowercase();
            if !is_valid_twitch_login(&username) || !seen.insert(username.clone()) {
                continue;
            }
            let user = ChatterUser {
                user_id: None,
                display_name: username.clone(),
                username,
                avatar_url: None,
            };
            match role {
                ChatterRole::Broadcaster => broadcaster_users.push(user),
                ChatterRole::Moderator => moderator_users.push(user),
                ChatterRole::Vip => vip_users.push(user),
                ChatterRole::Bot => bot_users.push(user),
                _ => chatter_users.push(user),
            }
        }
    }

    let total = seen.len();
    let groups = vec![
        ChatterGroup {
            role: ChatterRole::Broadcaster,
            users: broadcaster_users,
        },
        ChatterGroup {
            role: ChatterRole::Moderator,
            users: moderator_users,
        },
        ChatterGroup {
            role: ChatterRole::Vip,
            users: vip_users,
        },
        ChatterGroup {
            role: ChatterRole::Bot,
            users: bot_users,
        },
        ChatterGroup {
            role: ChatterRole::Chatter,
            users: chatter_users,
        },
    ];

    Ok(ChannelChatters {
        platform: Platform::Twitch,
        channel_id: Some(login.to_string()),
        channel_slug: login.to_string(),
        total,
        groups,
        source: ChattersSource::Community,
        error: None,
    })
}
