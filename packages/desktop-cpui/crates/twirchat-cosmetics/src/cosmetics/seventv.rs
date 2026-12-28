use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex, Semaphore, mpsc};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::{debug, info, warn};

use crate::config::{DEFAULT_SEVENTV_API_URL, DEFAULT_SEVENTV_EVENTS_WS_URL};
use crate::cosmetics::paint::{
    CosmeticPaint, CosmeticPaintLayer, MAX_PAINT_LAYERS, MAX_PAINT_SHADOW_BLUR, MAX_PAINT_SHADOWS,
    PaintShadow, PaintStop,
};
use crate::model::{
    ChatAuthor, ChatBadge, EmoteCatalogEntry, EmoteOccurrence, EmoteProvider, EmoteScaleUrls,
    EmoteSource, EmoteSpan, InlineEmoteScale, MessageKind, MessageMetadata, NormalizedChatMessage,
    Platform, SevenTvSystemAction,
};

const COSMETICS_POSITIVE_TTL: Duration = Duration::from_secs(600);
const COSMETICS_NEGATIVE_TTL: Duration = Duration::from_secs(60);
const COSMETICS_CACHE_CAPACITY: usize = 500;
const COSMETICS_MAX_CONCURRENT: usize = 4;
const MAX_COSMETICS_RESPONSE_BYTES: usize = 1_000_000;
const DEFAULT_HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const BASE_RECONNECT_DELAY_MS: u64 = 1_000;
const MAX_RECONNECT_DELAY_MS: u64 = 30_000;

pub const SEVENTV_COSMETICS_QUERY: &str = r#"query DesktopCosmetics($platform: Platform!, $platformId: String!) {
  users {
    userByConnection(platform: $platform, platformId: $platformId) {
      id
      personalEmoteSet { id }
      style {
        activeBadge { id name description images { url scale frameCount } }
        activePaint {
          id
          name
          data {
            layers {
              opacity
              ty {
                __typename
                ... on PaintLayerTypeSingleColor { color { hex } }
                ... on PaintLayerTypeLinearGradient { angle repeating stops { at color { hex } } }
                ... on PaintLayerTypeRadialGradient { shape repeating stops { at color { hex } } }
                ... on PaintLayerTypeImage { images { url scale frameCount } }
              }
            }
            shadows { color { hex } offsetX offsetY blur }
          }
        }
      }
    }
  }
}"#;

pub const SEVENTV_COSMETICS_INVENTORY_QUERY: &str = r#"query DesktopCosmeticsWithInventory($platform: Platform!, $platformId: String!) {
  users {
    userByConnection(platform: $platform, platformId: $platformId) {
      id
      personalEmoteSet { id }
      style {
        activeBadge { id name description images { url scale frameCount } }
        activePaint {
          id
          name
          data {
            layers {
              opacity
              ty {
                __typename
                ... on PaintLayerTypeSingleColor { color { hex } }
                ... on PaintLayerTypeLinearGradient { angle repeating stops { at color { hex } } }
                ... on PaintLayerTypeRadialGradient { shape repeating stops { at color { hex } } }
                ... on PaintLayerTypeImage { images { url scale frameCount } }
              }
            }
            shadows { color { hex } offsetX offsetY blur }
          }
        }
      }
      inventory(includeInaccessible: false) {
        badges {
          accessible
          to {
            badgeId
            badge { id name description images { url scale frameCount } }
          }
        }
      }
    }
  }
}"#;

#[derive(Debug, thiserror::Error)]
pub enum SevenTvError {
    #[error("HTTP request failed: {0}")]
    Http(String),
    #[error("HTTP status {0}")]
    HttpStatus(u16),
    #[error("response body too large")]
    TooLarge,
    #[error("invalid JSON payload: {0}")]
    InvalidJson(String),
    #[error("GraphQL error: {0}")]
    GraphQl(String),
    #[error("unsupported platform for 7TV: {0}")]
    UnsupportedPlatform(Platform),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CosmeticsLookupStatus {
    Available,
    NotFound,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SevenTvUserCosmetics {
    pub seven_tv_user_id: Option<String>,
    pub personal_emote_set_id: Option<String>,
    pub badges: Vec<ChatBadge>,
    pub inventory_badges: Vec<ChatBadge>,
    pub paint: Option<CosmeticPaint>,
    pub lookup_status: CosmeticsLookupStatus,
}

impl Default for SevenTvUserCosmetics {
    fn default() -> Self {
        Self {
            seven_tv_user_id: None,
            personal_emote_set_id: None,
            badges: Vec::new(),
            inventory_badges: Vec::new(),
            paint: None,
            lookup_status: CosmeticsLookupStatus::NotFound,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SevenTvChannelLookup {
    pub seven_tv_user_id: Option<String>,
    pub active_emote_set_id: Option<String>,
    pub active_emote_set_name: Option<String>,
    pub personal_emote_set_id: Option<String>,
    pub emotes: Vec<EmoteCatalogEntry>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SevenTvSystemNoticeKind {
    Added {
        emote: EmoteCatalogEntry,
    },
    Removed {
        emote: EmoteCatalogEntry,
    },
    Updated {
        emote: EmoteCatalogEntry,
        old_alias: String,
    },
    SetChanged {
        new_set_id: String,
        set_name: String,
    },
    SetRenamed {
        old_name: String,
        new_name: String,
    },
    SetDeleted {
        set_name: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SevenTvSystemNotice {
    pub platform: Platform,
    pub channel_id: String,
    pub actor_name: Option<String>,
    pub kind: SevenTvSystemNoticeKind,
}

impl SevenTvSystemNotice {
    pub fn to_chat_message(&self, message_id: String, timestamp_ms: i64) -> NormalizedChatMessage {
        let seven_tv_action = match &self.kind {
            SevenTvSystemNoticeKind::Added { .. } => SevenTvSystemAction::Added,
            SevenTvSystemNoticeKind::Removed { .. } => SevenTvSystemAction::Removed,
            SevenTvSystemNoticeKind::Updated { .. }
            | SevenTvSystemNoticeKind::SetChanged { .. }
            | SevenTvSystemNoticeKind::SetRenamed { .. }
            | SevenTvSystemNoticeKind::SetDeleted { .. } => SevenTvSystemAction::Changed,
        };

        let actor_suffix = self
            .actor_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|a| format!(" by {a}"))
            .unwrap_or_default();

        let (text, emotes) = match &self.kind {
            SevenTvSystemNoticeKind::Added { emote } => {
                let prefix = format!("7TV emote {} ", emote.name);
                let placeholder = format!(":{}:", emote.name);
                let start = prefix.chars().count();
                let end = start + placeholder.chars().count().saturating_sub(1);
                let text = format!("{prefix}{placeholder} was added{actor_suffix}");
                let occ = emote_occurrence_from_entry(emote, EmoteSpan { start, end });
                (text, vec![occ])
            }
            SevenTvSystemNoticeKind::Removed { emote } => {
                let prefix = format!("7TV emote {} ", emote.name);
                let placeholder = format!(":{}:", emote.name);
                let start = prefix.chars().count();
                let end = start + placeholder.chars().count().saturating_sub(1);
                let text = format!("{prefix}{placeholder} was removed{actor_suffix}");
                let occ = emote_occurrence_from_entry(emote, EmoteSpan { start, end });
                (text, vec![occ])
            }
            SevenTvSystemNoticeKind::Updated { emote, old_alias } => {
                let prefix = format!("7TV emote {} ", emote.name);
                let placeholder = format!(":{}:", emote.name);
                let start = prefix.chars().count();
                let end = start + placeholder.chars().count().saturating_sub(1);
                let text =
                    format!("{prefix}{placeholder} was renamed (was {old_alias}){actor_suffix}");
                let occ = emote_occurrence_from_entry(emote, EmoteSpan { start, end });
                (text, vec![occ])
            }
            SevenTvSystemNoticeKind::SetChanged { set_name, .. } => (
                format!("7TV active emote set changed to \"{set_name}\"{actor_suffix}"),
                Vec::new(),
            ),
            SevenTvSystemNoticeKind::SetRenamed { old_name, new_name } => (
                format!(
                    "7TV emote set renamed from \"{old_name}\" to \"{new_name}\"{actor_suffix}"
                ),
                Vec::new(),
            ),
            SevenTvSystemNoticeKind::SetDeleted { set_name } => (
                format!("7TV emote set \"{set_name}\" was deleted{actor_suffix}"),
                Vec::new(),
            ),
        };

        NormalizedChatMessage {
            id: message_id,
            local_twitch_echo_id: None,
            platform: self.platform,
            channel_id: self.channel_id.clone(),
            author: ChatAuthor {
                id: "7tv-system".to_string(),
                username: Some("7TV".to_string()),
                display_name: "7TV".to_string(),
                color: Some("#6441a5".to_string()),
                avatar_url: None,
                badges: Vec::new(),
            },
            text,
            emotes,
            timestamp_ms,
            kind: MessageKind::System,
            metadata: Some(MessageMetadata {
                seven_tv_action: Some(seven_tv_action),
                ..Default::default()
            }),
            reply: None,
            delivery: None,
        }
    }
}

fn emote_occurrence_from_entry(entry: &EmoteCatalogEntry, span: EmoteSpan) -> EmoteOccurrence {
    EmoteOccurrence {
        id: entry.id.clone(),
        name: entry.name.clone(),
        image_url: entry.image_url.clone(),
        scale_urls: entry.scale_urls.clone(),
        positions: vec![span],
        aspect_ratio: entry.aspect_ratio,
        source: Some(EmoteSource::SevenTv),
        provider: Some(EmoteProvider::SevenTv),
        animated: Some(entry.animated),
        zero_width: Some(entry.zero_width),
        modifier: Some(false),
    }
}

fn clamp_aspect(width: Option<f64>, height: Option<f64>) -> f32 {
    match (width, height) {
        (Some(w), Some(h)) if w.is_finite() && h.is_finite() && h > 0.0 => {
            ((w / h) as f32).clamp(0.1, 10.0)
        }
        _ => 1.0,
    }
}

fn normalize_https(raw: &str) -> Option<String> {
    if let Some(rest) = raw.strip_prefix("//") {
        Some(format!("https://{rest}"))
    } else if raw.starts_with("https://") || raw.starts_with("http://") {
        Some(raw.to_string())
    } else {
        None
    }
}

fn is_safe_seventv_cdn_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://cdn.7tv.app/") || lower.starts_with("https://cdn.7tv.io/")
}

fn parse_paint_hex(val: Option<&Value>) -> String {
    let hex = val
        .and_then(|v| v.get("hex"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let body = hex.strip_prefix('#').unwrap_or("");
    if (body.len() == 6 || body.len() == 8) && body.bytes().all(|b| b.is_ascii_hexdigit()) {
        hex.to_string()
    } else {
        "#ffffff".to_string()
    }
}

#[derive(Deserialize)]
struct SevenTvFileWire {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    height: Option<f64>,
}

#[derive(Deserialize)]
struct SevenTvHostWire {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    files: Vec<SevenTvFileWire>,
}

#[derive(Deserialize)]
struct SevenTvEmoteDataWire {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    flags: u64,
    #[serde(default)]
    animated: bool,
    #[serde(default)]
    host: Option<SevenTvHostWire>,
}

#[derive(Deserialize)]
struct SevenTvActiveEmoteWire {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    flags: u64,
    #[serde(default)]
    data: Option<SevenTvEmoteDataWire>,
}

#[derive(Deserialize)]
struct SevenTvEmoteSetWire {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    emotes: Vec<SevenTvActiveEmoteWire>,
}

#[derive(Deserialize)]
struct SevenTvUserEmoteSetMetaWire {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    flags: u64,
}

#[derive(Deserialize)]
struct SevenTvUserObjWire {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    emote_sets: Vec<SevenTvUserEmoteSetMetaWire>,
}

#[derive(Deserialize)]
struct SevenTvChannelUserResponseWire {
    #[serde(default)]
    user: Option<SevenTvUserObjWire>,
    #[serde(default)]
    emote_set: Option<SevenTvEmoteSetWire>,
}

fn is_seventv_avif(file: &SevenTvFileWire) -> bool {
    file.format
        .as_deref()
        .is_some_and(|fmt| fmt.eq_ignore_ascii_case("AVIF"))
        || file
            .name
            .as_deref()
            .is_some_and(|n| n.to_ascii_lowercase().ends_with(".avif"))
}

fn pick_seventv_file<'a>(
    files: &'a [SevenTvFileWire],
    preferred_scales: &[&str],
) -> Option<&'a SevenTvFileWire> {
    for &scale in preferred_scales {
        for ext in [".webp", ".gif", ".png"] {
            if let Some(found) = files.iter().find(|f| {
                f.name.as_deref().is_some_and(|name| {
                    name.len() == scale.len() + ext.len()
                        && name[..scale.len()].eq_ignore_ascii_case(scale)
                        && name[scale.len()..].eq_ignore_ascii_case(ext)
                })
            }) {
                return Some(found);
            }
        }
        if let Some(found) = files.iter().find(|f| {
            !is_seventv_avif(f)
                && f.name.as_deref().is_some_and(|name| {
                    name.len() > scale.len()
                        && name[..scale.len()].eq_ignore_ascii_case(scale)
                        && name.as_bytes()[scale.len()] == b'.'
                })
        }) {
            return Some(found);
        }
    }

    files
        .iter()
        .find(|f| {
            f.format
                .as_deref()
                .is_some_and(|fmt| fmt.eq_ignore_ascii_case("WEBP"))
        })
        .or_else(|| {
            files.iter().find(|f| {
                f.format
                    .as_deref()
                    .is_some_and(|fmt| fmt.eq_ignore_ascii_case("GIF"))
            })
        })
        .or_else(|| files.iter().find(|f| !is_seventv_avif(f)))
        .or_else(|| files.first())
}

fn build_seventv_active_emote(
    active: SevenTvActiveEmoteWire,
    source: EmoteSource,
) -> Option<EmoteCatalogEntry> {
    let id = active.id?.trim().to_string();
    let alias = active.name?.trim().to_string();
    if id.is_empty() || alias.is_empty() {
        return None;
    }
    let data = active.data;
    let data_flags = data.as_ref().map_or(0, |d| d.flags);
    let animated = data.as_ref().is_some_and(|d| d.animated);
    let original_name = data
        .as_ref()
        .and_then(|d| d.name.as_deref())
        .filter(|n| *n != alias)
        .map(str::to_string);

    let host = data.and_then(|d| d.host);
    let host_base = host
        .as_ref()
        .and_then(|h| h.url.as_deref())
        .and_then(normalize_https);
    let file_1x = host
        .as_ref()
        .and_then(|h| pick_seventv_file(&h.files, &["1x", "2x", "3x", "4x"]));
    let file_2x = host
        .as_ref()
        .and_then(|h| pick_seventv_file(&h.files, &["2x", "3x", "1x", "4x"]));
    let file_4x = host
        .as_ref()
        .and_then(|h| pick_seventv_file(&h.files, &["4x", "3x", "2x", "1x"]));

    let join_url = |base: &str, file: Option<&SevenTvFileWire>| -> Option<String> {
        let name = file?.name.as_deref()?.trim();
        if name.is_empty() {
            return None;
        }
        Some(format!("{}/{name}", base.trim_end_matches('/')))
    };

    let scale_urls = if let Some(base) = host_base.as_deref() {
        let u1 = join_url(base, file_1x);
        let u2 = join_url(base, file_2x);
        let u4 = join_url(base, file_4x);
        if u1.is_some() || u2.is_some() || u4.is_some() {
            EmoteScaleUrls {
                url_1x: u1,
                url_2x: u2,
                url_4x: u4,
            }
        } else {
            EmoteScaleUrls {
                url_1x: Some(format!("https://cdn.7tv.app/emote/{id}/1x.webp")),
                url_2x: Some(format!("https://cdn.7tv.app/emote/{id}/2x.webp")),
                url_4x: Some(format!("https://cdn.7tv.app/emote/{id}/4x.webp")),
            }
        }
    } else {
        EmoteScaleUrls {
            url_1x: Some(format!("https://cdn.7tv.app/emote/{id}/1x.webp")),
            url_2x: Some(format!("https://cdn.7tv.app/emote/{id}/2x.webp")),
            url_4x: Some(format!("https://cdn.7tv.app/emote/{id}/4x.webp")),
        }
    };

    let image_url = scale_urls
        .url_for_inline(InlineEmoteScale::Scale1x)
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://cdn.7tv.app/emote/{id}/1x.webp"));
    let dim_file = file_2x.or(file_1x).or(file_4x);
    let width = dim_file.and_then(|f| f.width);
    let height = dim_file.and_then(|f| f.height);

    Some(EmoteCatalogEntry {
        id,
        name: alias,
        image_url,
        scale_urls: Some(Box::new(scale_urls)),
        animated,
        zero_width: (active.flags & 1) != 0 || (data_flags & 256) != 0,
        aspect_ratio: Some(clamp_aspect(width, height)),
        provider: Some(EmoteProvider::SevenTv),
        source: Some(source),
        original_name,
        locked: false,
        tier: None,
        twitch_emote_type: None,
        owner: None,
    })
}

/// Parses a 7TV v3 emote set directly from JSON bytes via typed serde (no `serde_json::Value` DOM).
pub fn parse_seventv_emote_set_bytes(
    bytes: &[u8],
    source: EmoteSource,
) -> Result<(Option<String>, Vec<EmoteCatalogEntry>), SevenTvError> {
    let wire: SevenTvEmoteSetWire =
        serde_json::from_slice(bytes).map_err(|e| SevenTvError::InvalidJson(e.to_string()))?;
    let emotes = wire
        .emotes
        .into_iter()
        .filter_map(|item| build_seventv_active_emote(item, source))
        .collect();
    Ok((wire.name, emotes))
}

/// Parses a single 7TV v3 active emote object (`{ id, name, flags, data: { name, flags, animated, host: { url, files } } }`).
pub fn parse_seventv_active_emote(
    active: &Value,
    source: EmoteSource,
) -> Option<EmoteCatalogEntry> {
    serde_json::from_value::<SevenTvActiveEmoteWire>(active.clone())
        .ok()
        .and_then(|w| build_seventv_active_emote(w, source))
}

/// Parses a 7TV v3 emote set JSON object (`{ emotes: [...] }`).
pub fn parse_seventv_emote_set(value: &Value, source: EmoteSource) -> Vec<EmoteCatalogEntry> {
    value
        .get("emotes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| parse_seventv_active_emote(item, source))
                .collect()
        })
        .unwrap_or_default()
}

/// Parses a 7TV v4 GraphQL cosmetics response (`DesktopCosmetics` or `DesktopCosmeticsWithInventory`).
pub fn parse_seventv_cosmetics_gql(value: &Value) -> SevenTvUserCosmetics {
    let Some(user) = value
        .get("data")
        .and_then(|d| d.get("users"))
        .and_then(|u| u.get("userByConnection"))
    else {
        return SevenTvUserCosmetics::default();
    };
    let Some(seven_tv_user_id) = user
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return SevenTvUserCosmetics::default();
    };

    let personal_emote_set_id = user
        .get("personalEmoteSet")
        .and_then(|p| p.get("id"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let parse_badge = |entry: &Value| -> Option<ChatBadge> {
        let id = entry.get("id")?.as_str().filter(|s| !s.is_empty())?;
        let images = entry.get("images")?.as_array()?;
        let chosen = images
            .iter()
            .find(|img| img.get("scale").and_then(Value::as_f64).unwrap_or(0.0) >= 2.0)
            .or_else(|| images.first())?;
        let url = chosen.get("url")?.as_str()?;
        let normalized = normalize_https(url)?;
        if !is_safe_seventv_cdn_url(&normalized) {
            return None;
        }
        let name = entry.get("name").and_then(Value::as_str).unwrap_or("");
        let desc = entry
            .get("description")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        Some(ChatBadge {
            id: format!("7tv:{id}"),
            badge_type: "seventv".to_string(),
            text: name.to_string(),
            description: desc,
            image_url: Some(normalized),
        })
    };

    let style = user.get("style");
    let active_badge = style
        .and_then(|s| s.get("activeBadge"))
        .and_then(parse_badge);

    let mut inventory_badges = Vec::new();
    let mut seen = HashSet::new();
    if let Some(edges) = user
        .get("inventory")
        .and_then(|inv| inv.get("badges"))
        .and_then(Value::as_array)
    {
        for edge in edges.iter().take(100) {
            if edge.get("accessible").and_then(Value::as_bool) != Some(true) {
                continue;
            }
            if let Some(b) = edge
                .get("to")
                .and_then(|t| t.get("badge"))
                .and_then(parse_badge)
            {
                let key = format!("{}:{}", b.badge_type, b.id);
                if seen.insert(key) {
                    inventory_badges.push(b);
                }
            }
        }
    }

    let paint = style
        .and_then(|s| s.get("activePaint"))
        .and_then(parse_paint_gql);

    SevenTvUserCosmetics {
        seven_tv_user_id: Some(seven_tv_user_id.to_string()),
        personal_emote_set_id,
        badges: active_badge.into_iter().collect(),
        inventory_badges,
        paint,
        lookup_status: CosmeticsLookupStatus::Available,
    }
}

fn parse_paint_gql(paint: &Value) -> Option<CosmeticPaint> {
    let id = paint.get("id")?.as_str().filter(|s| !s.is_empty())?;
    let name = paint.get("name").and_then(Value::as_str).unwrap_or("");
    let data = paint.get("data")?;
    let raw_layers = data.get("layers").and_then(Value::as_array)?;

    let mut layers = Vec::new();
    for raw_layer in raw_layers.iter().take(MAX_PAINT_LAYERS) {
        let opacity = raw_layer
            .get("opacity")
            .and_then(Value::as_f64)
            .unwrap_or(1.0)
            .clamp(0.0, 1.0) as f32;
        let Some(ty) = raw_layer.get("ty") else {
            continue;
        };
        let typename = ty.get("__typename").and_then(Value::as_str).unwrap_or("");

        let parse_stops = |stops_val: Option<&Value>| -> Vec<PaintStop> {
            let mut prev = 0.0f32;
            stops_val
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .map(|s| {
                            let raw_at = s.get("at").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                            prev = raw_at.max(prev).clamp(0.0, 1.0);
                            PaintStop {
                                at: prev,
                                color: parse_paint_hex(s.get("color")),
                            }
                        })
                        .collect()
                })
                .unwrap_or_default()
        };

        match typename {
            "PaintLayerTypeSingleColor" => {
                layers.push(CosmeticPaintLayer::Color {
                    color: parse_paint_hex(ty.get("color")),
                    opacity,
                });
            }
            "PaintLayerTypeLinearGradient" => {
                let stops = parse_stops(ty.get("stops"));
                if !stops.is_empty() {
                    layers.push(CosmeticPaintLayer::Linear {
                        angle: ty.get("angle").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                        repeating: ty
                            .get("repeating")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        stops,
                        opacity,
                    });
                }
            }
            "PaintLayerTypeRadialGradient" => {
                let stops = parse_stops(ty.get("stops"));
                if !stops.is_empty() {
                    layers.push(CosmeticPaintLayer::Radial {
                        shape: ty
                            .get("shape")
                            .and_then(Value::as_str)
                            .unwrap_or("CIRCLE")
                            .to_string(),
                        repeating: ty
                            .get("repeating")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        stops,
                        opacity,
                    });
                }
            }
            "PaintLayerTypeImage" => {
                if let Some(images) = ty.get("images").and_then(Value::as_array) {
                    let chosen = images
                        .iter()
                        .find(|img| img.get("frameCount").and_then(Value::as_u64).unwrap_or(0) > 1)
                        .or_else(|| images.first());
                    if let Some(url) = chosen
                        .and_then(|c| c.get("url"))
                        .and_then(Value::as_str)
                        .and_then(normalize_https)
                        .filter(|u| is_safe_seventv_cdn_url(u))
                    {
                        layers.push(CosmeticPaintLayer::Image {
                            image_url: url,
                            opacity,
                        });
                    }
                }
            }
            _ => {}
        }
    }

    if layers.is_empty() {
        return None;
    }

    let shadows = data
        .get("shadows")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .take(MAX_PAINT_SHADOWS)
                .map(|s| PaintShadow {
                    color: parse_paint_hex(s.get("color")),
                    offset_x: s.get("offsetX").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                    offset_y: s.get("offsetY").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                    blur: (s.get("blur").and_then(Value::as_f64).unwrap_or(0.0) as f32)
                        .clamp(0.0, MAX_PAINT_SHADOW_BLUR),
                })
                .collect()
        })
        .unwrap_or_default();

    Some(CosmeticPaint {
        id: id.to_string(),
        name: name.to_string(),
        layers,
        shadows,
    })
}

struct CachedCosmetics {
    value: SevenTvUserCosmetics,
    expires_at: Instant,
}

#[derive(Default)]
struct CosmeticsLru {
    map: HashMap<(Platform, String, bool), CachedCosmetics>,
    order: VecDeque<(Platform, String, bool)>,
}

impl CosmeticsLru {
    fn get(
        &mut self,
        key: &(Platform, String, bool),
        now: Instant,
    ) -> Option<SevenTvUserCosmetics> {
        let entry = self.map.get(key)?;
        if entry.expires_at <= now {
            return None;
        }
        let val = entry.value.clone();
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.clone());
        Some(val)
    }

    fn insert(
        &mut self,
        key: (Platform, String, bool),
        value: SevenTvUserCosmetics,
        ttl: Duration,
    ) {
        let expires_at = Instant::now() + ttl;
        if self.map.contains_key(&key) {
            self.map
                .insert(key.clone(), CachedCosmetics { value, expires_at });
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
            self.order.push_back(key);
            return;
        }
        while self.map.len() >= COSMETICS_CACHE_CAPACITY {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.map.remove(&oldest);
        }
        self.map
            .insert(key.clone(), CachedCosmetics { value, expires_at });
        self.order.push_back(key);
    }
}

type SharedEmoteList = Arc<Vec<Arc<EmoteCatalogEntry>>>;
type GlobalEmotesSlot = Arc<RwLock<Option<SharedEmoteList>>>;

/// 7TV v3 REST + v4 GraphQL client with process-wide single-flight global emote cache,
/// bounded 500-entry cosmetics cache, and max 4 concurrent GraphQL requests.
#[derive(Clone)]
pub struct SevenTvClient {
    api_base: String,
    http: reqwest::Client,
    global_emotes_lock: Arc<Mutex<()>>,
    global_emotes_cache: GlobalEmotesSlot,
    cosmetics_cache: Arc<Mutex<CosmeticsLru>>,
    cosmetics_sem: Arc<Semaphore>,
}

impl SevenTvClient {
    pub fn new(api_base: impl Into<String>) -> Self {
        Self::with_client(api_base, crate::net::http::shared_http_client())
    }

    pub fn with_client(api_base: impl Into<String>, http: reqwest::Client) -> Self {
        Self {
            api_base: api_base.into().trim_end_matches('/').to_string(),
            http,
            global_emotes_lock: Arc::new(Mutex::new(())),
            global_emotes_cache: Arc::new(RwLock::new(None)),
            cosmetics_cache: Arc::new(Mutex::new(CosmeticsLru::default())),
            cosmetics_sem: Arc::new(Semaphore::new(COSMETICS_MAX_CONCURRENT)),
        }
    }

    pub fn default_client() -> Self {
        Self::new(DEFAULT_SEVENTV_API_URL)
    }

    /// `GET {api_base}/v3/emote-sets/global` — single-flight cached strictly ONCE per process.
    pub async fn fetch_global_emotes(
        &self,
    ) -> Result<Arc<Vec<Arc<EmoteCatalogEntry>>>, SevenTvError> {
        if let Ok(guard) = self.global_emotes_cache.read()
            && let Some(cached) = guard.as_ref()
        {
            return Ok(Arc::clone(cached));
        }
        let _flight = self.global_emotes_lock.lock().await;
        if let Ok(guard) = self.global_emotes_cache.read()
            && let Some(cached) = guard.as_ref()
        {
            return Ok(Arc::clone(cached));
        }
        let url = format!("{}/v3/emote-sets/global", self.api_base);
        let bytes = self.get_bytes(&url).await?;
        let (_, raw) = parse_seventv_emote_set_bytes(&bytes, EmoteSource::Global)?;
        let shared: Arc<Vec<Arc<EmoteCatalogEntry>>> =
            Arc::new(raw.into_iter().map(Arc::new).collect());
        if let Ok(mut guard) = self.global_emotes_cache.write() {
            *guard = Some(Arc::clone(&shared));
        }
        Ok(shared)
    }

    /// `GET {api_base}/v3/users/{twitch|kick}/{platform_user_id}`
    pub async fn fetch_channel_emotes(
        &self,
        platform: Platform,
        platform_user_id: &str,
    ) -> Result<SevenTvChannelLookup, SevenTvError> {
        let segment = match platform {
            Platform::Twitch => "twitch",
            Platform::Kick => "kick",
            other => return Err(SevenTvError::UnsupportedPlatform(other)),
        };
        let url = format!(
            "{}/v3/users/{segment}/{}",
            self.api_base,
            urlencoding::encode(platform_user_id)
        );
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| SevenTvError::Http(e.to_string()))?;
        if resp.status().as_u16() == 404 {
            return Ok(SevenTvChannelLookup {
                seven_tv_user_id: None,
                active_emote_set_id: None,
                active_emote_set_name: None,
                personal_emote_set_id: None,
                emotes: Vec::new(),
            });
        }
        if !resp.status().is_success() {
            return Err(SevenTvError::HttpStatus(resp.status().as_u16()));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| SevenTvError::Http(e.to_string()))?;
        let wire: SevenTvChannelUserResponseWire =
            serde_json::from_slice(&bytes).map_err(|e| SevenTvError::InvalidJson(e.to_string()))?;

        let (seven_tv_user_id, personal_emote_set_id) = match wire.user {
            Some(user) => {
                let personal = user
                    .emote_sets
                    .into_iter()
                    .find_map(|s| if (s.flags & 4) != 0 { s.id } else { None });
                (user.id, personal)
            }
            None => (None, None),
        };
        let (active_emote_set_id, active_emote_set_name, emotes) = match wire.emote_set {
            Some(set) => {
                let parsed = set
                    .emotes
                    .into_iter()
                    .filter_map(|item| build_seventv_active_emote(item, EmoteSource::SevenTv))
                    .collect();
                (set.id, set.name, parsed)
            }
            None => (None, None, Vec::new()),
        };

        Ok(SevenTvChannelLookup {
            seven_tv_user_id,
            active_emote_set_id,
            active_emote_set_name,
            personal_emote_set_id,
            emotes,
        })
    }

    /// `GET {api_base}/v3/emote-sets/{id}`
    pub async fn fetch_emote_set_by_id(
        &self,
        set_id: &str,
        source: EmoteSource,
    ) -> Result<(Option<String>, Vec<EmoteCatalogEntry>), SevenTvError> {
        let url = format!(
            "{}/v3/emote-sets/{}",
            self.api_base,
            urlencoding::encode(set_id)
        );
        let bytes = self.get_bytes(&url).await?;
        parse_seventv_emote_set_bytes(&bytes, source)
    }

    /// Opt-in 7TV presence update (`POST {api_base}/v3/users/{id}/presences`).
    pub async fn send_presence(
        &self,
        seven_tv_user_id: &str,
        platform: Platform,
        channel_platform_id: &str,
    ) -> Result<(), SevenTvError> {
        let plat_upper = match platform {
            Platform::Twitch => "TWITCH",
            Platform::Kick => "KICK",
            other => return Err(SevenTvError::UnsupportedPlatform(other)),
        };
        let url = format!(
            "{}/v3/users/{}/presences",
            self.api_base,
            urlencoding::encode(seven_tv_user_id)
        );
        let resp = self
            .http
            .post(&url)
            .json(&json!({
                "kind": 1,
                "data": {
                    "id": channel_platform_id,
                    "platform": plat_upper,
                }
            }))
            .send()
            .await
            .map_err(|e| SevenTvError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(SevenTvError::HttpStatus(resp.status().as_u16()));
        }
        Ok(())
    }

    /// Fetches user cosmetics via 7TV v4 GraphQL (`POST {api_base}/v4/gql`), with bounded
    /// 500-entry LRU cache (10m positive / 1m negative TTL) and max 4 concurrent requests.
    pub async fn fetch_user_cosmetics(
        &self,
        platform: Platform,
        platform_user_id: &str,
        include_inventory: bool,
    ) -> SevenTvUserCosmetics {
        let plat_upper = match platform {
            Platform::Twitch => "TWITCH",
            Platform::Kick => "KICK",
            _ => return SevenTvUserCosmetics::default(),
        };
        if platform_user_id.is_empty() {
            return SevenTvUserCosmetics::default();
        }
        let cache_key = (platform, platform_user_id.to_string(), include_inventory);
        {
            let mut guard = self.cosmetics_cache.lock().await;
            if let Some(hit) = guard.get(&cache_key, Instant::now()) {
                return hit;
            }
        }

        let _permit = match self.cosmetics_sem.acquire().await {
            Ok(p) => p,
            Err(_) => {
                return SevenTvUserCosmetics {
                    lookup_status: CosmeticsLookupStatus::Unavailable,
                    ..Default::default()
                };
            }
        };

        // Re-check cache after waiting on semaphore.
        {
            let mut guard = self.cosmetics_cache.lock().await;
            if let Some(hit) = guard.get(&cache_key, Instant::now()) {
                return hit;
            }
        }

        let query = if include_inventory {
            SEVENTV_COSMETICS_INVENTORY_QUERY
        } else {
            SEVENTV_COSMETICS_QUERY
        };
        let url = format!("{}/v4/gql", self.api_base);
        let result = self
            .post_gql(
                &url,
                &json!({
                    "query": query,
                    "variables": {
                        "platform": plat_upper,
                        "platformId": platform_user_id,
                    }
                }),
            )
            .await;

        let (cosmetics, ttl) = match result {
            Ok(val) => {
                let parsed = parse_seventv_cosmetics_gql(&val);
                let ttl = if parsed.lookup_status == CosmeticsLookupStatus::Available {
                    COSMETICS_POSITIVE_TTL
                } else {
                    COSMETICS_NEGATIVE_TTL
                };
                (parsed, ttl)
            }
            Err(_) => (
                SevenTvUserCosmetics {
                    lookup_status: CosmeticsLookupStatus::Unavailable,
                    ..Default::default()
                },
                COSMETICS_NEGATIVE_TTL,
            ),
        };

        let mut guard = self.cosmetics_cache.lock().await;
        guard.insert(cache_key, cosmetics.clone(), ttl);
        cosmetics
    }

    pub async fn cached_user_cosmetics(
        &self,
        platform: Platform,
        platform_user_id: &str,
        include_inventory: bool,
    ) -> Option<SevenTvUserCosmetics> {
        let mut guard = self.cosmetics_cache.lock().await;
        guard.get(
            &(platform, platform_user_id.to_string(), include_inventory),
            Instant::now(),
        )
    }

    async fn get_bytes(&self, url: &str) -> Result<Vec<u8>, SevenTvError> {
        let resp = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| SevenTvError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(SevenTvError::HttpStatus(resp.status().as_u16()));
        }
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| SevenTvError::Http(e.to_string()))
    }

    async fn post_gql(&self, url: &str, payload: &Value) -> Result<Value, SevenTvError> {
        let resp = self
            .http
            .post(url)
            .json(payload)
            .send()
            .await
            .map_err(|e| SevenTvError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(SevenTvError::HttpStatus(resp.status().as_u16()));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| SevenTvError::Http(e.to_string()))?;
        if bytes.len() > MAX_COSMETICS_RESPONSE_BYTES {
            return Err(SevenTvError::TooLarge);
        }
        let val: Value =
            serde_json::from_slice(&bytes).map_err(|e| SevenTvError::InvalidJson(e.to_string()))?;
        if let Some(err_msg) = val
            .get("errors")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
        {
            return Err(SevenTvError::GraphQl(err_msg.to_string()));
        }
        Ok(val)
    }
}

// ============================================================
// 7TV EventAPI v3 WebSocket Client & Live Catalog Updater
// ============================================================

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SevenTvSubscription {
    pub event_type: String,
    pub object_id: String,
}

#[derive(Debug, Clone)]
pub struct TrackedSevenTvChannel {
    pub platform: Platform,
    pub channel_id: String,
    pub seven_tv_user_id: Option<String>,
    pub emote_set_id: String,
    pub emote_set_name: String,
    pub emotes: Vec<Arc<EmoteCatalogEntry>>,
}

#[derive(Debug, Clone)]
pub enum SevenTvEventCommand {
    TrackChannel {
        platform: Platform,
        channel_id: String,
        seven_tv_user_id: Option<String>,
        emote_set_id: String,
        emote_set_name: String,
        initial_emotes: Vec<Arc<EmoteCatalogEntry>>,
    },
    UntrackChannel {
        platform: Platform,
        channel_id: String,
    },
    Shutdown,
}

#[derive(Debug, Clone)]
pub enum SevenTvEventOutput {
    Connected {
        reconnected: bool,
    },
    Disconnected,
    Notice(SevenTvSystemNotice),
    CatalogUpdated {
        platform: Platform,
        channel_id: String,
        emotes: Vec<Arc<EmoteCatalogEntry>>,
    },
}

/// Thread-safe store of live 7TV channel emote catalogs mutated in-place by the EventAPI v3 loop.
#[derive(Clone, Default)]
pub struct SevenTvLiveCatalogs {
    inner: Arc<RwLock<HashMap<(Platform, String), TrackedSevenTvChannel>>>,
}

impl SevenTvLiveCatalogs {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get_channel_emotes(
        &self,
        platform: Platform,
        channel_id: &str,
    ) -> Vec<EmoteCatalogEntry> {
        let key = (platform, platform.normalize_channel_id(channel_id));
        self.inner
            .read()
            .ok()
            .and_then(|m| {
                m.get(&key)
                    .map(|c| c.emotes.iter().map(|e| (**e).clone()).collect())
            })
            .unwrap_or_default()
    }

    pub fn upsert_channel(&self, channel: TrackedSevenTvChannel) {
        let key = (
            channel.platform,
            channel.platform.normalize_channel_id(&channel.channel_id),
        );
        if let Ok(mut guard) = self.inner.write() {
            guard.insert(key, channel);
        }
    }

    pub fn remove_channel(
        &self,
        platform: Platform,
        channel_id: &str,
    ) -> Option<TrackedSevenTvChannel> {
        let key = (platform, platform.normalize_channel_id(channel_id));
        self.inner.write().ok().and_then(|mut m| m.remove(&key))
    }

    fn all_subscriptions(&self) -> Vec<SevenTvSubscription> {
        let Ok(guard) = self.inner.read() else {
            return Vec::new();
        };
        let mut subs = HashSet::new();
        for ch in guard.values() {
            if !ch.emote_set_id.is_empty() {
                subs.insert(SevenTvSubscription {
                    event_type: "emote_set.update".to_string(),
                    object_id: ch.emote_set_id.clone(),
                });
                subs.insert(SevenTvSubscription {
                    event_type: "emote_set.delete".to_string(),
                    object_id: ch.emote_set_id.clone(),
                });
            }
            if let Some(uid) = &ch.seven_tv_user_id
                && !uid.is_empty()
            {
                subs.insert(SevenTvSubscription {
                    event_type: "user.update".to_string(),
                    object_id: uid.clone(),
                });
            }
        }
        subs.into_iter().collect()
    }
}

pub struct SevenTvEventHandle {
    cmd_tx: mpsc::UnboundedSender<SevenTvEventCommand>,
    pub catalogs: SevenTvLiveCatalogs,
}

impl SevenTvEventHandle {
    pub fn track_channel(
        &self,
        platform: Platform,
        channel_id: impl Into<String>,
        seven_tv_user_id: Option<String>,
        emote_set_id: impl Into<String>,
        emote_set_name: impl Into<String>,
        initial_emotes: Vec<EmoteCatalogEntry>,
    ) {
        self.track_channel_shared(
            platform,
            channel_id,
            seven_tv_user_id,
            emote_set_id,
            emote_set_name,
            initial_emotes.into_iter().map(Arc::new).collect(),
        );
    }

    pub fn track_channel_shared(
        &self,
        platform: Platform,
        channel_id: impl Into<String>,
        seven_tv_user_id: Option<String>,
        emote_set_id: impl Into<String>,
        emote_set_name: impl Into<String>,
        initial_emotes: Vec<Arc<EmoteCatalogEntry>>,
    ) {
        let _ = self.cmd_tx.send(SevenTvEventCommand::TrackChannel {
            platform,
            channel_id: channel_id.into(),
            seven_tv_user_id,
            emote_set_id: emote_set_id.into(),
            emote_set_name: emote_set_name.into(),
            initial_emotes,
        });
    }

    pub fn untrack_channel(&self, platform: Platform, channel_id: impl Into<String>) {
        let _ = self.cmd_tx.send(SevenTvEventCommand::UntrackChannel {
            platform,
            channel_id: channel_id.into(),
        });
    }

    pub fn shutdown(&self) {
        let _ = self.cmd_tx.send(SevenTvEventCommand::Shutdown);
    }
}

pub fn is_fatal_seventv_close_code(code: u16) -> bool {
    matches!(code, 4001..=4004)
}

/// Spawns the 7TV EventAPI v3 WebSocket client loop with full reconnect, heartbeat watchdog,
/// and live emote catalog mutation.
pub fn spawn_seventv_event_client(
    ws_url: impl Into<String>,
    rest_client: SevenTvClient,
    event_tx: mpsc::UnboundedSender<SevenTvEventOutput>,
) -> SevenTvEventHandle {
    spawn_seventv_event_client_with_timeout(ws_url, rest_client, event_tx, DEFAULT_HELLO_TIMEOUT)
}

pub fn spawn_seventv_event_client_with_timeout(
    ws_url: impl Into<String>,
    rest_client: SevenTvClient,
    event_tx: mpsc::UnboundedSender<SevenTvEventOutput>,
    hello_timeout: Duration,
) -> SevenTvEventHandle {
    let ws_url = ws_url.into();
    let catalogs = SevenTvLiveCatalogs::new();
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let catalogs_bg = catalogs.clone();

    tokio::spawn(async move {
        run_seventv_event_loop(
            ws_url,
            rest_client,
            catalogs_bg,
            cmd_rx,
            event_tx,
            hello_timeout,
        )
        .await;
    });

    SevenTvEventHandle { cmd_tx, catalogs }
}

pub fn default_seventv_events_ws_url() -> &'static str {
    DEFAULT_SEVENTV_EVENTS_WS_URL
}

async fn run_seventv_event_loop(
    ws_url: String,
    rest_client: SevenTvClient,
    catalogs: SevenTvLiveCatalogs,
    mut cmd_rx: mpsc::UnboundedReceiver<SevenTvEventCommand>,
    event_tx: mpsc::UnboundedSender<SevenTvEventOutput>,
    hello_timeout: Duration,
) {
    let mut has_connected = false;
    let mut reconnect_attempts: u32 = 0;

    loop {
        // Drain pending commands before connecting so initial subscriptions are ready on Hello.
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                SevenTvEventCommand::TrackChannel {
                    platform,
                    channel_id,
                    seven_tv_user_id,
                    emote_set_id,
                    emote_set_name,
                    initial_emotes,
                } => {
                    catalogs.upsert_channel(TrackedSevenTvChannel {
                        platform,
                        channel_id,
                        seven_tv_user_id,
                        emote_set_id,
                        emote_set_name,
                        emotes: initial_emotes,
                    });
                }
                SevenTvEventCommand::UntrackChannel {
                    platform,
                    channel_id,
                } => {
                    catalogs.remove_channel(platform, &channel_id);
                }
                SevenTvEventCommand::Shutdown => return,
            }
        }

        let connect_res = connect_async(&ws_url).await;
        let (ws_stream, _) = match connect_res {
            Ok(pair) => pair,
            Err(err) => {
                warn!("7TV EventAPI connect failed: {err}");
                let delay = compute_reconnect_delay(reconnect_attempts);
                reconnect_attempts = reconnect_attempts.saturating_add(1);
                if sleep_or_shutdown(delay, &mut cmd_rx, &catalogs).await {
                    return;
                }
                continue;
            }
        };

        let (mut write, mut read) = ws_stream.split();
        let mut received_hello = false;
        let mut heartbeat_interval = Duration::from_secs(25);
        let mut last_heartbeat = Instant::now();
        let mut active_subs: HashSet<SevenTvSubscription> = HashSet::new();
        let hello_deadline = tokio::time::sleep(hello_timeout);
        tokio::pin!(hello_deadline);

        let mut watchdog = tokio::time::interval(Duration::from_secs(5));
        watchdog.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        let mut close_code: Option<u16> = None;
        let mut shutdown = false;

        loop {
            tokio::select! {
                () = &mut hello_deadline, if !received_hello => {
                    warn!("7TV EventAPI timed out waiting for Hello");
                    break;
                }
                _ = watchdog.tick(), if received_hello => {
                    if last_heartbeat.elapsed() > heartbeat_interval.saturating_mul(3) {
                        warn!("7TV EventAPI heartbeat timeout");
                        break;
                    }
                }
                maybe_cmd = cmd_rx.recv() => {
                    match maybe_cmd {
                        Some(SevenTvEventCommand::Shutdown) | None => {
                            shutdown = true;
                            break;
                        }
                        Some(SevenTvEventCommand::TrackChannel {
                            platform,
                            channel_id,
                            seven_tv_user_id,
                            emote_set_id,
                            emote_set_name,
                            initial_emotes,
                        }) => {
                            catalogs.upsert_channel(TrackedSevenTvChannel {
                                platform,
                                channel_id,
                                seven_tv_user_id,
                                emote_set_id,
                                emote_set_name,
                                emotes: initial_emotes,
                            });
                            if received_hello {
                                sync_subscriptions(&mut write, &catalogs, &mut active_subs).await;
                            }
                        }
                        Some(SevenTvEventCommand::UntrackChannel { platform, channel_id }) => {
                            catalogs.remove_channel(platform, &channel_id);
                            if received_hello {
                                sync_subscriptions(&mut write, &catalogs, &mut active_subs).await;
                            }
                        }
                    }
                }
                maybe_msg = read.next() => {
                    match maybe_msg {
                        None => break,
                        Some(Err(err)) => {
                            warn!("7TV EventAPI read error: {err}");
                            break;
                        }
                        Some(Ok(WsMessage::Close(frame))) => {
                            close_code = frame.as_ref().map(|f| u16::from(f.code));
                            break;
                        }
                        Some(Ok(WsMessage::Ping(payload))) => {
                            let _ = write.send(WsMessage::Pong(payload)).await;
                        }
                        Some(Ok(WsMessage::Text(text))) => {
                            let Ok(msg) = serde_json::from_str::<Value>(&text) else {
                                continue;
                            };
                            let op = msg.get("op").and_then(Value::as_u64).unwrap_or(u64::MAX);
                            let d = msg.get("d").unwrap_or(&Value::Null);
                            match op {
                                // Op 1: Hello
                                1 if !received_hello => {
                                    let hb_ms = d
                                        .get("heartbeat_interval")
                                        .and_then(Value::as_u64)
                                        .unwrap_or(25_000)
                                        .max(1_000);
                                    heartbeat_interval = Duration::from_millis(hb_ms);
                                    last_heartbeat = Instant::now();
                                    received_hello = true;
                                    reconnect_attempts = 0;
                                    let reconnected = has_connected;
                                    has_connected = true;

                                    let check_period = (heartbeat_interval / 2)
                                        .max(Duration::from_millis(250));
                                    watchdog = tokio::time::interval(check_period);
                                    watchdog.set_missed_tick_behavior(
                                        tokio::time::MissedTickBehavior::Delay,
                                    );

                                    // 7TV v3 does NOT restore subscriptions on Resume; always re-send op: 35.
                                    active_subs.clear();
                                    sync_subscriptions(&mut write, &catalogs, &mut active_subs).await;
                                    let _ = event_tx.send(SevenTvEventOutput::Connected { reconnected });
                                }
                                // Op 2: Heartbeat
                                2 => {
                                    last_heartbeat = Instant::now();
                                }
                                // Op 4: Reconnect
                                4 => {
                                    info!("7TV EventAPI requested reconnect");
                                    break;
                                }
                                // Op 5: Ack
                                5 => {
                                    debug!("7TV EventAPI ack: {d}");
                                }
                                // Op 6: Error
                                6 => {
                                    warn!("7TV EventAPI server error: {d}");
                                }
                                // Op 7: End of Stream
                                7 => {
                                    if let Some(code) = d.get("code").and_then(Value::as_u64) {
                                        close_code = Some(code as u16);
                                    }
                                    break;
                                }
                                // Op 0: Dispatch
                                0 => {
                                    let needs_resync = handle_dispatch(
                                        d,
                                        &catalogs,
                                        &rest_client,
                                        &event_tx,
                                    )
                                    .await;
                                    if needs_resync && received_hello {
                                        sync_subscriptions(&mut write, &catalogs, &mut active_subs)
                                            .await;
                                    }
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        let _ = write.close().await;
        let _ = event_tx.send(SevenTvEventOutput::Disconnected);

        if shutdown {
            return;
        }
        if let Some(code) = close_code
            && is_fatal_seventv_close_code(code)
        {
            warn!("7TV EventAPI fatal close code {code}, stopping reconnect");
            return;
        }

        let delay = compute_reconnect_delay(reconnect_attempts);
        reconnect_attempts = reconnect_attempts.saturating_add(1);
        if sleep_or_shutdown(delay, &mut cmd_rx, &catalogs).await {
            return;
        }
    }
}

async fn sync_subscriptions<S>(
    write: &mut S,
    catalogs: &SevenTvLiveCatalogs,
    active_subs: &mut HashSet<SevenTvSubscription>,
) where
    S: SinkExt<WsMessage> + Unpin,
{
    let desired: HashSet<SevenTvSubscription> = catalogs.all_subscriptions().into_iter().collect();

    // Unsubscribe removed
    let to_remove: Vec<SevenTvSubscription> = active_subs.difference(&desired).cloned().collect();
    for sub in to_remove {
        let payload = json!({
            "op": 36,
            "d": {
                "type": sub.event_type,
                "condition": { "object_id": sub.object_id }
            }
        });
        let _ = write
            .send(WsMessage::Text(payload.to_string().into()))
            .await;
        active_subs.remove(&sub);
    }

    // Subscribe added
    let to_add: Vec<SevenTvSubscription> = desired.difference(active_subs).cloned().collect();
    for sub in to_add {
        let payload = json!({
            "op": 35,
            "d": {
                "type": sub.event_type,
                "condition": { "object_id": sub.object_id }
            }
        });
        let _ = write
            .send(WsMessage::Text(payload.to_string().into()))
            .await;
        active_subs.insert(sub);
    }
}

fn extract_actor_name(body: &Value) -> Option<String> {
    let actor = body.get("actor")?;
    actor
        .get("display_name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            actor
                .get("username")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
        })
        .map(|s| s.trim().to_string())
}

async fn handle_dispatch(
    dispatch: &Value,
    catalogs: &SevenTvLiveCatalogs,
    rest_client: &SevenTvClient,
    event_tx: &mpsc::UnboundedSender<SevenTvEventOutput>,
) -> bool {
    let event_type = dispatch.get("type").and_then(Value::as_str).unwrap_or("");
    let Some(body) = dispatch.get("body") else {
        return false;
    };
    let object_id = body.get("id").and_then(Value::as_str).unwrap_or("");
    if object_id.is_empty() {
        return false;
    }
    let actor_name = extract_actor_name(body);

    match event_type {
        "emote_set.update" => {
            let mut notices = Vec::new();
            let mut updated_channels = Vec::new();
            if let Ok(mut guard) = catalogs.inner.write() {
                for ch in guard.values_mut() {
                    if ch.emote_set_id != object_id {
                        continue;
                    }
                    let mut changed = false;

                    // Pushed (added emotes)
                    if let Some(pushed) = body.get("pushed").and_then(Value::as_array) {
                        for item in pushed {
                            if item.get("key").and_then(Value::as_str) != Some("emotes") {
                                continue;
                            }
                            if let Some(val) = item.get("value")
                                && let Some(entry) =
                                    parse_seventv_active_emote(val, EmoteSource::SevenTv)
                            {
                                ch.emotes
                                    .retain(|e| e.id != entry.id || e.name != entry.name);
                                ch.emotes.push(Arc::new(entry.clone()));
                                changed = true;
                                notices.push(SevenTvSystemNotice {
                                    platform: ch.platform,
                                    channel_id: ch.channel_id.clone(),
                                    actor_name: actor_name.clone(),
                                    kind: SevenTvSystemNoticeKind::Added { emote: entry },
                                });
                            }
                        }
                    }

                    // Pulled (removed emotes)
                    if let Some(pulled) = body.get("pulled").and_then(Value::as_array) {
                        for item in pulled {
                            if item.get("key").and_then(Value::as_str) != Some("emotes") {
                                continue;
                            }
                            if let Some(old_val) = item.get("old_value")
                                && let Some(entry) =
                                    parse_seventv_active_emote(old_val, EmoteSource::SevenTv)
                            {
                                ch.emotes.retain(|e| e.id != entry.id);
                                changed = true;
                                notices.push(SevenTvSystemNotice {
                                    platform: ch.platform,
                                    channel_id: ch.channel_id.clone(),
                                    actor_name: actor_name.clone(),
                                    kind: SevenTvSystemNoticeKind::Removed { emote: entry },
                                });
                            }
                        }
                    }

                    // Updated (alias renames & set name changes)
                    if let Some(updated) = body.get("updated").and_then(Value::as_array) {
                        for item in updated {
                            match item.get("key").and_then(Value::as_str) {
                                Some("emotes") => {
                                    let old_alias = item
                                        .get("old_value")
                                        .and_then(|v| v.get("name"))
                                        .and_then(Value::as_str)
                                        .unwrap_or("")
                                        .to_string();
                                    if let Some(new_val) = item.get("value")
                                        && let Some(entry) = parse_seventv_active_emote(
                                            new_val,
                                            EmoteSource::SevenTv,
                                        )
                                    {
                                        let shared_entry = Arc::new(entry.clone());
                                        if let Some(existing) =
                                            ch.emotes.iter_mut().find(|e| e.id == entry.id)
                                        {
                                            *existing = shared_entry;
                                        } else {
                                            ch.emotes.push(shared_entry);
                                        }
                                        changed = true;
                                        notices.push(SevenTvSystemNotice {
                                            platform: ch.platform,
                                            channel_id: ch.channel_id.clone(),
                                            actor_name: actor_name.clone(),
                                            kind: SevenTvSystemNoticeKind::Updated {
                                                emote: entry,
                                                old_alias,
                                            },
                                        });
                                    }
                                }
                                Some("name") => {
                                    let old_name = item
                                        .get("old_value")
                                        .and_then(Value::as_str)
                                        .unwrap_or(&ch.emote_set_name)
                                        .to_string();
                                    if let Some(new_name) =
                                        item.get("value").and_then(Value::as_str)
                                    {
                                        ch.emote_set_name = new_name.to_string();
                                        notices.push(SevenTvSystemNotice {
                                            platform: ch.platform,
                                            channel_id: ch.channel_id.clone(),
                                            actor_name: actor_name.clone(),
                                            kind: SevenTvSystemNoticeKind::SetRenamed {
                                                old_name,
                                                new_name: new_name.to_string(),
                                            },
                                        });
                                    }
                                }
                                _ => {}
                            }
                        }
                    }

                    if changed {
                        updated_channels.push((
                            ch.platform,
                            ch.channel_id.clone(),
                            ch.emotes.clone(),
                        ));
                    }
                }
            }

            for (platform, channel_id, emotes) in updated_channels {
                let _ = event_tx.send(SevenTvEventOutput::CatalogUpdated {
                    platform,
                    channel_id,
                    emotes,
                });
            }
            for notice in notices {
                let _ = event_tx.send(SevenTvEventOutput::Notice(notice));
            }
            false
        }
        "emote_set.delete" => {
            let mut notices = Vec::new();
            let mut updated_channels = Vec::new();
            if let Ok(mut guard) = catalogs.inner.write() {
                for ch in guard.values_mut() {
                    if ch.emote_set_id != object_id {
                        continue;
                    }
                    let set_name = ch.emote_set_name.clone();
                    ch.emotes.clear();
                    ch.emote_set_id.clear();
                    updated_channels.push((ch.platform, ch.channel_id.clone(), Vec::new()));
                    notices.push(SevenTvSystemNotice {
                        platform: ch.platform,
                        channel_id: ch.channel_id.clone(),
                        actor_name: actor_name.clone(),
                        kind: SevenTvSystemNoticeKind::SetDeleted { set_name },
                    });
                }
            }
            for (platform, channel_id, emotes) in updated_channels {
                let _ = event_tx.send(SevenTvEventOutput::CatalogUpdated {
                    platform,
                    channel_id,
                    emotes,
                });
            }
            for notice in notices {
                let _ = event_tx.send(SevenTvEventOutput::Notice(notice));
            }
            true
        }
        "user.update" => {
            let new_set_id = body
                .get("updated")
                .and_then(Value::as_array)
                .and_then(|arr| {
                    arr.iter().find_map(|entry| {
                        if entry.get("key").and_then(Value::as_str) != Some("connections") {
                            return None;
                        }
                        entry
                            .get("value")
                            .and_then(Value::as_array)
                            .and_then(|fields| {
                                fields.iter().find_map(|f| {
                                    if f.get("key").and_then(Value::as_str) == Some("emote_set_id")
                                    {
                                        f.get("value")
                                            .and_then(Value::as_str)
                                            .filter(|s| !s.is_empty())
                                            .map(str::to_string)
                                    } else {
                                        None
                                    }
                                })
                            })
                    })
                });
            let Some(new_set_id) = new_set_id else {
                return false;
            };

            let (fetched_name, fetched_emotes) = match rest_client
                .fetch_emote_set_by_id(&new_set_id, EmoteSource::SevenTv)
                .await
            {
                Ok((name, emotes)) => (
                    name.unwrap_or_else(|| new_set_id.clone()),
                    emotes.into_iter().map(Arc::new).collect::<Vec<_>>(),
                ),
                Err(_) => (new_set_id.clone(), Vec::new()),
            };

            let mut notices = Vec::new();
            let mut updated_channels = Vec::new();
            if let Ok(mut guard) = catalogs.inner.write() {
                for ch in guard.values_mut() {
                    if ch.seven_tv_user_id.as_deref() != Some(object_id) {
                        continue;
                    }
                    ch.emote_set_id = new_set_id.clone();
                    ch.emote_set_name = fetched_name.clone();
                    ch.emotes = fetched_emotes.clone();
                    updated_channels.push((ch.platform, ch.channel_id.clone(), ch.emotes.clone()));
                    notices.push(SevenTvSystemNotice {
                        platform: ch.platform,
                        channel_id: ch.channel_id.clone(),
                        actor_name: actor_name.clone(),
                        kind: SevenTvSystemNoticeKind::SetChanged {
                            new_set_id: new_set_id.clone(),
                            set_name: fetched_name.clone(),
                        },
                    });
                }
            }
            for (platform, channel_id, emotes) in updated_channels {
                let _ = event_tx.send(SevenTvEventOutput::CatalogUpdated {
                    platform,
                    channel_id,
                    emotes,
                });
            }
            for notice in notices {
                let _ = event_tx.send(SevenTvEventOutput::Notice(notice));
            }
            true
        }
        _ => false,
    }
}

fn compute_reconnect_delay(attempts: u32) -> Duration {
    let shift = attempts.min(10);
    let exp_ms = BASE_RECONNECT_DELAY_MS
        .saturating_mul(1u64 << shift)
        .min(MAX_RECONNECT_DELAY_MS);
    let jitter_factor: f64 = rand::thread_rng().gen_range(0.5..=1.5);
    Duration::from_millis(((exp_ms as f64) * jitter_factor).round() as u64)
}

async fn sleep_or_shutdown(
    delay: Duration,
    cmd_rx: &mut mpsc::UnboundedReceiver<SevenTvEventCommand>,
    catalogs: &SevenTvLiveCatalogs,
) -> bool {
    let sleep = tokio::time::sleep(delay);
    tokio::pin!(sleep);
    loop {
        tokio::select! {
            () = &mut sleep => return false,
            maybe_cmd = cmd_rx.recv() => {
                match maybe_cmd {
                    Some(SevenTvEventCommand::Shutdown) | None => return true,
                    Some(SevenTvEventCommand::TrackChannel {
                        platform,
                        channel_id,
                        seven_tv_user_id,
                        emote_set_id,
                        emote_set_name,
                        initial_emotes,
                    }) => {
                        catalogs.upsert_channel(TrackedSevenTvChannel {
                            platform,
                            channel_id,
                            seven_tv_user_id,
                            emote_set_id,
                            emote_set_name,
                            emotes: initial_emotes,
                        });
                    }
                    Some(SevenTvEventCommand::UntrackChannel { platform, channel_id }) => {
                        catalogs.remove_channel(platform, &channel_id);
                    }
                }
            }
        }
    }
}
