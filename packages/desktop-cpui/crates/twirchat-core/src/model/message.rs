use std::borrow::Cow;
use std::collections::HashMap;

use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::platform::Platform;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatBadge {
    pub id: String,
    #[serde(rename = "type")]
    pub badge_type: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmoteSpan {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmoteSource {
    Channel,
    SevenTv,
    Collectibles,
    Global,
    Bttv,
    Ffz,
    Personal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmoteProvider {
    Twitch,
    SevenTv,
    Bttv,
    Ffz,
}

impl EmoteProvider {
    pub const ALL: [EmoteProvider; 4] = [
        EmoteProvider::Twitch,
        EmoteProvider::SevenTv,
        EmoteProvider::Bttv,
        EmoteProvider::Ffz,
    ];
}

/// Concrete inline emote asset scale selected after applying display DPI, emote height,
/// and per-provider user scale preferences.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InlineEmoteScale {
    Scale1x,
    Scale2x,
}

/// Multi-resolution asset URLs for an emote (`1x`, `2x`, and `4x`/`3x` hover preview).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmoteScaleUrls {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_1x: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_2x: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url_4x: Option<String>,
}

impl EmoteScaleUrls {
    pub fn is_empty(&self) -> bool {
        self.url_1x.is_none() && self.url_2x.is_none() && self.url_4x.is_none()
    }

    /// Selects the best available URL for inline rendering at `scale` with clean tier fallbacks.
    pub fn url_for_inline(&self, scale: InlineEmoteScale) -> Option<&str> {
        match scale {
            InlineEmoteScale::Scale1x => self
                .url_1x
                .as_deref()
                .filter(|s| !s.is_empty())
                .or_else(|| self.url_2x.as_deref().filter(|s| !s.is_empty()))
                .or_else(|| self.url_4x.as_deref().filter(|s| !s.is_empty())),
            InlineEmoteScale::Scale2x => self
                .url_2x
                .as_deref()
                .filter(|s| !s.is_empty())
                .or_else(|| self.url_4x.as_deref().filter(|s| !s.is_empty()))
                .or_else(|| self.url_1x.as_deref().filter(|s| !s.is_empty())),
        }
    }

    /// Selects the highest available resolution URL for hover tooltip previews (`4x`/`3x` -> `2x` -> `1x`).
    pub fn url_for_hover(&self) -> Option<&str> {
        self.url_4x
            .as_deref()
            .filter(|s| !s.is_empty())
            .or_else(|| self.url_2x.as_deref().filter(|s| !s.is_empty()))
            .or_else(|| self.url_1x.as_deref().filter(|s| !s.is_empty()))
    }
}

/// Infers an emote provider from explicit metadata or CDN URL when available.
/// Returns `None` for non-standard platform emotes (e.g. Kick / VK Play) that do not belong
/// to the 4 scale-configurable providers.
pub fn infer_emote_provider_opt(
    provider: Option<EmoteProvider>,
    source: Option<EmoteSource>,
    image_url: &str,
) -> Option<EmoteProvider> {
    if let Some(p) = provider {
        return Some(p);
    }
    if matches!(source, Some(EmoteSource::SevenTv | EmoteSource::Personal))
        || image_url.contains("7tv.")
    {
        return Some(EmoteProvider::SevenTv);
    }
    if source == Some(EmoteSource::Bttv) || image_url.contains("betterttv.") {
        return Some(EmoteProvider::Bttv);
    }
    if source == Some(EmoteSource::Ffz) || image_url.contains("frankerfacez.") {
        return Some(EmoteProvider::Ffz);
    }
    if image_url.contains("jtvnw.net/emoticons/") {
        return Some(EmoteProvider::Twitch);
    }
    None
}

fn derive_provider_scale_url(
    image_url: &str,
    target_inline: Option<InlineEmoteScale>,
) -> Option<String> {
    let (prefix, tail) = image_url.rsplit_once('/')?;

    if prefix.starts_with("https://static-cdn.jtvnw.net/emoticons/v2/")
        && matches!(tail, "1.0" | "2.0" | "3.0")
    {
        let target = match target_inline {
            Some(InlineEmoteScale::Scale1x) => "1.0",
            Some(InlineEmoteScale::Scale2x) => "2.0",
            None => "3.0",
        };
        if tail == target {
            return None;
        }
        return Some(format!("{prefix}/{target}"));
    }

    if prefix.starts_with("https://cdn.betterttv.net/emote/")
        && let Some((cur, ext)) = split_scale_filename(tail, &["1x", "2x", "3x"])
    {
        let target = match target_inline {
            Some(InlineEmoteScale::Scale1x) => "1x",
            Some(InlineEmoteScale::Scale2x) => "2x",
            None => "3x",
        };
        if cur == target {
            return None;
        }
        return Some(format!("{prefix}/{target}{ext}"));
    }

    if (prefix.starts_with("https://cdn.7tv.app/emote/")
        || prefix.starts_with("https://cdn.7tv.io/emote/"))
        && let Some((cur, ext)) = split_scale_filename(tail, &["1x", "2x", "3x", "4x"])
        && !ext.is_empty()
    {
        let target = match target_inline {
            Some(InlineEmoteScale::Scale1x) => "1x",
            Some(InlineEmoteScale::Scale2x) => "2x",
            None => "4x",
        };
        if cur == target {
            return None;
        }
        return Some(format!("{prefix}/{target}{ext}"));
    }

    None
}

fn split_scale_filename<'a>(
    filename: &'a str,
    scales: &[&'static str],
) -> Option<(&'static str, &'a str)> {
    for &scale in scales {
        if let Some(ext) = filename.strip_prefix(scale)
            && (ext.is_empty()
                || ext.eq_ignore_ascii_case(".webp")
                || ext.eq_ignore_ascii_case(".gif")
                || ext.eq_ignore_ascii_case(".png"))
        {
            return Some((scale, ext));
        }
    }
    None
}

/// Resolves the inline emote URL for `scale` using explicit `scale_urls` when present,
/// falling back to deterministic CDN scale rewrites for legacy entries without `scale_urls`.
pub fn resolve_emote_inline_url<'a>(
    image_url: &'a str,
    scale_urls: Option<&'a EmoteScaleUrls>,
    scale: InlineEmoteScale,
) -> Cow<'a, str> {
    if let Some(urls) = scale_urls
        && let Some(url) = urls.url_for_inline(scale)
    {
        return Cow::Borrowed(url);
    }
    if let Some(rewritten) = derive_provider_scale_url(image_url, Some(scale)) {
        return Cow::Owned(rewritten);
    }
    Cow::Borrowed(image_url)
}

/// Resolves the high-resolution (`4x`/`3x`) hover preview URL using explicit `scale_urls`
/// when present, falling back to deterministic CDN rewrites for legacy entries.
pub fn resolve_emote_hover_url<'a>(
    image_url: &'a str,
    scale_urls: Option<&'a EmoteScaleUrls>,
) -> Cow<'a, str> {
    if let Some(urls) = scale_urls
        && let Some(url) = urls.url_for_hover()
    {
        return Cow::Borrowed(url);
    }
    if let Some(rewritten) = derive_provider_scale_url(image_url, None) {
        return Cow::Owned(rewritten);
    }
    Cow::Borrowed(image_url)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmoteOccurrence {
    pub id: String,
    pub name: String,
    pub image_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale_urls: Option<Box<EmoteScaleUrls>>,
    #[serde(default)]
    pub positions: Vec<EmoteSpan>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<EmoteSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<EmoteProvider>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero_width: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modifier: Option<bool>,
}

impl EmoteOccurrence {
    pub fn effective_provider(&self) -> Option<EmoteProvider> {
        infer_emote_provider_opt(self.provider, self.source, &self.image_url)
    }

    pub fn inline_url(&self, scale: InlineEmoteScale) -> Cow<'_, str> {
        resolve_emote_inline_url(&self.image_url, self.scale_urls.as_deref(), scale)
    }

    pub fn hover_preview_url(&self) -> Cow<'_, str> {
        resolve_emote_hover_url(&self.image_url, self.scale_urls.as_deref())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeKind {
    Sub,
    Resub,
    GiftSub,
    CommunityGift,
    Raid,
    RewardGift,
    Moderation,
    Modiversary,
    WatchStreak,
    Join,
    Part,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwitchChatNotice {
    pub kind: NoticeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SevenTvSystemAction {
    Added,
    Removed,
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedChatMetadata {
    pub source_channel_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_message_id: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_message: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub returning_chatter: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub highlighted: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bits: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub announcement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub twitch_notice: Option<TwitchChatNotice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seven_tv_action: Option<SevenTvSystemAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription_months: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reward_cost: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<HashMap<String, bool>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_detection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared_chat: Option<SharedChatMetadata>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyParentAuthor {
    pub id: String,
    pub username: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyReference {
    pub parent_message_id: String,
    pub parent_message_text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_root_message_id: Option<String>,
    pub parent_author: ReplyParentAuthor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageDeliveryState {
    Pending,
    Confirmed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageDelivery {
    pub state: MessageDeliveryState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatAuthor {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
    #[serde(default)]
    pub badges: Vec<ChatBadge>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageKind {
    Message,
    Action,
    System,
}

impl MessageKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            MessageKind::Message => "message",
            MessageKind::Action => "action",
            MessageKind::System => "system",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "action" => MessageKind::Action,
            "system" => MessageKind::System,
            _ => MessageKind::Message,
        }
    }
}

/// Threshold above which a Unix timestamp is in microseconds rather than milliseconds
/// (`100_000_000_000_000` ms ≈ year 5138 AD, while 16-digit microsecond timestamps since 2001
/// are `>= 1_000_000_000_000_000`).
pub const MICROSECOND_TIMESTAMP_THRESHOLD: i64 = 100_000_000_000_000;

/// Threshold above which a Unix timestamp is in nanoseconds rather than microseconds
/// (`100_000_000_000_000_000` µs ≈ year 5138 AD, while 19-digit nanosecond timestamps since 2001
/// are `>= 1_000_000_000_000_000_000`).
pub const NANOSECOND_TIMESTAMP_THRESHOLD: i64 = 100_000_000_000_000_000;

/// Normalizes a Unix timestamp to milliseconds when legacy rows or external inputs provide
/// microseconds (16 digits) or nanoseconds (19 digits). Millisecond timestamps and small
/// synthetic timestamps are returned unchanged.
pub const fn normalize_unix_timestamp_ms(ts: i64) -> i64 {
    if ts >= NANOSECOND_TIMESTAMP_THRESHOLD {
        ts / 1_000_000
    } else if ts >= MICROSECOND_TIMESTAMP_THRESHOLD {
        ts / 1_000
    } else {
        ts
    }
}

fn serialize_timestamp_ms<S>(ts_ms: &i64, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    serializer.serialize_i64(*ts_ms)
}

fn deserialize_timestamp_ms<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum RawTimestamp {
        Millis(i64),
        Float(f64),
        Iso(String),
    }

    match RawTimestamp::deserialize(deserializer)? {
        RawTimestamp::Millis(ms) => Ok(normalize_unix_timestamp_ms(ms)),
        RawTimestamp::Float(ms) => Ok(normalize_unix_timestamp_ms(ms.round() as i64)),
        RawTimestamp::Iso(s) => {
            if let Ok(ms) = s.parse::<i64>() {
                return Ok(normalize_unix_timestamp_ms(ms));
            }
            DateTime::parse_from_rfc3339(&s)
                .map(|dt| dt.timestamp_millis())
                .map_err(serde::de::Error::custom)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedChatMessage {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_twitch_echo_id: Option<String>,
    pub platform: Platform,
    pub channel_id: String,
    pub author: ChatAuthor,
    pub text: String,
    #[serde(default)]
    pub emotes: Vec<EmoteOccurrence>,
    #[serde(
        rename = "timestamp",
        serialize_with = "serialize_timestamp_ms",
        deserialize_with = "deserialize_timestamp_ms"
    )]
    pub timestamp_ms: i64,
    #[serde(rename = "type")]
    pub kind: MessageKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<MessageMetadata>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<ReplyReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<MessageDelivery>,
}

impl NormalizedChatMessage {
    pub fn identity_key(&self) -> String {
        chat_message_identity(self.platform, &self.channel_id, &self.id)
    }

    pub fn timestamp_utc(&self) -> Option<DateTime<Utc>> {
        Utc.timestamp_millis_opt(self.timestamp_ms).single()
    }
}

pub fn chat_message_identity(platform: Platform, channel_id: &str, message_id: &str) -> String {
    let channel = platform.normalize_channel_id(channel_id);
    format!(
        "{}:{}:{}:{}",
        platform.as_str(),
        channel.len(),
        channel,
        message_id
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModerationAction {
    DeleteMessage,
    Timeout,
    Ban,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModerationOutcome {
    pub platform: Platform,
    pub channel_id: String,
    pub action: ModerationAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_user_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NormalizedEventKind {
    Follow,
    Sub,
    Resub,
    GiftSub,
    Raid,
    Host,
    Bits,
    Superchat,
    Membership,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventUser {
    pub id: String,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizedEvent {
    pub id: String,
    pub platform: Platform,
    #[serde(rename = "type")]
    pub kind: NormalizedEventKind,
    pub user: EventUser,
    #[serde(default)]
    pub data: HashMap<String, serde_json::Value>,
    #[serde(
        rename = "timestamp",
        serialize_with = "serialize_timestamp_ms",
        deserialize_with = "deserialize_timestamp_ms"
    )]
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomState {
    #[serde(default)]
    pub slow_seconds: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub followers_only_minutes: Option<u32>,
    #[serde(default)]
    pub subscribers_only: bool,
    #[serde(default)]
    pub emote_only: bool,
    #[serde(default)]
    pub unique_chat: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamStatus {
    pub platform: Platform,
    pub channel_id: String,
    pub is_live: bool,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub viewer_count: Option<u64>,
}
