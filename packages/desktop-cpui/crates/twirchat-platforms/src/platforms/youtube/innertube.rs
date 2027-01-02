use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::OnceLock;
use std::time::Duration;

use futures_util::StreamExt;
use regex::Regex;
use reqwest::{Client, StatusCode};
use serde_json::{Map, Value, json};
use url::Url;

use super::normalize::YouTubeChatBatch;
use crate::model::{
    ChatAuthor, ChatBadge, EmoteOccurrence, EmoteSource, EmoteSpan, EventUser, MessageKind,
    MessageMetadata, ModerationAction, ModerationOutcome, NormalizedChatMessage, NormalizedEvent,
    NormalizedEventKind, Platform, StreamStatus,
};
use crate::net::error::NetError;
use crate::net::http::{build_http_client_with_redirects, now_unix_ms};

pub const DEFAULT_YOUTUBE_WEB_ORIGIN: &str = "https://www.youtube.com";

const YOUTUBE_WEB_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
    AppleWebKit/537.36 (KHTML, like Gecko) Chrome/138.0.0.0 Safari/537.36";
const YOUTUBE_ACCEPT_LANGUAGE: &str = "en-US,en;q=0.9";
// Accept-all SOCS consent cookie used to bypass EU/EEA GDPR consent interstitials.
const YOUTUBE_CONSENT_COOKIE: &str = "SOCS=CAI";

const MAX_PUBLIC_PAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_CHAT_PAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_INNERTUBE_JSON_BYTES: usize = 4 * 1024 * 1024;
const MAX_ACTIONS_PER_PAGE: usize = 5_000;
const MAX_RUNS_PER_MESSAGE: usize = 512;
const MAX_BADGES_PER_AUTHOR: usize = 16;
const MAX_REPLAY_DEPTH: usize = 4;
const MAX_SEEN_IDS: usize = 10_000;
const DEFAULT_POLL_TIMEOUT_MS: u64 = 1_500;
const MIN_POLL_TIMEOUT_MS: u64 = 250;
const MAX_POLL_TIMEOUT_MS: u64 = 30_000;
const MIN_RATE_LIMIT_SECS: u64 = 30;
const MAX_RATE_LIMIT_SECS: u64 = 15 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum YouTubeSource {
    Video(String),
    Channel(String),
    Handle(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YouTubePublicStream {
    pub channel_id: Option<String>,
    pub author: Option<String>,
    pub video_id: Option<String>,
    pub title: String,
    pub concurrent_viewers: Option<u64>,
    pub is_live: bool,
}

impl YouTubePublicStream {
    pub fn stream_status(&self, channel_key: &str) -> StreamStatus {
        StreamStatus {
            platform: Platform::YouTube,
            channel_id: channel_key.to_string(),
            is_live: self.is_live,
            title: self.title.clone(),
            category_id: None,
            category_name: None,
            viewer_count: self.concurrent_viewers,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PublicLivePageState {
    pub valid: bool,
    pub video_id: Option<String>,
    pub channel_id: Option<String>,
    pub author: Option<String>,
    pub title: String,
    pub concurrent_viewers: Option<u64>,
    pub is_live_now: bool,
    pub has_live_content: bool,
}

#[derive(Debug, Clone)]
pub struct InnertubeBootstrap {
    pub api_key: String,
    pub client_name: String,
    pub client_version: String,
    pub visitor_data: Option<String>,
    pub innertube_context: Value,
    pub continuation: String,
    pub click_tracking_params: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InnertubeMetadataUpdate {
    pub title: Option<String>,
    pub viewer_count: Option<u64>,
    pub next_timeout_ms: Option<u64>,
}

#[derive(Debug)]
pub enum InnertubePollOutcome {
    Page {
        payload: Value,
    },
    Ended,
    RebootstrapRequired(String),
    RateLimited {
        retry_after: Duration,
        detail: String,
    },
    TransientError(String),
}

#[derive(Debug, Clone)]
pub struct InnertubePageMeta {
    pub next_continuation: Option<String>,
    pub click_tracking_params: Option<String>,
    pub timeout_ms: u64,
    pub ended: bool,
}

#[derive(Clone)]
pub struct YouTubeInnertubeClient {
    web_origin: String,
    http: Client,
}

impl YouTubeInnertubeClient {
    pub fn new(web_origin: Option<String>) -> Result<Self, NetError> {
        let origin = web_origin
            .unwrap_or_else(|| DEFAULT_YOUTUBE_WEB_ORIGIN.to_string())
            .trim_end_matches('/')
            .to_string();
        Ok(Self {
            web_origin: origin,
            http: build_http_client_with_redirects()?,
        })
    }

    pub fn web_origin(&self) -> &str {
        &self.web_origin
    }

    /// Resolves a YouTube handle, `UC...` channel ID, video ID, or URL from public
    /// YouTube pages without consuming any YouTube Data API v3 quota.
    pub async fn resolve_live_stream(
        &self,
        source_input: &str,
    ) -> Result<YouTubePublicStream, NetError> {
        let (source, bare_video_candidate) = parse_youtube_source(source_input)?;
        let primary_url = build_public_live_url(&self.web_origin, &source);

        match self.fetch_public_live_page(&primary_url).await {
            Ok(state) if state.valid => {
                if bare_video_candidate
                    && state.video_id.is_none()
                    && let YouTubeSource::Video(raw) = &source
                {
                    let fallback = YouTubeSource::Handle(raw.clone());
                    if let Ok(handle_state) = self
                        .fetch_public_live_page(&build_public_live_url(&self.web_origin, &fallback))
                        .await
                        && handle_state.valid
                    {
                        return self.finalize_public_stream(&fallback, handle_state).await;
                    }
                }
                self.finalize_public_stream(&source, state).await
            }
            Ok(_) | Err(_) if bare_video_candidate => {
                if let YouTubeSource::Video(raw) = &source {
                    let fallback = YouTubeSource::Handle(raw.clone());
                    let fallback_url = build_public_live_url(&self.web_origin, &fallback);
                    let state = self.fetch_public_live_page(&fallback_url).await?;
                    if !state.valid {
                        return Err(NetError::Protocol(
                            "YouTube returned an unrecognized public live page".to_string(),
                        ));
                    }
                    return self.finalize_public_stream(&fallback, state).await;
                }
                Err(NetError::Protocol(
                    "YouTube returned an unrecognized public live page".to_string(),
                ))
            }
            Ok(_) => Err(NetError::Protocol(
                "YouTube returned an unrecognized public live page".to_string(),
            )),
            Err(err) => Err(err),
        }
    }

    async fn finalize_public_stream(
        &self,
        source: &YouTubeSource,
        state: PublicLivePageState,
    ) -> Result<YouTubePublicStream, NetError> {
        if state.is_live_now {
            return Ok(YouTubePublicStream {
                channel_id: state.channel_id,
                author: state.author,
                video_id: state.video_id,
                title: state.title,
                concurrent_viewers: state.concurrent_viewers,
                is_live: true,
            });
        }

        // A channel's `/live` page can point to an upcoming/scheduled stream; verify on `/watch?v=`.
        if !matches!(source, YouTubeSource::Video(_))
            && state.has_live_content
            && let Some(video_id) = state.video_id.as_deref()
        {
            let watch_url = build_public_live_url(
                &self.web_origin,
                &YouTubeSource::Video(video_id.to_string()),
            );
            if let Ok(verified) = self.fetch_public_live_page(&watch_url).await
                && verified.valid
            {
                return Ok(YouTubePublicStream {
                    channel_id: verified.channel_id.or(state.channel_id),
                    author: verified.author.or(state.author),
                    video_id: verified.video_id.or(state.video_id),
                    title: if verified.title.is_empty() {
                        state.title
                    } else {
                        verified.title
                    },
                    concurrent_viewers: verified.concurrent_viewers.or(state.concurrent_viewers),
                    is_live: verified.is_live_now,
                });
            }
        }

        Ok(YouTubePublicStream {
            channel_id: state.channel_id,
            author: state.author,
            video_id: state.video_id,
            title: state.title,
            concurrent_viewers: state.concurrent_viewers,
            is_live: false,
        })
    }

    async fn fetch_public_live_page(&self, url: &str) -> Result<PublicLivePageState, NetError> {
        let resp = self
            .http
            .get(url)
            .header("User-Agent", YOUTUBE_WEB_USER_AGENT)
            .header("Accept-Language", YOUTUBE_ACCEPT_LANGUAGE)
            .header("Cookie", YOUTUBE_CONSENT_COOKIE)
            .send()
            .await?;

        let status = resp.status();
        let bytes = read_bounded_body(resp, MAX_PUBLIC_PAGE_BYTES).await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).into_owned(),
            });
        }
        let html = String::from_utf8_lossy(&bytes);
        Ok(parse_public_live_page(&html))
    }

    /// Loads `/live_chat?is_popout=1&v=<video_id>&hl=en` to obtain the Innertube client config
    /// and Live Chat (all messages) continuation token.
    pub async fn bootstrap_live_chat(
        &self,
        video_id: &str,
    ) -> Result<InnertubeBootstrap, NetError> {
        if !is_valid_video_id(video_id) {
            return Err(NetError::InvalidArgument(format!(
                "invalid YouTube video ID '{video_id}'"
            )));
        }
        let url = format!(
            "{}/live_chat?is_popout=1&v={}&hl=en",
            self.web_origin,
            urlencoding::encode(video_id)
        );
        let resp = self
            .http
            .get(&url)
            .header("User-Agent", YOUTUBE_WEB_USER_AGENT)
            .header("Accept-Language", YOUTUBE_ACCEPT_LANGUAGE)
            .header("Cookie", YOUTUBE_CONSENT_COOKIE)
            .send()
            .await?;
        let status = resp.status();
        let bytes = read_bounded_body(resp, MAX_CHAT_PAGE_BYTES).await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).into_owned(),
            });
        }
        let html = String::from_utf8_lossy(&bytes);
        parse_live_chat_bootstrap(&html)
    }

    /// Polls `/youtubei/v1/live_chat/get_live_chat` for the next batch of live chat actions.
    pub async fn fetch_live_chat(
        &self,
        bootstrap: &InnertubeBootstrap,
        continuation: &str,
        click_tracking_params: Option<&str>,
    ) -> InnertubePollOutcome {
        let url = format!(
            "{}/youtubei/v1/live_chat/get_live_chat?key={}&prettyPrint=false",
            self.web_origin,
            urlencoding::encode(&bootstrap.api_key)
        );

        let mut context = bootstrap.innertube_context.clone();
        if let Some(params) = click_tracking_params.filter(|s| !s.is_empty())
            && let Some(obj) = context.as_object_mut()
        {
            obj.insert(
                "clickTracking".to_string(),
                json!({ "clickTrackingParams": params }),
            );
        }

        let body = json!({
            "context": context,
            "continuation": continuation,
        });

        let mut req = self
            .http
            .post(&url)
            .header("Accept", "application/json")
            .header("Accept-Language", YOUTUBE_ACCEPT_LANGUAGE)
            .header("Origin", &self.web_origin)
            .header("Referer", format!("{}/", self.web_origin))
            .header("User-Agent", YOUTUBE_WEB_USER_AGENT)
            .header("Cookie", YOUTUBE_CONSENT_COOKIE)
            .header("X-YouTube-Client-Name", &bootstrap.client_name)
            .header("X-YouTube-Client-Version", &bootstrap.client_version)
            .json(&body);
        if let Some(visitor) = bootstrap.visitor_data.as_deref().filter(|s| !s.is_empty()) {
            req = req.header("X-Goog-Visitor-Id", visitor);
        }

        let resp = match req.send().await {
            Ok(r) => r,
            Err(err) => return InnertubePollOutcome::TransientError(err.to_string()),
        };

        let status = resp.status();
        let retry_after = parse_retry_after_header(resp.headers());
        let bytes = match read_bounded_body(resp, MAX_INNERTUBE_JSON_BYTES).await {
            Ok(b) => b,
            Err(err) => return InnertubePollOutcome::RebootstrapRequired(err.to_string()),
        };

        if status == StatusCode::NOT_FOUND || status == StatusCode::GONE {
            return InnertubePollOutcome::Ended;
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            let detail = extract_error_message(&bytes)
                .unwrap_or_else(|| "YouTube rate-limited live chat requests".to_string());
            let delay = retry_after
                .unwrap_or_else(|| Duration::from_secs(MIN_RATE_LIMIT_SECS))
                .max(Duration::from_secs(MIN_RATE_LIMIT_SECS));
            return InnertubePollOutcome::RateLimited {
                retry_after: delay,
                detail,
            };
        }
        if status == StatusCode::BAD_REQUEST
            || status == StatusCode::UNAUTHORIZED
            || status == StatusCode::FORBIDDEN
        {
            let detail = extract_error_message(&bytes)
                .unwrap_or_else(|| format!("YouTube live chat HTTP {}", status.as_u16()));
            return InnertubePollOutcome::RebootstrapRequired(detail);
        }
        if !status.is_success() {
            let detail = extract_error_message(&bytes)
                .unwrap_or_else(|| format!("YouTube live chat HTTP {}", status.as_u16()));
            return InnertubePollOutcome::TransientError(detail);
        }

        match serde_json::from_slice::<Value>(&bytes) {
            Ok(payload) if payload.is_object() => InnertubePollOutcome::Page { payload },
            Ok(_) => InnertubePollOutcome::RebootstrapRequired(
                "YouTube returned non-object live chat payload".to_string(),
            ),
            Err(err) => InnertubePollOutcome::RebootstrapRequired(format!(
                "YouTube returned malformed live chat JSON: {err}"
            )),
        }
    }

    /// Polls `/youtubei/v1/updated_metadata` to refresh concurrent viewers and title at 0 quota.
    pub async fn fetch_updated_metadata(
        &self,
        bootstrap: &InnertubeBootstrap,
        video_id: &str,
    ) -> Result<InnertubeMetadataUpdate, NetError> {
        let url = format!(
            "{}/youtubei/v1/updated_metadata?key={}&prettyPrint=false",
            self.web_origin,
            urlencoding::encode(&bootstrap.api_key)
        );
        let body = json!({
            "context": bootstrap.innertube_context,
            "videoId": video_id,
        });

        let mut req = self
            .http
            .post(&url)
            .header("Accept", "application/json")
            .header("Accept-Language", YOUTUBE_ACCEPT_LANGUAGE)
            .header("Origin", &self.web_origin)
            .header("Referer", format!("{}/", self.web_origin))
            .header("User-Agent", YOUTUBE_WEB_USER_AGENT)
            .header("Cookie", YOUTUBE_CONSENT_COOKIE)
            .header("X-YouTube-Client-Name", &bootstrap.client_name)
            .header("X-YouTube-Client-Version", &bootstrap.client_version)
            .json(&body);
        if let Some(visitor) = bootstrap.visitor_data.as_deref().filter(|s| !s.is_empty()) {
            req = req.header("X-Goog-Visitor-Id", visitor);
        }

        let resp = req.send().await?;
        let status = resp.status();
        let bytes = read_bounded_body(resp, MAX_INNERTUBE_JSON_BYTES).await?;
        if !status.is_success() {
            return Err(NetError::HttpStatus {
                status: status.as_u16(),
                body: String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).into_owned(),
            });
        }
        let payload: Value = serde_json::from_slice(&bytes)?;
        Ok(parse_updated_metadata(&payload))
    }
}

/// Parses a user-supplied YouTube channel handle, `UC...` channel ID, video ID, or URL.
/// The returned `bool` is `true` when the input was a bare 11-character token that could
/// either be a video ID or a handle, allowing discovery to fall back to `@handle/live`.
pub fn parse_youtube_source(raw: &str) -> Result<(YouTubeSource, bool), NetError> {
    let mut source = raw.trim();
    if let Some(stripped) = strip_ascii_prefix_ignore_case(source, ":youtube:") {
        source = stripped.trim();
    }
    if source.is_empty() {
        return Err(NetError::InvalidArgument(
            "YouTube channel handle, ID, or video URL cannot be empty".to_string(),
        ));
    }

    if let Some(vid) = strip_ascii_prefix_ignore_case(source, "video:") {
        let vid = vid.trim();
        if is_valid_video_id(vid) {
            return Ok((YouTubeSource::Video(vid.to_string()), false));
        }
        return Err(NetError::InvalidArgument(format!(
            "invalid YouTube video ID '{vid}'"
        )));
    }
    if let Some(cid) = strip_ascii_prefix_ignore_case(source, "channel:") {
        let cid = cid.trim();
        if is_valid_channel_id(cid) {
            return Ok((YouTubeSource::Channel(cid.to_string()), false));
        }
        return Err(NetError::InvalidArgument(format!(
            "invalid YouTube channel ID '{cid}'"
        )));
    }
    if let Some(handle) = strip_ascii_prefix_ignore_case(source, "handle:") {
        let handle = handle.trim().trim_start_matches('@');
        if !handle.is_empty() && !handle.chars().any(char::is_whitespace) {
            return Ok((YouTubeSource::Handle(handle.to_string()), false));
        }
        return Err(NetError::InvalidArgument(format!(
            "invalid YouTube handle '{handle}'"
        )));
    }

    // URL parsing (explicit scheme or well-known YouTube host prefix).
    let maybe_url = if source.contains("://") {
        Url::parse(source).ok()
    } else if starts_with_ignore_case(source, "www.youtube.com/")
        || starts_with_ignore_case(source, "youtube.com/")
        || starts_with_ignore_case(source, "m.youtube.com/")
        || starts_with_ignore_case(source, "youtu.be/")
    {
        Url::parse(&format!("https://{source}")).ok()
    } else {
        None
    };

    if let Some(url) = maybe_url
        && let Some(host) = url.host_str()
    {
        let host = host.to_ascii_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host);
        let segments: Vec<&str> = url
            .path_segments()
            .map(|s| s.filter(|p| !p.is_empty()).collect())
            .unwrap_or_default();

        if host == "youtu.be"
            && let Some(vid) = segments.first().copied()
            && is_valid_video_id(vid)
        {
            return Ok((YouTubeSource::Video(vid.to_string()), false));
        }

        if host == "youtube.com" || host.ends_with(".youtube.com") {
            for (k, v) in url.query_pairs() {
                if k == "v" && is_valid_video_id(&v) {
                    return Ok((YouTubeSource::Video(v.into_owned()), false));
                }
            }
            if let Some(first) = segments.first().copied() {
                if matches!(first, "live" | "embed" | "shorts")
                    && let Some(vid) = segments.get(1).copied()
                    && is_valid_video_id(vid)
                {
                    return Ok((YouTubeSource::Video(vid.to_string()), false));
                }
                if first == "channel"
                    && let Some(cid) = segments.get(1).copied()
                    && is_valid_channel_id(cid)
                {
                    return Ok((YouTubeSource::Channel(cid.to_string()), false));
                }
                if let Some(handle) = first.strip_prefix('@')
                    && !handle.is_empty()
                {
                    return Ok((YouTubeSource::Handle(handle.to_string()), false));
                }
                if matches!(first, "c" | "user")
                    && let Some(name) = segments.get(1).copied()
                    && !name.is_empty()
                {
                    return Ok((YouTubeSource::Handle(name.to_string()), false));
                }
            }
        }
    }

    if is_valid_channel_id(source) {
        return Ok((YouTubeSource::Channel(source.to_string()), false));
    }

    if let Some(handle) = source.strip_prefix('@') {
        if !handle.is_empty() && !handle.chars().any(char::is_whitespace) {
            return Ok((YouTubeSource::Handle(handle.to_string()), false));
        }
        return Err(NetError::InvalidArgument(format!(
            "invalid YouTube handle '{source}'"
        )));
    }

    if is_valid_video_id(source) {
        // Could be a pasted video ID (from URL extraction) or a bare 11-char handle.
        return Ok((YouTubeSource::Video(source.to_string()), true));
    }

    if !source.chars().any(char::is_whitespace) && !source.contains('/') {
        return Ok((YouTubeSource::Handle(source.to_string()), false));
    }

    Err(NetError::InvalidArgument(format!(
        "unrecognized YouTube channel or video '{source}'"
    )))
}

pub fn build_public_live_url(web_origin: &str, source: &YouTubeSource) -> String {
    let origin = web_origin.trim_end_matches('/');
    match source {
        YouTubeSource::Video(vid) => format!("{origin}/watch?v={}", urlencoding::encode(vid)),
        YouTubeSource::Channel(cid) => {
            format!("{origin}/channel/{}/live", urlencoding::encode(cid))
        }
        YouTubeSource::Handle(handle) => {
            format!("{origin}/@{}/live", urlencoding::encode(handle))
        }
    }
}

pub fn parse_public_live_page(html: &str) -> PublicLivePageState {
    let mut state = PublicLivePageState {
        valid: html.contains("ytInitialData") || html.contains("ytInitialPlayerResponse"),
        ..Default::default()
    };
    if !state.valid {
        return state;
    }

    // 1. Canonical watch URL -> videoId.
    state.video_id = capture_first(canonical_video_re(), html).filter(|v| is_valid_video_id(v));

    // 2. Parse ytInitialPlayerResponse for structured metadata.
    if let Some(player_json) = extract_balanced_json_object(html, "ytInitialPlayerResponse")
        && let Ok(root) = serde_json::from_str::<Value>(player_json)
    {
        if let Some(details) = root.get("videoDetails") {
            if state.video_id.is_none() {
                state.video_id = details
                    .get("videoId")
                    .and_then(Value::as_str)
                    .filter(|v| is_valid_video_id(v))
                    .map(str::to_string);
            }
            state.channel_id = details
                .get("channelId")
                .and_then(Value::as_str)
                .filter(|c| is_valid_channel_id(c))
                .map(str::to_string);
            state.author = details
                .get("author")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            if let Some(title) = details.get("title").and_then(Value::as_str) {
                state.title = title.to_string();
            }
            if details
                .get("isLiveContent")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                state.has_live_content = true;
            }
            if details
                .get("isLive")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                state.is_live_now = true;
            }
        }
        if root
            .pointer("/microformat/playerMicroformatRenderer/liveBroadcastDetails/isLiveNow")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            state.is_live_now = true;
        }
    }

    // 3. Fallback to ytInitialData watch renderers (critical when YouTube returns
    //    LOGIN_REQUIRED on ytInitialPlayerResponse and omits videoDetails / canonical link).
    if state.video_id.is_none()
        && let Some(endpoint_json) = extract_balanced_json_object(html, "\"currentVideoEndpoint\"")
        && let Ok(endpoint) = serde_json::from_str::<Value>(endpoint_json)
    {
        state.video_id = endpoint
            .pointer("/watchEndpoint/videoId")
            .and_then(Value::as_str)
            .filter(|v| is_valid_video_id(v))
            .map(str::to_string);
    }
    if state.title.is_empty()
        && let Some(primary_json) =
            extract_balanced_json_object(html, "\"videoPrimaryInfoRenderer\"")
        && let Ok(primary) = serde_json::from_str::<Value>(primary_json)
        && let Some(title_val) = primary.get("title")
    {
        let title = extract_plain_text(title_val);
        if !title.is_empty() {
            state.title = title;
        }
    }
    if (state.channel_id.is_none() || state.author.is_none())
        && let Some(owner_json) = extract_balanced_json_object(html, "\"videoOwnerRenderer\"")
        && let Ok(owner) = serde_json::from_str::<Value>(owner_json)
    {
        if state.channel_id.is_none() {
            state.channel_id = owner
                .pointer("/navigationEndpoint/browseEndpoint/browseId")
                .and_then(Value::as_str)
                .filter(|c| is_valid_channel_id(c))
                .map(str::to_string);
        }
        if state.author.is_none()
            && let Some(title_val) = owner.get("title")
        {
            let author = extract_plain_text(title_val);
            if !author.is_empty() {
                state.author = Some(author);
            }
        }
    }

    // 4. Last-resort regex fallbacks when structured renderers are minimal.
    if state.video_id.is_none() {
        state.video_id = capture_first(video_id_re(), html).filter(|v| is_valid_video_id(v));
    }
    if state.channel_id.is_none() {
        state.channel_id = capture_first(channel_id_re(), html)
            .or_else(|| capture_first(external_id_re(), html))
            .filter(|c| is_valid_channel_id(c));
    }
    if state.author.is_none() {
        state.author = capture_first(owner_channel_name_re(), html)
            .or_else(|| capture_first(channel_meta_title_re(), html));
    }

    if state.video_id.is_some() {
        if html.contains("\"isLiveNow\":true") {
            state.is_live_now = true;
        }
        if html.contains("\"isLiveContent\":true") {
            state.has_live_content = true;
        }
    } else {
        state.is_live_now = false;
        state.has_live_content = false;
    }

    if let Some(viewers) = scrape_live_viewer_count(html) {
        state.concurrent_viewers = Some(viewers);
        if state.video_id.is_some() {
            state.is_live_now = true;
        }
    }

    state
}

pub fn parse_live_chat_bootstrap(html: &str) -> Result<InnertubeBootstrap, NetError> {
    let ytcfg = extract_merged_ytcfg(html);

    let api_key = ytcfg
        .get("INNERTUBE_API_KEY")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| capture_first(innertube_api_key_re(), html))
        .ok_or_else(|| {
            NetError::Protocol(
                "YouTube live chat page did not expose INNERTUBE_API_KEY".to_string(),
            )
        })?;

    let context_client = ytcfg.get("INNERTUBE_CONTEXT").and_then(|c| c.get("client"));

    let client_name = ytcfg
        .get("INNERTUBE_CONTEXT_CLIENT_NAME")
        .and_then(json_scalar_to_string)
        .or_else(|| {
            ytcfg
                .get("INNERTUBE_CLIENT_NAME")
                .and_then(json_scalar_to_string)
        })
        .or_else(|| {
            context_client
                .and_then(|c| c.get("clientName"))
                .and_then(json_scalar_to_string)
        })
        .unwrap_or_else(|| "1".to_string());

    let client_version = ytcfg
        .get("INNERTUBE_CLIENT_VERSION")
        .and_then(Value::as_str)
        .or_else(|| {
            ytcfg
                .get("INNERTUBE_CONTEXT_CLIENT_VERSION")
                .and_then(Value::as_str)
        })
        .or_else(|| {
            context_client
                .and_then(|c| c.get("clientVersion"))
                .and_then(Value::as_str)
        })
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| capture_first(client_version_re(), html))
        .or_else(|| capture_first(client_version_alt_re(), html))
        .ok_or_else(|| {
            NetError::Protocol("YouTube live chat page did not expose clientVersion".to_string())
        })?;

    let visitor_data = context_client
        .and_then(|c| c.get("visitorData"))
        .and_then(Value::as_str)
        .or_else(|| ytcfg.get("VISITOR_DATA").and_then(Value::as_str))
        .filter(|s| !s.is_empty() && s.len() <= 8_192)
        .map(str::to_string);

    let innertube_context = match ytcfg.get("INNERTUBE_CONTEXT") {
        Some(ctx) if ctx.is_object() => ctx.clone(),
        _ => json!({
            "client": {
                "clientName": "WEB",
                "clientVersion": client_version,
            }
        }),
    };

    let (continuation, click_tracking_params) = extract_initial_live_chat_continuation(html)
        .ok_or_else(|| {
            NetError::NotFound(
                "YouTube live chat continuation token not found (chat may be disabled or ended)"
                    .to_string(),
            )
        })?;

    Ok(InnertubeBootstrap {
        api_key,
        client_name,
        client_version,
        visitor_data,
        innertube_context,
        continuation,
        click_tracking_params,
    })
}

pub fn parse_updated_metadata(payload: &Value) -> InnertubeMetadataUpdate {
    let mut update = InnertubeMetadataUpdate::default();
    if let Some(actions) = payload.get("actions").and_then(Value::as_array) {
        for action in actions.iter().take(64) {
            if let Some(renderer) =
                action.pointer("/updateViewershipAction/viewCount/videoViewCountRenderer")
                && let Some(viewers) = parse_viewer_count_renderer(renderer)
            {
                update.viewer_count = Some(viewers);
            }
            if let Some(title_val) = action.pointer("/updateTitleAction/title") {
                let title = extract_plain_text(title_val);
                if !title.is_empty() {
                    update.title = Some(title);
                }
            }
        }
    }
    if let Some(ms) = payload
        .pointer("/continuation/timedContinuationData/timeoutMs")
        .and_then(Value::as_u64)
        && ms > 0
    {
        update.next_timeout_ms = Some(ms.clamp(5_000, 120_000));
    }
    update
}

pub struct InnertubeChatNormalizer {
    channel_id: String,
    seen_ids: HashSet<String>,
    seen_order: VecDeque<String>,
}

impl InnertubeChatNormalizer {
    pub fn new(channel_id: String) -> Self {
        Self {
            channel_id,
            seen_ids: HashSet::with_capacity(1024),
            seen_order: VecDeque::with_capacity(1024),
        }
    }

    pub fn normalize_page(&mut self, payload: &Value) -> (YouTubeChatBatch, InnertubePageMeta) {
        let mut batch = YouTubeChatBatch::default();
        let Some(live_chat) = payload.pointer("/continuationContents/liveChatContinuation") else {
            batch.ended = true;
            return (
                batch,
                InnertubePageMeta {
                    next_continuation: None,
                    click_tracking_params: None,
                    timeout_ms: DEFAULT_POLL_TIMEOUT_MS,
                    ended: true,
                },
            );
        };

        if let Some(actions) = live_chat.get("actions").and_then(Value::as_array) {
            self.process_actions(actions, &mut batch, 0);
        }

        let (next_continuation, click_tracking_params, timeout_ms) =
            extract_next_continuation(live_chat);
        let ended = next_continuation.is_none();
        batch.ended = ended;

        (
            batch,
            InnertubePageMeta {
                next_continuation,
                click_tracking_params,
                timeout_ms,
                ended,
            },
        )
    }

    fn mark_seen(&mut self, id: &str) -> bool {
        if id.is_empty() || self.seen_ids.contains(id) {
            return false;
        }
        let owned = id.to_string();
        self.seen_ids.insert(owned.clone());
        self.seen_order.push_back(owned);
        while self.seen_ids.len() > MAX_SEEN_IDS {
            if let Some(oldest) = self.seen_order.pop_front() {
                self.seen_ids.remove(&oldest);
            }
        }
        true
    }

    fn process_actions(&mut self, actions: &[Value], batch: &mut YouTubeChatBatch, depth: usize) {
        if depth > MAX_REPLAY_DEPTH {
            return;
        }
        for action in actions.iter().take(MAX_ACTIONS_PER_PAGE) {
            if let Some(replay_actions) = action
                .pointer("/replayChatItemAction/actions")
                .and_then(Value::as_array)
            {
                self.process_actions(replay_actions, batch, depth + 1);
                continue;
            }

            if let Some(del) = action.get("markChatItemAsDeletedAction") {
                if let Some(target_id) = del
                    .get("targetItemId")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    batch.moderation.push(ModerationOutcome {
                        platform: Platform::YouTube,
                        channel_id: self.channel_id.clone(),
                        action: ModerationAction::DeleteMessage,
                        message_id: Some(format!("youtube:{target_id}")),
                        target_user_id: None,
                        duration_seconds: None,
                    });
                }
                continue;
            }

            if let Some(del_author) = action.get("markChatItemsByAuthorAsDeletedAction") {
                if let Some(author_id) = del_author
                    .get("externalChannelId")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    batch.moderation.push(ModerationOutcome {
                        platform: Platform::YouTube,
                        channel_id: self.channel_id.clone(),
                        action: ModerationAction::Ban,
                        message_id: None,
                        target_user_id: Some(author_id.to_string()),
                        duration_seconds: None,
                    });
                }
                continue;
            }

            let Some(item) = action.pointer("/addChatItemAction/item") else {
                continue;
            };

            if let Some(renderer) = item.get("liveChatTextMessageRenderer") {
                self.handle_text_message(renderer, batch);
            } else if let Some(renderer) = item.get("liveChatPaidMessageRenderer") {
                self.handle_super_chat(renderer, batch);
            } else if let Some(renderer) = item.get("liveChatPaidStickerRenderer") {
                self.handle_super_sticker(renderer, batch);
            } else if let Some(renderer) = item.get("liveChatMembershipItemRenderer") {
                self.handle_membership(renderer, batch);
            } else if let Some(renderer) =
                item.get("liveChatSponsorshipsGiftPurchaseAnnouncementRenderer")
            {
                self.handle_gift_purchase(renderer, batch);
            } else if let Some(renderer) =
                item.get("liveChatSponsorshipsGiftRedemptionAnnouncementRenderer")
            {
                self.handle_gift_redemption(renderer, batch);
            }
        }
    }

    fn handle_text_message(&mut self, renderer: &Value, batch: &mut YouTubeChatBatch) {
        let Some(raw_id) = renderer
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        if !self.mark_seen(raw_id) {
            return;
        }
        let author = parse_author(renderer);
        let timestamp_ms = parse_timestamp_usec(renderer.get("timestampUsec"));
        let (text, emotes) = parse_message_runs(renderer.pointer("/message/runs"));
        if text.is_empty() {
            return;
        }

        batch.messages.push(NormalizedChatMessage {
            id: format!("youtube:{raw_id}"),
            local_twitch_echo_id: None,
            platform: Platform::YouTube,
            channel_id: self.channel_id.clone(),
            author,
            text,
            emotes,
            timestamp_ms,
            kind: MessageKind::Message,
            metadata: None,
            reply: None,
            delivery: None,
        });
    }

    fn handle_super_chat(&mut self, renderer: &Value, batch: &mut YouTubeChatBatch) {
        let Some(raw_id) = renderer
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        if !self.mark_seen(raw_id) {
            return;
        }
        let id = format!("youtube:{raw_id}");
        let author = parse_author(renderer);
        let timestamp_ms = parse_timestamp_usec(renderer.get("timestampUsec"));
        let amount = renderer
            .get("purchaseAmountText")
            .map(extract_plain_text)
            .unwrap_or_default();
        let (comment, mut emotes) = parse_message_runs(renderer.pointer("/message/runs"));

        let mut data = HashMap::new();
        data.insert("channelId".to_string(), json!(&self.channel_id));
        if !amount.is_empty() {
            data.insert("amountDisplayString".to_string(), json!(&amount));
        }
        if !comment.is_empty() {
            data.insert("comment".to_string(), json!(&comment));
        }
        if let Some(bg) = renderer.get("bodyBackgroundColor").and_then(Value::as_u64) {
            data.insert("bodyBackgroundColor".to_string(), json!(bg));
        }

        batch.events.push(NormalizedEvent {
            id: id.clone(),
            platform: Platform::YouTube,
            kind: NormalizedEventKind::Superchat,
            user: EventUser {
                id: author.id.clone(),
                display_name: author.display_name.clone(),
                avatar_url: author.avatar_url.clone(),
            },
            data,
            timestamp_ms,
        });

        let prefix = if amount.is_empty() {
            "[Super Chat]".to_string()
        } else {
            format!("[Super Chat {amount}]")
        };
        let text = if comment.is_empty() {
            prefix
        } else {
            let shift = prefix.chars().count() + 1;
            shift_emote_spans(&mut emotes, shift);
            format!("{prefix} {comment}")
        };

        batch.messages.push(NormalizedChatMessage {
            id,
            local_twitch_echo_id: None,
            platform: Platform::YouTube,
            channel_id: self.channel_id.clone(),
            author,
            text,
            emotes,
            timestamp_ms,
            kind: MessageKind::Message,
            metadata: Some(MessageMetadata {
                highlighted: Some(true),
                ..Default::default()
            }),
            reply: None,
            delivery: None,
        });
    }

    fn handle_super_sticker(&mut self, renderer: &Value, batch: &mut YouTubeChatBatch) {
        let Some(raw_id) = renderer
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        if !self.mark_seen(raw_id) {
            return;
        }
        let id = format!("youtube:{raw_id}");
        let author = parse_author(renderer);
        let timestamp_ms = parse_timestamp_usec(renderer.get("timestampUsec"));
        let amount = renderer
            .get("purchaseAmountText")
            .map(extract_plain_text)
            .unwrap_or_default();
        let sticker_url = best_thumbnail_url(renderer.pointer("/sticker/thumbnails"));
        let sticker_label = renderer
            .pointer("/sticker/accessibility/accessibilityData/label")
            .and_then(Value::as_str)
            .unwrap_or("Super Sticker");

        let mut data = HashMap::new();
        data.insert("channelId".to_string(), json!(&self.channel_id));
        data.insert("sticker".to_string(), json!(true));
        if !amount.is_empty() {
            data.insert("amountDisplayString".to_string(), json!(&amount));
        }
        if let Some(url) = &sticker_url {
            data.insert("stickerUrl".to_string(), json!(url));
        }

        batch.events.push(NormalizedEvent {
            id: id.clone(),
            platform: Platform::YouTube,
            kind: NormalizedEventKind::Superchat,
            user: EventUser {
                id: author.id.clone(),
                display_name: author.display_name.clone(),
                avatar_url: author.avatar_url.clone(),
            },
            data,
            timestamp_ms,
        });

        let text = if amount.is_empty() {
            format!("[Super Sticker] {sticker_label}")
        } else {
            format!("[Super Sticker {amount}] {sticker_label}")
        };
        batch.messages.push(NormalizedChatMessage {
            id,
            local_twitch_echo_id: None,
            platform: Platform::YouTube,
            channel_id: self.channel_id.clone(),
            author,
            text,
            emotes: Vec::new(),
            timestamp_ms,
            kind: MessageKind::Message,
            metadata: Some(MessageMetadata {
                highlighted: Some(true),
                ..Default::default()
            }),
            reply: None,
            delivery: None,
        });
    }

    fn handle_membership(&mut self, renderer: &Value, batch: &mut YouTubeChatBatch) {
        let Some(raw_id) = renderer
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        if !self.mark_seen(raw_id) {
            return;
        }
        let id = format!("youtube:{raw_id}");
        let author = parse_author(renderer);
        let timestamp_ms = parse_timestamp_usec(renderer.get("timestampUsec"));
        let header = renderer
            .get("headerPrimaryText")
            .or_else(|| renderer.get("headerSubtext"))
            .map(extract_plain_text)
            .unwrap_or_default();
        let (comment, mut emotes) = parse_message_runs(renderer.pointer("/message/runs"));

        let mut data = HashMap::new();
        data.insert("channelId".to_string(), json!(&self.channel_id));
        if !header.is_empty() {
            data.insert("memberLevelName".to_string(), json!(&header));
        }
        if !comment.is_empty() {
            data.insert("userComment".to_string(), json!(&comment));
        }

        batch.events.push(NormalizedEvent {
            id: id.clone(),
            platform: Platform::YouTube,
            kind: NormalizedEventKind::Membership,
            user: EventUser {
                id: author.id.clone(),
                display_name: author.display_name.clone(),
                avatar_url: author.avatar_url.clone(),
            },
            data,
            timestamp_ms,
        });

        let text = match (header.is_empty(), comment.is_empty()) {
            (false, false) => {
                let prefix = format!("{header} —");
                shift_emote_spans(&mut emotes, prefix.chars().count() + 1);
                format!("{prefix} {comment}")
            }
            (false, true) => header,
            (true, false) => comment,
            (true, true) => "Joined channel membership".to_string(),
        };

        batch.messages.push(NormalizedChatMessage {
            id,
            local_twitch_echo_id: None,
            platform: Platform::YouTube,
            channel_id: self.channel_id.clone(),
            author,
            text,
            emotes,
            timestamp_ms,
            kind: MessageKind::System,
            metadata: Some(MessageMetadata {
                highlighted: Some(true),
                ..Default::default()
            }),
            reply: None,
            delivery: None,
        });
    }

    fn handle_gift_purchase(&mut self, renderer: &Value, batch: &mut YouTubeChatBatch) {
        let Some(raw_id) = renderer
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        if !self.mark_seen(raw_id) {
            return;
        }
        let id = format!("youtube:{raw_id}");
        let header = renderer
            .pointer("/header/liveChatSponsorshipsHeaderRenderer")
            .unwrap_or(renderer);
        let mut author = parse_author(header);
        if author.id.is_empty()
            && let Some(ext) = renderer
                .get("authorExternalChannelId")
                .and_then(Value::as_str)
        {
            author.id = ext.to_string();
        }
        let timestamp_ms = parse_timestamp_usec(renderer.get("timestampUsec"));
        let text = header
            .get("primaryText")
            .map(extract_plain_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Gifted channel memberships".to_string());

        let mut data = HashMap::new();
        data.insert("channelId".to_string(), json!(&self.channel_id));
        data.insert("summary".to_string(), json!(&text));

        batch.events.push(NormalizedEvent {
            id: id.clone(),
            platform: Platform::YouTube,
            kind: NormalizedEventKind::GiftSub,
            user: EventUser {
                id: author.id.clone(),
                display_name: author.display_name.clone(),
                avatar_url: author.avatar_url.clone(),
            },
            data,
            timestamp_ms,
        });

        batch.messages.push(NormalizedChatMessage {
            id,
            local_twitch_echo_id: None,
            platform: Platform::YouTube,
            channel_id: self.channel_id.clone(),
            author,
            text,
            emotes: Vec::new(),
            timestamp_ms,
            kind: MessageKind::System,
            metadata: Some(MessageMetadata {
                highlighted: Some(true),
                ..Default::default()
            }),
            reply: None,
            delivery: None,
        });
    }

    fn handle_gift_redemption(&mut self, renderer: &Value, batch: &mut YouTubeChatBatch) {
        let Some(raw_id) = renderer
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return;
        };
        if !self.mark_seen(raw_id) {
            return;
        }
        let id = format!("youtube:{raw_id}");
        let author = parse_author(renderer);
        let timestamp_ms = parse_timestamp_usec(renderer.get("timestampUsec"));
        let text = renderer
            .get("message")
            .map(extract_plain_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Received a gifted membership".to_string());

        let mut data = HashMap::new();
        data.insert("channelId".to_string(), json!(&self.channel_id));
        data.insert("gifted".to_string(), json!(true));

        batch.events.push(NormalizedEvent {
            id: id.clone(),
            platform: Platform::YouTube,
            kind: NormalizedEventKind::Membership,
            user: EventUser {
                id: author.id.clone(),
                display_name: author.display_name.clone(),
                avatar_url: author.avatar_url.clone(),
            },
            data,
            timestamp_ms,
        });

        batch.messages.push(NormalizedChatMessage {
            id,
            local_twitch_echo_id: None,
            platform: Platform::YouTube,
            channel_id: self.channel_id.clone(),
            author,
            text,
            emotes: Vec::new(),
            timestamp_ms,
            kind: MessageKind::System,
            metadata: Some(MessageMetadata {
                highlighted: Some(true),
                ..Default::default()
            }),
            reply: None,
            delivery: None,
        });
    }
}

fn parse_author(renderer: &Value) -> ChatAuthor {
    let channel_id = renderer
        .get("authorExternalChannelId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let display_name = renderer
        .get("authorName")
        .map(extract_plain_text)
        .unwrap_or_default();
    let avatar_url = best_thumbnail_url(renderer.pointer("/authorPhoto/thumbnails"));
    let badges = parse_author_badges(renderer.get("authorBadges"));

    ChatAuthor {
        id: channel_id,
        username: None,
        display_name,
        color: None,
        avatar_url,
        badges,
    }
}

fn parse_author_badges(badges_val: Option<&Value>) -> Vec<ChatBadge> {
    let Some(items) = badges_val.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items.iter().take(MAX_BADGES_PER_AUTHOR) {
        let Some(renderer) = item.get("liveChatAuthorBadgeRenderer") else {
            continue;
        };
        let tooltip = renderer
            .get("tooltip")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        if let Some(icon_type) = renderer.pointer("/icon/iconType").and_then(Value::as_str) {
            let badge = match icon_type {
                "OWNER" => ChatBadge {
                    id: "owner".to_string(),
                    badge_type: "broadcaster".to_string(),
                    text: "Owner".to_string(),
                    description: tooltip,
                    image_url: None,
                },
                "MODERATOR" => ChatBadge {
                    id: "mod".to_string(),
                    badge_type: "moderator".to_string(),
                    text: "Moderator".to_string(),
                    description: tooltip,
                    image_url: None,
                },
                "VERIFIED" => ChatBadge {
                    id: "verified".to_string(),
                    badge_type: "staff".to_string(),
                    text: "Verified".to_string(),
                    description: tooltip,
                    image_url: None,
                },
                _ => continue,
            };
            out.push(badge);
        } else if let Some(url) =
            best_thumbnail_url(renderer.pointer("/customThumbnail/thumbnails"))
        {
            out.push(ChatBadge {
                id: "member".to_string(),
                badge_type: "subscriber".to_string(),
                text: tooltip.clone().unwrap_or_else(|| "Member".to_string()),
                description: tooltip,
                image_url: Some(url),
            });
        }
    }
    out
}

fn parse_message_runs(runs_val: Option<&Value>) -> (String, Vec<EmoteOccurrence>) {
    let Some(runs) = runs_val.and_then(Value::as_array) else {
        return (String::new(), Vec::new());
    };
    let mut text = String::new();
    let mut char_cursor = 0usize;
    let mut emotes: Vec<EmoteOccurrence> = Vec::new();

    for run in runs.iter().take(MAX_RUNS_PER_MESSAGE) {
        if let Some(t) = run.get("text").and_then(Value::as_str) {
            text.push_str(t);
            char_cursor += t.chars().count();
            continue;
        }
        let Some(emoji) = run.get("emoji") else {
            continue;
        };
        let emoji_id = emoji
            .get("emojiId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let is_custom = emoji
            .get("isCustomEmoji")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || emoji_id.contains('/');
        let shortcut = emoji
            .get("shortcuts")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                emoji
                    .get("searchTerms")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or(emoji_id);

        if !is_custom {
            let unicode = if !emoji_id.is_empty() {
                emoji_id
            } else {
                shortcut
            };
            text.push_str(unicode);
            char_cursor += unicode.chars().count();
            continue;
        }

        let image_url = best_thumbnail_url(emoji.pointer("/image/thumbnails"));
        let label = if shortcut.is_empty() {
            ":emote:"
        } else {
            shortcut
        };
        let label_chars = label.chars().count();
        if label_chars == 0 {
            continue;
        }
        let start = char_cursor;
        let end = char_cursor + label_chars - 1;
        text.push_str(label);
        char_cursor += label_chars;

        if let Some(url) = image_url {
            let id = if emoji_id.is_empty() {
                label.to_string()
            } else {
                emoji_id.to_string()
            };
            if let Some(existing) = emotes.iter_mut().find(|e| e.id == id && e.image_url == url) {
                existing.positions.push(EmoteSpan { start, end });
            } else {
                emotes.push(EmoteOccurrence {
                    id,
                    name: label.to_string(),
                    image_url: url,
                    scale_urls: None,
                    positions: vec![EmoteSpan { start, end }],
                    aspect_ratio: None,
                    source: Some(EmoteSource::Channel),
                    provider: None,
                    animated: None,
                    zero_width: None,
                    modifier: None,
                });
            }
        }
    }

    (text, emotes)
}

fn shift_emote_spans(emotes: &mut [EmoteOccurrence], delta: usize) {
    for emote in emotes {
        for span in &mut emote.positions {
            span.start += delta;
            span.end += delta;
        }
    }
}

fn parse_timestamp_usec(val: Option<&Value>) -> i64 {
    let usec = match val {
        Some(Value::String(s)) => s.parse::<u64>().ok(),
        Some(Value::Number(n)) => n.as_u64(),
        _ => None,
    };
    usec.and_then(|u| i64::try_from(u / 1_000).ok())
        .filter(|&ms| ms > 0)
        .unwrap_or_else(now_unix_ms)
}

fn extract_next_continuation(live_chat: &Value) -> (Option<String>, Option<String>, u64) {
    let Some(continuations) = live_chat.get("continuations").and_then(Value::as_array) else {
        return (None, None, DEFAULT_POLL_TIMEOUT_MS);
    };
    for entry in continuations.iter().take(16) {
        for key in [
            "invalidationContinuationData",
            "timedContinuationData",
            "reloadContinuationData",
            "liveChatReplayContinuationData",
        ] {
            if let Some(data) = entry.get(key)
                && let Some(token) = data
                    .get("continuation")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && s.len() <= 64 * 1024)
            {
                let click_tracking = data
                    .get("clickTrackingParams")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty() && s.len() <= 16 * 1024)
                    .map(str::to_string);
                let timeout_ms = data
                    .get("timeoutMs")
                    .and_then(Value::as_u64)
                    .unwrap_or(DEFAULT_POLL_TIMEOUT_MS)
                    .clamp(MIN_POLL_TIMEOUT_MS, MAX_POLL_TIMEOUT_MS);
                return (Some(token.to_string()), click_tracking, timeout_ms);
            }
        }
    }
    (None, None, DEFAULT_POLL_TIMEOUT_MS)
}

fn extract_initial_live_chat_continuation(html: &str) -> Option<(String, Option<String>)> {
    if let Some(initial_data_str) = extract_balanced_json_object(html, "ytInitialData")
        && let Ok(root) = serde_json::from_str::<Value>(initial_data_str)
        && let Some(live_chat) = root.pointer("/contents/liveChatRenderer")
    {
        // Prefer "Live Chat" (unfiltered, usually selected: false) over "Top Chat".
        if let Some(items) = live_chat
            .pointer("/header/liveChatHeaderRenderer/viewSelector/sortFilterSubMenuRenderer/subMenuItems")
            .and_then(Value::as_array)
        {
            for item in items {
                if item.get("selected").and_then(Value::as_bool) == Some(false)
                    && let Some(found) =
                        continuation_from_reload_object(item.get("continuation"))
                {
                    return Some(found);
                }
            }
            if let Some(second) = items.get(1)
                && let Some(found) = continuation_from_reload_object(second.get("continuation"))
            {
                return Some(found);
            }
            if let Some(first) = items.first()
                && let Some(found) = continuation_from_reload_object(first.get("continuation"))
            {
                return Some(found);
            }
        }

        let (next, click, _) = extract_next_continuation(live_chat);
        if let Some(token) = next {
            return Some((token, click));
        }
    }

    // Regex fallback (matches Leafyrino when ytInitialData layout shifts).
    if let Some(token) = capture_first(selected_false_reload_re(), html) {
        return Some((token, None));
    }
    let mut matches = reload_continuation_re()
        .captures_iter(html)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()));
    let first = matches.next();
    let second = matches.next();
    second.or(first).map(|t| (t, None))
}

fn continuation_from_reload_object(val: Option<&Value>) -> Option<(String, Option<String>)> {
    let obj = val?;
    for key in [
        "reloadContinuationData",
        "invalidationContinuationData",
        "timedContinuationData",
    ] {
        if let Some(data) = obj.get(key)
            && let Some(token) = data
                .get("continuation")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= 64 * 1024)
        {
            let click = data
                .get("clickTrackingParams")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= 16 * 1024)
                .map(str::to_string);
            return Some((token.to_string(), click));
        }
    }
    None
}

fn extract_merged_ytcfg(html: &str) -> Map<String, Value> {
    let mut merged = Map::new();
    let mut offset = 0usize;
    let mut scanned = 0usize;
    while scanned < 16 {
        let Some(rel) = html[offset..].find("ytcfg.set(") else {
            break;
        };
        let pos = offset + rel + "ytcfg.set(".len();
        offset = pos;
        scanned += 1;
        let Some(obj_str) = extract_balanced_json_object_from(html, pos) else {
            continue;
        };
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(obj_str) {
            for (k, v) in map {
                merged.insert(k, v);
            }
        }
    }
    merged
}

fn scrape_live_viewer_count(html: &str) -> Option<u64> {
    let mut offset = 0usize;
    let mut scanned = 0usize;
    while scanned < 32 {
        let Some(rel) = html[offset..].find("\"videoViewCountRenderer\"") else {
            break;
        };
        let pos = offset + rel + "\"videoViewCountRenderer\"".len();
        offset = pos;
        scanned += 1;
        let Some(obj_str) = extract_balanced_json_object_from(html, pos) else {
            continue;
        };
        if let Ok(renderer) = serde_json::from_str::<Value>(obj_str)
            && let Some(viewers) = parse_viewer_count_renderer(&renderer)
        {
            return Some(viewers);
        }
    }
    None
}

fn parse_viewer_count_renderer(renderer: &Value) -> Option<u64> {
    if !renderer
        .get("isLive")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return None;
    }
    if let Some(orig) = renderer.get("originalViewCount").and_then(Value::as_str)
        && let Some(n) = digits_to_u64(orig)
    {
        return Some(n);
    }
    if let Some(vc) = renderer.get("viewCount") {
        let text = extract_plain_text(vc);
        if let Some(n) = digits_to_u64(&text) {
            return Some(n);
        }
    }
    None
}

fn digits_to_u64(text: &str) -> Option<u64> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u64>().ok()
}

fn extract_plain_text(val: &Value) -> String {
    if let Some(simple) = val.get("simpleText").and_then(Value::as_str) {
        return simple.to_string();
    }
    if let Some(runs) = val.get("runs").and_then(Value::as_array) {
        let mut out = String::new();
        for run in runs.iter().take(MAX_RUNS_PER_MESSAGE) {
            if let Some(t) = run.get("text").and_then(Value::as_str) {
                out.push_str(t);
            }
        }
        return out;
    }
    String::new()
}

fn best_thumbnail_url(thumbnails_val: Option<&Value>) -> Option<String> {
    let arr = thumbnails_val?.as_array()?;
    let mut best: Option<(u64, String)> = None;
    for entry in arr.iter().take(16) {
        let Some(url) = entry.get("url").and_then(Value::as_str) else {
            continue;
        };
        if !is_trusted_youtube_image_url(url) {
            continue;
        }
        let w = entry.get("width").and_then(Value::as_u64).unwrap_or(1);
        let h = entry.get("height").and_then(Value::as_u64).unwrap_or(1);
        let area = w.saturating_mul(h);
        if best
            .as_ref()
            .is_none_or(|(best_area, _)| area >= *best_area)
        {
            best = Some((area, url.to_string()));
        }
    }
    best.map(|(_, url)| url)
}

pub fn is_trusted_youtube_image_url(raw: &str) -> bool {
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if url.scheme() != "https" {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host.ends_with(".ggpht.com")
        || host.ends_with(".googleusercontent.com")
        || host.ends_with(".ytimg.com")
        || host.ends_with(".gstatic.com")
}

fn extract_balanced_json_object<'a>(haystack: &'a str, marker: &str) -> Option<&'a str> {
    let idx = haystack.find(marker)?;
    extract_balanced_json_object_from(haystack, idx + marker.len())
}

fn extract_balanced_json_object_from(haystack: &str, from: usize) -> Option<&str> {
    let slice = haystack.get(from..)?;
    let brace_rel = slice.find('{')?;
    let start = from + brace_rel;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (rel_idx, ch) in haystack[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&haystack[start..=start + rel_idx]);
                }
            }
            _ => {}
        }
    }
    None
}

async fn read_bounded_body(resp: reqwest::Response, max_bytes: usize) -> Result<Vec<u8>, NetError> {
    if let Some(len) = resp.content_length()
        && len > max_bytes as u64
    {
        return Err(NetError::Protocol(format!(
            "YouTube response exceeded safety limit ({len} > {max_bytes} bytes)"
        )));
    }
    let mut stream = resp.bytes_stream();
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if chunk.len() > max_bytes.saturating_sub(out.len()) {
            return Err(NetError::Protocol(format!(
                "YouTube response exceeded safety limit ({max_bytes} bytes)"
            )));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

fn parse_retry_after_header(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let secs = headers
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()?;
    if secs == 0 {
        return None;
    }
    Some(Duration::from_secs(secs.clamp(1, MAX_RATE_LIMIT_SECS)))
}

fn extract_error_message(body: &[u8]) -> Option<String> {
    let parsed: Value = serde_json::from_slice(body).ok()?;
    parsed
        .pointer("/error/message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn json_scalar_to_string(val: &Value) -> Option<String> {
    match val {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub fn is_valid_video_id(s: &str) -> bool {
    s.len() == 11
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

pub fn is_valid_channel_id(s: &str) -> bool {
    s.len() == 24
        && s.starts_with("UC")
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn strip_ascii_prefix_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len()
        && s.is_char_boundary(prefix.len())
        && s[..prefix.len()].eq_ignore_ascii_case(prefix)
    {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn starts_with_ignore_case(s: &str, prefix: &str) -> bool {
    strip_ascii_prefix_ignore_case(s, prefix).is_some()
}

fn capture_first(re: &Regex, haystack: &str) -> Option<String> {
    re.captures(haystack)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .filter(|s| !s.is_empty())
}

fn canonical_video_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"rel="canonical"\s+href="https?://[^"]*/watch\?v=([A-Za-z0-9_-]{11})"#)
            .expect("valid canonical video regex")
    })
}

fn video_id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#""videoId":"([A-Za-z0-9_-]{11})""#).expect("valid videoId regex")
    })
}

fn channel_id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#""channelId":"(UC[A-Za-z0-9_-]{22})""#).expect("valid channelId regex")
    })
}

fn external_id_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#""externalId":"(UC[A-Za-z0-9_-]{22})""#).expect("valid externalId regex")
    })
}

fn owner_channel_name_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#""ownerChannelName":"([^"]+)""#).expect("valid ownerChannelName regex")
    })
}

fn channel_meta_title_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#""channelMetadataRenderer":\{"title":"([^"]+)""#)
            .expect("valid channelMetadataRenderer regex")
    })
}

fn innertube_api_key_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#""INNERTUBE_API_KEY":"([^"]+)""#).expect("valid api key regex"))
}

fn client_version_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#""INNERTUBE_CONTEXT_CLIENT_VERSION":"([^"]+)""#)
            .expect("valid client version regex")
    })
}

fn client_version_alt_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#""clientVersion":"([^"]+)""#).expect("valid alt client version regex")
    })
}

fn selected_false_reload_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#""selected":false,"continuation":\{"reloadContinuationData":\{"continuation":"([^"]+)""#,
        )
        .expect("valid selected false reload regex")
    })
}

fn reload_continuation_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#""reloadContinuationData":\{"continuation":"([^"]+)""#)
            .expect("valid reload continuation regex")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_youtube_source_handles_all_formats() {
        assert_eq!(
            parse_youtube_source("@MKBHD").unwrap(),
            (YouTubeSource::Handle("MKBHD".to_string()), false)
        );
        assert_eq!(
            parse_youtube_source("UCBJycsmduvYEL83R_U4JriQ").unwrap(),
            (
                YouTubeSource::Channel("UCBJycsmduvYEL83R_U4JriQ".to_string()),
                false
            )
        );
        assert_eq!(
            parse_youtube_source("https://www.youtube.com/watch?v=dQw4w9WgXcQ").unwrap(),
            (YouTubeSource::Video("dQw4w9WgXcQ".to_string()), false)
        );
        assert_eq!(
            parse_youtube_source("https://youtu.be/dQw4w9WgXcQ").unwrap(),
            (YouTubeSource::Video("dQw4w9WgXcQ".to_string()), false)
        );
        assert_eq!(
            parse_youtube_source("https://www.youtube.com/live/dQw4w9WgXcQ").unwrap(),
            (YouTubeSource::Video("dQw4w9WgXcQ".to_string()), false)
        );
        assert_eq!(
            parse_youtube_source("https://www.youtube.com/@SomeStreamer/live").unwrap(),
            (YouTubeSource::Handle("SomeStreamer".to_string()), false)
        );
        assert_eq!(
            parse_youtube_source("https://www.youtube.com/channel/UCBJycsmduvYEL83R_U4JriQ/live")
                .unwrap(),
            (
                YouTubeSource::Channel("UCBJycsmduvYEL83R_U4JriQ".to_string()),
                false
            )
        );
        // Bare 11-char ID is marked as video candidate with handle fallback.
        assert_eq!(
            parse_youtube_source("dQw4w9WgXcQ").unwrap(),
            (YouTubeSource::Video("dQw4w9WgXcQ".to_string()), true)
        );
        assert_eq!(
            parse_youtube_source("video:dQw4w9WgXcQ").unwrap(),
            (YouTubeSource::Video("dQw4w9WgXcQ".to_string()), false)
        );
        assert_eq!(
            parse_youtube_source("lofi_girl").unwrap(),
            (YouTubeSource::Handle("lofi_girl".to_string()), false)
        );
    }

    #[test]
    fn parse_public_live_page_extracts_live_metadata_and_viewers() {
        let html = r#"
        <html>
          <head>
            <link rel="canonical" href="https://www.youtube.com/watch?v=jfKfPfyJRdk">
          </head>
          <body>
            <script>
              var ytInitialPlayerResponse = {
                "videoDetails": {
                  "videoId": "jfKfPfyJRdk",
                  "title": "lofi hip hop radio",
                  "channelId": "UCSJ4gkVC6NrvII8umztf0Ow",
                  "author": "Lofi Girl",
                  "isLive": true,
                  "isLiveContent": true
                },
                "microformat": {
                  "playerMicroformatRenderer": {
                    "liveBroadcastDetails": { "isLiveNow": true }
                  }
                }
              };
              var ytInitialData = {
                "videoViewCountRenderer": {
                  "originalViewCount": "24310",
                  "isLive": true
                }
              };
            </script>
          </body>
        </html>
        "#;

        let state = parse_public_live_page(html);
        assert!(state.valid);
        assert!(state.is_live_now);
        assert!(state.has_live_content);
        assert_eq!(state.video_id.as_deref(), Some("jfKfPfyJRdk"));
        assert_eq!(
            state.channel_id.as_deref(),
            Some("UCSJ4gkVC6NrvII8umztf0Ow")
        );
        assert_eq!(state.author.as_deref(), Some("Lofi Girl"));
        assert_eq!(state.title, "lofi hip hop radio");
        assert_eq!(state.concurrent_viewers, Some(24_310));
    }

    #[test]
    fn parse_public_live_page_handles_login_required_stripped_player_response() {
        let html = r#"
        <html>
          <head><link rel="canonical" href="undefined"></head>
          <body>
            <script>
              var ytInitialPlayerResponse = {
                "playabilityStatus": { "status": "LOGIN_REQUIRED", "reason": "Sign in to confirm you're not a bot" }
              };
              var ytInitialData = {
                "sidebar": { "videoId": "S-4hwfyK-XQ" },
                "currentVideoEndpoint": {
                  "watchEndpoint": { "videoId": "4t4AQ15yj1M" }
                },
                "contents": {
                  "videoPrimaryInfoRenderer": {
                    "title": { "runs": [{ "text": "christmas lofi radio" }] },
                    "viewCount": {
                      "videoViewCountRenderer": {
                        "originalViewCount": "2139",
                        "isLive": true
                      }
                    }
                  },
                  "videoOwnerRenderer": {
                    "title": { "runs": [{ "text": "Lofi Girl" }] },
                    "navigationEndpoint": {
                      "browseEndpoint": { "browseId": "UCSJ4gkVC6NrvII8umztf0Ow" }
                    }
                  }
                }
              };
            </script>
          </body>
        </html>
        "#;

        let state = parse_public_live_page(html);
        assert!(state.valid);
        assert!(state.is_live_now);
        assert_eq!(state.video_id.as_deref(), Some("4t4AQ15yj1M"));
        assert_eq!(
            state.channel_id.as_deref(),
            Some("UCSJ4gkVC6NrvII8umztf0Ow")
        );
        assert_eq!(state.author.as_deref(), Some("Lofi Girl"));
        assert_eq!(state.title, "christmas lofi radio");
        assert_eq!(state.concurrent_viewers, Some(2_139));
    }

    #[test]
    fn parse_live_chat_bootstrap_prefers_live_chat_over_top_chat() {
        let html = r#"
        <html><script>
          ytcfg.set({"INNERTUBE_API_KEY":"AIzaTestKey123","INNERTUBE_CONTEXT_CLIENT_NAME":1,"INNERTUBE_CLIENT_VERSION":"2.20260101.00.00","VISITOR_DATA":"CgtTestVisitor","INNERTUBE_CONTEXT":{"client":{"clientName":"WEB","clientVersion":"2.20260101.00.00","visitorData":"CgtTestVisitor"}}});
          window["ytInitialData"] = {
            "contents": {
              "liveChatRenderer": {
                "header": {
                  "liveChatHeaderRenderer": {
                    "viewSelector": {
                      "sortFilterSubMenuRenderer": {
                        "subMenuItems": [
                          {
                            "title": "Top chat",
                            "selected": true,
                            "continuation": {
                              "reloadContinuationData": {
                                "continuation": "TOP_CHAT_TOKEN"
                              }
                            }
                          },
                          {
                            "title": "Live chat",
                            "selected": false,
                            "continuation": {
                              "reloadContinuationData": {
                                "continuation": "LIVE_CHAT_ALL_TOKEN",
                                "clickTrackingParams": "CTP_LIVE"
                              }
                            }
                          }
                        ]
                      }
                    }
                  }
                }
              }
            }
          };
        </script></html>
        "#;

        let boot = parse_live_chat_bootstrap(html).unwrap();
        assert_eq!(boot.api_key, "AIzaTestKey123");
        assert_eq!(boot.client_name, "1");
        assert_eq!(boot.client_version, "2.20260101.00.00");
        assert_eq!(boot.visitor_data.as_deref(), Some("CgtTestVisitor"));
        assert_eq!(boot.continuation, "LIVE_CHAT_ALL_TOKEN");
        assert_eq!(boot.click_tracking_params.as_deref(), Some("CTP_LIVE"));
    }

    #[test]
    fn normalizer_parses_text_custom_emotes_badges_superchat_and_deletions() {
        let payload = json!({
            "continuationContents": {
                "liveChatContinuation": {
                    "continuations": [{
                        "invalidationContinuationData": {
                            "continuation": "NEXT_CONT",
                            "timeoutMs": 1200
                        }
                    }],
                    "actions": [
                        {
                            "addChatItemAction": {
                                "item": {
                                    "liveChatTextMessageRenderer": {
                                        "id": "msg-1",
                                        "timestampUsec": "1735700000123000",
                                        "authorName": { "simpleText": "Alice" },
                                        "authorExternalChannelId": "UCAuthor1111111111111111",
                                        "authorPhoto": {
                                            "thumbnails": [{ "url": "https://yt3.ggpht.com/avatar.jpg", "width": 32, "height": 32 }]
                                        },
                                        "authorBadges": [
                                            { "liveChatAuthorBadgeRenderer": { "icon": { "iconType": "MODERATOR" }, "tooltip": "Moderator" } },
                                            { "liveChatAuthorBadgeRenderer": { "customThumbnail": { "thumbnails": [{ "url": "https://yt3.ggpht.com/member.png", "width": 16, "height": 16 }] }, "tooltip": "Member (1 year)" } }
                                        ],
                                        "message": {
                                            "runs": [
                                                { "text": "Hi " },
                                                {
                                                    "emoji": {
                                                        "emojiId": "UC123/custom_wave",
                                                        "isCustomEmoji": true,
                                                        "shortcuts": [":wave:"],
                                                        "image": {
                                                            "thumbnails": [{ "url": "https://yt3.ggpht.com/wave.png", "width": 48, "height": 48 }]
                                                        }
                                                    }
                                                },
                                                { "text": "!" }
                                            ]
                                        }
                                    }
                                }
                            }
                        },
                        {
                            "addChatItemAction": {
                                "item": {
                                    "liveChatPaidMessageRenderer": {
                                        "id": "sc-1",
                                        "timestampUsec": "1735700001000000",
                                        "authorName": { "simpleText": "Bob" },
                                        "authorExternalChannelId": "UCAuthor2222222222222222",
                                        "purchaseAmountText": { "simpleText": "$10.00" },
                                        "message": { "runs": [{ "text": "Great stream!" }] }
                                    }
                                }
                            }
                        },
                        {
                            "markChatItemAsDeletedAction": {
                                "targetItemId": "msg-1"
                            }
                        },
                        {
                            "markChatItemsByAuthorAsDeletedAction": {
                                "externalChannelId": "UCBadUser111111111111111"
                            }
                        }
                    ]
                }
            }
        });

        let mut norm = InnertubeChatNormalizer::new("@LofiGirl".to_string());
        let (batch, meta) = norm.normalize_page(&payload);
        assert_eq!(meta.next_continuation.as_deref(), Some("NEXT_CONT"));
        assert_eq!(meta.timeout_ms, 1200);
        assert!(!meta.ended);

        assert_eq!(batch.messages.len(), 2);
        let first = &batch.messages[0];
        assert_eq!(first.id, "youtube:msg-1");
        assert_eq!(first.channel_id, "@LofiGirl");
        assert_eq!(first.text, "Hi :wave:!");
        assert_eq!(first.author.badges.len(), 2);
        assert_eq!(first.author.badges[0].badge_type, "moderator");
        assert_eq!(
            first.author.badges[1].image_url.as_deref(),
            Some("https://yt3.ggpht.com/member.png")
        );
        assert_eq!(first.emotes.len(), 1);
        assert_eq!(first.emotes[0].name, ":wave:");
        assert_eq!(
            first.emotes[0].positions,
            vec![EmoteSpan { start: 3, end: 8 }]
        );

        let sc_msg = &batch.messages[1];
        assert_eq!(sc_msg.text, "[Super Chat $10.00] Great stream!");
        assert_eq!(
            sc_msg.metadata.as_ref().and_then(|m| m.highlighted),
            Some(true)
        );

        assert_eq!(batch.events.len(), 1);
        assert_eq!(batch.events[0].kind, NormalizedEventKind::Superchat);

        assert_eq!(batch.moderation.len(), 2);
        assert_eq!(batch.moderation[0].action, ModerationAction::DeleteMessage);
        assert_eq!(
            batch.moderation[0].message_id.as_deref(),
            Some("youtube:msg-1")
        );
        assert_eq!(batch.moderation[1].action, ModerationAction::Ban);
        assert_eq!(
            batch.moderation[1].target_user_id.as_deref(),
            Some("UCBadUser111111111111111")
        );

        // Deduplication: re-normalizing the exact same payload emits no duplicate messages/events.
        let (dup_batch, _) = norm.normalize_page(&payload);
        assert!(dup_batch.messages.is_empty());
        assert!(dup_batch.events.is_empty());
    }
}
