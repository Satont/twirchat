use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{TimeZone, Utc};
use reqwest::Client;
use serde::Deserialize;
use tokio::sync::Mutex;
use tracing::debug;

use super::normalize::normalize_privmsg;
use super::tags::{TwitchBadgeCatalog, parse_irc_line};
use crate::model::{NormalizedChatMessage, Platform};
use crate::net::backend_ws::{BackendClient, TwitchHistoryApiRequest};
use crate::net::error::NetError;
use crate::net::http::build_http_client;

const CACHE_TTL: Duration = Duration::from_secs(15);
const MAX_CACHE_ENTRIES: usize = 32;
const PROVIDER_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryProviderKind {
    Recent,
    Archive,
}

#[derive(Debug, Clone)]
pub struct TwitchHistoryProvider {
    pub id: String,
    pub kind: HistoryProviderKind,
    pub url_template: String,
    pub max_messages: usize,
}

pub fn default_twitch_history_providers() -> Vec<TwitchHistoryProvider> {
    vec![
        TwitchHistoryProvider {
            id: "lilb".to_string(),
            kind: HistoryProviderKind::Recent,
            url_template: "https://rm.lilb.dev/api/v2/recent-messages/{channel}".to_string(),
            max_messages: 500,
        },
        TwitchHistoryProvider {
            id: "robotty".to_string(),
            kind: HistoryProviderKind::Recent,
            url_template: "https://recent-messages.robotty.de/api/v2/recent-messages/{channel}"
                .to_string(),
            max_messages: 800,
        },
        TwitchHistoryProvider {
            id: "zneix".to_string(),
            kind: HistoryProviderKind::Recent,
            url_template: "https://recent-messages.zneix.eu/api/v2/recent-messages/{channel}"
                .to_string(),
            max_messages: 800,
        },
        TwitchHistoryProvider {
            id: "zonian".to_string(),
            kind: HistoryProviderKind::Recent,
            url_template: "https://logs.zonian.dev/rm/{channel}".to_string(),
            max_messages: 5000,
        },
        TwitchHistoryProvider {
            id: "iore".to_string(),
            kind: HistoryProviderKind::Recent,
            url_template: "https://rm.iore.tv/api/v2/recent-messages/{channel}".to_string(),
            max_messages: 5000,
        },
        TwitchHistoryProvider {
            id: "zonian-archive".to_string(),
            kind: HistoryProviderKind::Archive,
            url_template: "https://logs.zonian.dev".to_string(),
            max_messages: 1000,
        },
    ]
}

#[derive(Debug, Clone, Default)]
pub struct TwitchHistoryQuery {
    pub channel: String,
    pub limit: usize,
    pub before_ms: Option<i64>,
    pub after_ms: Option<i64>,
    pub username: Option<String>,
    pub user_id: Option<String>,
    pub archive: bool,
}

#[derive(Debug, Deserialize)]
struct RecentMessagesPayload {
    #[serde(default)]
    messages: Vec<String>,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    error_code: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ArchiveMessagesPayload {
    #[serde(default)]
    messages: Vec<ArchiveMessageEntry>,
}

#[derive(Debug, Deserialize)]
struct ArchiveMessageEntry {
    raw: String,
}

struct CacheEntry {
    messages: Vec<NormalizedChatMessage>,
    expires_at: Instant,
}

#[derive(Clone)]
pub struct TwitchHistoryClient {
    http: Client,
    backend: Option<BackendClient>,
    providers: Vec<TwitchHistoryProvider>,
    badges: TwitchBadgeCatalog,
    cache: Arc<Mutex<HashMap<String, CacheEntry>>>,
}

impl TwitchHistoryClient {
    pub fn new(
        backend: Option<BackendClient>,
        badges: TwitchBadgeCatalog,
    ) -> Result<Self, NetError> {
        Ok(Self {
            http: build_http_client()?,
            backend,
            providers: default_twitch_history_providers(),
            badges,
            cache: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    pub fn with_providers(mut self, providers: Vec<TwitchHistoryProvider>) -> Self {
        self.providers = providers;
        self
    }

    /// Fetches Twitch recent messages / archive history:
    /// 1) Tries TwirChat backend `POST /api/twitch/history` first if configured.
    /// 2) Automatically falls back directly to the configured upstream recent-messages & archive providers.
    /// 3) Parses IRCv3 lines, skips `rm-deleted=1` / missing IDs, deduplicates by `(timestamp_ms, id)`,
    ///    and returns messages sorted strictly ascending.
    pub async fn fetch(
        &self,
        query: &TwitchHistoryQuery,
    ) -> Result<Vec<NormalizedChatMessage>, NetError> {
        let channel = Platform::Twitch.normalize_channel_id(&query.channel);
        if channel.is_empty() {
            return Err(NetError::InvalidArgument(
                "history channel cannot be empty".to_string(),
            ));
        }
        let limit = query.limit.clamp(1, 1000);
        let cache_key = format!(
            "{}:{}:{:?}:{:?}:{:?}:{:?}:{}",
            channel,
            limit,
            query.before_ms,
            query.after_ms,
            query.username,
            query.user_id,
            query.archive
        );

        {
            let mut cache = self.cache.lock().await;
            let now = Instant::now();
            cache.retain(|_, v| v.expires_at > now);
            if let Some(hit) = cache.get(&cache_key) {
                return Ok(hit.messages.clone());
            }
        }

        let mut raw_lines: Vec<String> = Vec::new();
        let mut backend_ok = false;

        if let Some(backend) = &self.backend {
            let api_req = TwitchHistoryApiRequest {
                channel: channel.clone(),
                limit,
                before: query.before_ms,
                after: query.after_ms,
                username: query.username.clone(),
                user_id: query.user_id.clone(),
                archive: Some(query.archive),
            };
            match backend.fetch_twitch_history(&api_req).await {
                Ok(resp) => {
                    raw_lines = resp.messages;
                    backend_ok = true;
                }
                Err(err) => {
                    debug!(channel = %channel, error = %err, "backend history unavailable; falling back to direct providers");
                }
            }
        }

        if !backend_ok {
            raw_lines = self.fetch_direct_providers(&channel, query, limit).await?;
        }

        let messages =
            parse_and_dedup_history_lines(&raw_lines, &channel, query, limit, &self.badges);

        {
            let mut cache = self.cache.lock().await;
            if cache.len() >= MAX_CACHE_ENTRIES
                && let Some(oldest_key) = cache
                    .iter()
                    .min_by_key(|(_, entry)| entry.expires_at)
                    .map(|(k, _)| k.clone())
            {
                cache.remove(&oldest_key);
            }
            cache.insert(
                cache_key,
                CacheEntry {
                    messages: messages.clone(),
                    expires_at: Instant::now() + CACHE_TTL,
                },
            );
        }

        Ok(messages)
    }

    async fn fetch_direct_providers(
        &self,
        channel: &str,
        query: &TwitchHistoryQuery,
        limit: usize,
    ) -> Result<Vec<String>, NetError> {
        let selected: Vec<&TwitchHistoryProvider> = self
            .providers
            .iter()
            .filter(|p| {
                p.kind == HistoryProviderKind::Recent
                    || query.archive
                    || query.username.is_some()
                    || query.user_id.is_some()
            })
            .collect();

        if selected.is_empty() {
            return Ok(Vec::new());
        }

        let mut any_ok = false;
        for provider in selected {
            match self
                .fetch_single_provider(provider, channel, query, limit)
                .await
            {
                Ok(lines) => {
                    any_ok = true;
                    if !lines.is_empty() {
                        return Ok(lines);
                    }
                }
                Err(err) => {
                    debug!(
                        provider = %provider.id,
                        channel = %channel,
                        error = %err,
                        "Twitch history provider failed; falling back to next provider"
                    );
                }
            }
        }
        if !any_ok {
            return Err(NetError::NotFound(format!(
                "no Twitch history provider succeeded for #{channel}"
            )));
        }
        Ok(Vec::new())
    }

    async fn fetch_single_provider(
        &self,
        provider: &TwitchHistoryProvider,
        channel: &str,
        query: &TwitchHistoryQuery,
        limit: usize,
    ) -> Result<Vec<String>, NetError> {
        let url = build_provider_url(provider, channel, query, limit);
        let resp = self
            .http
            .get(&url)
            .timeout(PROVIDER_TIMEOUT)
            .header("Accept", "application/json")
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(NetError::HttpStatus {
                status: resp.status().as_u16(),
                body: resp.text().await.unwrap_or_default(),
            });
        }
        let body = resp.text().await?;
        match provider.kind {
            HistoryProviderKind::Recent => {
                let parsed: RecentMessagesPayload = serde_json::from_str(&body)?;
                if parsed.error.is_some() || parsed.error_code.is_some() {
                    return Err(NetError::NotFound(
                        parsed
                            .error
                            .or(parsed.error_code)
                            .unwrap_or_else(|| "provider unavailable".to_string()),
                    ));
                }
                Ok(parsed.messages)
            }
            HistoryProviderKind::Archive => {
                let parsed: ArchiveMessagesPayload = serde_json::from_str(&body)?;
                Ok(parsed.messages.into_iter().map(|m| m.raw).collect())
            }
        }
    }
}

fn build_provider_url(
    provider: &TwitchHistoryProvider,
    channel: &str,
    query: &TwitchHistoryQuery,
    limit: usize,
) -> String {
    match provider.kind {
        HistoryProviderKind::Recent => {
            let base = provider
                .url_template
                .replace("{channel}", &urlencoding::encode(channel));
            let req_limit = limit.min(provider.max_messages).clamp(1, 5000);
            format!(
                "{base}?limit={req_limit}&hide_moderation_messages=true&hide_moderated_messages=true"
            )
        }
        HistoryProviderKind::Archive => {
            let base = provider.url_template.trim_end_matches('/');
            let user_seg = if let Some(uid) = &query.user_id {
                format!("/userid/{}", urlencoding::encode(uid))
            } else if let Some(uname) = &query.username {
                format!("/user/{}", urlencoding::encode(&uname.to_lowercase()))
            } else {
                String::new()
            };
            let from_iso = Utc
                .timestamp_millis_opt(query.after_ms.unwrap_or(0))
                .single()
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_else(|| "1970-01-01T00:00:00Z".to_string());
            let to_iso = Utc
                .timestamp_millis_opt(
                    query
                        .before_ms
                        .unwrap_or_else(|| Utc::now().timestamp_millis()),
                )
                .single()
                .map(|dt| dt.to_rfc3339())
                .unwrap_or_else(|| Utc::now().to_rfc3339());
            format!(
                "{base}/channel/{}{user_seg}?limit={limit}&json=true&reverse=true&from={}&to={}",
                urlencoding::encode(channel),
                urlencoding::encode(&from_iso),
                urlencoding::encode(&to_iso),
            )
        }
    }
}

/// Parses raw IRCv3 history lines, skips deleted/missing-ID messages, applies query filters,
/// deduplicates by `(timestamp_ms, id)`, sorts ascending, and keeps the latest `limit` messages.
pub fn parse_and_dedup_history_lines(
    raw_lines: &[String],
    channel: &str,
    query: &TwitchHistoryQuery,
    limit: usize,
    badges: &TwitchBadgeCatalog,
) -> Vec<NormalizedChatMessage> {
    let mut deleted_ids: HashSet<String> = HashSet::new();
    let mut parsed_msgs: Vec<NormalizedChatMessage> = Vec::with_capacity(raw_lines.len());

    for raw in raw_lines {
        let Some(irc) = parse_irc_line(raw) else {
            continue;
        };
        if irc.command != "PRIVMSG" {
            continue;
        }
        let Some(msg_id) = irc.tag("id") else {
            continue;
        };
        if matches!(irc.tag("rm-deleted"), Some("1" | "true")) {
            deleted_ids.insert(msg_id.to_string());
            continue;
        }
        let Some(norm) = normalize_privmsg(&irc, badges) else {
            continue;
        };
        let msg = norm.message;
        if msg.channel_id != channel {
            continue;
        }
        if let Some(before) = query.before_ms
            && msg.timestamp_ms >= before
        {
            continue;
        }
        if let Some(after) = query.after_ms
            && msg.timestamp_ms <= after
        {
            continue;
        }
        if let Some(uid) = &query.user_id
            && msg.author.id != *uid
        {
            continue;
        }
        if let Some(uname) = &query.username {
            let matches_user = msg
                .author
                .username
                .as_deref()
                .is_some_and(|u| u.eq_ignore_ascii_case(uname))
                || msg.author.display_name.eq_ignore_ascii_case(uname);
            if !matches_user {
                continue;
            }
        }
        parsed_msgs.push(msg);
    }

    parsed_msgs.retain(|m| !deleted_ids.contains(&m.id));
    parsed_msgs.sort_by(|a, b| {
        a.timestamp_ms
            .cmp(&b.timestamp_ms)
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut deduped: Vec<NormalizedChatMessage> = Vec::with_capacity(parsed_msgs.len());
    let mut seen_ids: HashSet<String> = HashSet::with_capacity(parsed_msgs.len());
    for msg in parsed_msgs {
        if seen_ids.insert(msg.id.clone()) {
            deduped.push(msg);
        }
    }

    if deduped.len() > limit {
        let start = deduped.len() - limit;
        deduped.drain(..start);
    }
    deduped
}
