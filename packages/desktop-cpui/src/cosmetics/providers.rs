use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{Mutex, Notify};

use crate::config::{
    DEFAULT_BTTV_API_URL, DEFAULT_FFZ_API_URL, DEFAULT_KICK_API_URL, DEFAULT_TWITCH_HELIX_URL,
    DESKTOP_CLIENT_SECRET_HEADER,
};
use crate::model::{
    ChatBadge, CommunityBadgePreferences, EmoteCatalogEntry, EmoteProvider, EmoteSource, Platform,
};
use crate::store::{GLOBAL_TWITCH_BADGE_SCOPE, TwitchBadgeCatalogStore};

const TWITCH_GLOBAL_BADGE_TTL_SECS: i64 = 2 * 60 * 60;
const TWITCH_CHANNEL_BADGE_TTL_SECS: i64 = 45 * 60;
const COMMUNITY_BADGE_TTL: Duration = Duration::from_secs(30 * 60);
const AVATAR_CACHE_CAPACITY: usize = 2_000;
const AVATAR_POSITIVE_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const AVATAR_NEGATIVE_TTL: Duration = Duration::from_secs(10 * 60);

const BTTV_ZERO_WIDTH_NAMES: &[&str] = &[
    "SoSnowy",
    "IceCold",
    "SantaHat",
    "TopHat",
    "ReinDeer",
    "CandyCane",
    "cvMask",
    "cvHazmat",
];

const FFZAP_DEVELOPER_ID: &str = "26964566";
const FFZAP_HELPER_IDS: &[&str] = &["11819690", "36442149", "29519423", "22025290", "4867723"];

const CHATSEN_PRIORITY_ORDER: &[&str] = &[
    "developer",
    "early_supporter",
    "performance_artist",
    "early_bird",
    "relaxo",
    "patreon_tier4",
    "patreon_tier3s",
    "patreon_tier3",
    "patreon_tier2s",
    "patreon_tier2",
    "patreon_tier1s",
    "patreon_tier1",
];

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("HTTP request failed: {0}")]
    Http(String),
    #[error("HTTP status {0}")]
    HttpStatus(u16),
    #[error("invalid JSON: {0}")]
    InvalidJson(String),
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

fn clamp_aspect(width: Option<f64>, height: Option<f64>) -> f32 {
    match (width, height) {
        (Some(w), Some(h)) if w.is_finite() && h.is_finite() && h > 0.0 => {
            ((w / h) as f32).clamp(0.1, 10.0)
        }
        _ => 1.0,
    }
}

// ============================================================
// BTTV Emotes & Badges
// ============================================================

pub fn is_bttv_zero_width(name: &str) -> bool {
    BTTV_ZERO_WIDTH_NAMES.contains(&name)
}

pub fn parse_bttv_emotes(value: &Value, global: bool) -> Vec<EmoteCatalogEntry> {
    let items: Vec<&Value> = if let Some(arr) = value.as_array() {
        arr.iter().collect()
    } else {
        let mut combined = Vec::new();
        if let Some(ch) = value.get("channelEmotes").and_then(Value::as_array) {
            combined.extend(ch.iter());
        }
        if let Some(sh) = value.get("sharedEmotes").and_then(Value::as_array) {
            combined.extend(sh.iter());
        }
        combined
    };

    items
        .into_iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?.trim();
            let code = item.get("code")?.as_str()?.trim();
            if id.is_empty() || code.is_empty() {
                return None;
            }
            let animated = item
                .get("animated")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || item.get("imageType").and_then(Value::as_str) == Some("gif");
            let width = item.get("width").and_then(Value::as_f64);
            let height = item.get("height").and_then(Value::as_f64);
            Some(EmoteCatalogEntry {
                id: id.to_string(),
                name: code.to_string(),
                image_url: format!(
                    "https://cdn.betterttv.net/emote/{}/3x.webp",
                    urlencoding::encode(id)
                ),
                animated,
                zero_width: is_bttv_zero_width(code),
                aspect_ratio: Some(clamp_aspect(width, height)),
                provider: Some(EmoteProvider::Bttv),
                source: Some(if global {
                    EmoteSource::Global
                } else {
                    EmoteSource::Bttv
                }),
                original_name: None,
                locked: false,
                tier: None,
                twitch_emote_type: None,
            })
        })
        .collect()
}

pub fn parse_bttv_badges(value: &Value) -> HashMap<String, Vec<ChatBadge>> {
    let mut index: HashMap<String, Vec<ChatBadge>> = HashMap::new();
    let Some(arr) = value.as_array() else {
        return index;
    };
    for item in arr {
        let Some(provider_id) = item
            .get("providerId")
            .and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(badge) = item.get("badge") else {
            continue;
        };
        let Some(svg_url) = badge
            .get("svg")
            .and_then(Value::as_str)
            .and_then(normalize_https)
        else {
            continue;
        };
        let badge_type = badge
            .get("type")
            .and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .unwrap_or_else(|| "badge".to_string());
        let description = badge
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("BetterTTV")
            .to_string();
        index.entry(provider_id).or_default().push(ChatBadge {
            id: format!("bttv:{badge_type}"),
            badge_type: "bttv".to_string(),
            text: description,
            description: None,
            image_url: Some(svg_url),
        });
    }
    index
}

// ============================================================
// FFZ Emotes & Badges
// ============================================================

#[derive(Debug, Clone, Default)]
pub struct FfzBadgeCatalog {
    pub by_user_key: HashMap<String, Vec<ChatBadge>>,
    pub by_badge_id: HashMap<String, ChatBadge>,
}

#[derive(Debug, Clone, Default)]
pub struct FfzRoomBadges {
    pub moderator: Option<ChatBadge>,
    pub vip: Option<ChatBadge>,
    pub users: HashMap<String, Vec<ChatBadge>>,
}

pub fn parse_ffz_emotes(value: &Value, global: bool) -> Vec<EmoteCatalogEntry> {
    let default_sets: HashSet<String> = value
        .get("default_sets")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .or_else(|| v.as_u64().map(|n| n.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();

    let Some(sets) = value.get("sets").and_then(Value::as_object) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for set in sets.values() {
        let set_id = set
            .get("id")
            .and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            })
            .unwrap_or_default();
        if global && !default_sets.contains(&set_id) {
            continue;
        }
        let Some(emoticons) = set.get("emoticons").and_then(Value::as_array) else {
            continue;
        };
        for emote in emoticons {
            let id = emote.get("id").and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            });
            let name = emote.get("name").and_then(Value::as_str).map(str::trim);
            let (Some(id), Some(name)) = (id, name) else {
                continue;
            };
            if id.is_empty() || name.is_empty() {
                continue;
            }
            let animated_map = emote.get("animated").and_then(Value::as_object);
            let has_animated = animated_map.is_some_and(|m| !m.is_empty());
            let urls_map = if has_animated {
                animated_map
            } else {
                emote.get("urls").and_then(Value::as_object)
            };
            let image_url = urls_map
                .and_then(|m| {
                    m.get("4")
                        .or_else(|| m.get("2"))
                        .or_else(|| m.get("1"))
                        .and_then(Value::as_str)
                })
                .and_then(normalize_https);
            let Some(image_url) = image_url else {
                continue;
            };
            let modifier = emote
                .get("modifier")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let width = emote.get("width").and_then(Value::as_f64);
            let height = emote.get("height").and_then(Value::as_f64);

            out.push(EmoteCatalogEntry {
                id,
                name: name.to_string(),
                image_url,
                animated: has_animated,
                zero_width: modifier,
                aspect_ratio: Some(clamp_aspect(width, height)),
                provider: Some(EmoteProvider::Ffz),
                source: Some(if global {
                    EmoteSource::Global
                } else {
                    EmoteSource::Ffz
                }),
                original_name: None,
                locked: false,
                tier: None,
                twitch_emote_type: None,
            });
        }
    }
    out
}

pub fn parse_ffz_badges(value: &Value) -> FfzBadgeCatalog {
    let mut catalog = FfzBadgeCatalog::default();
    if let Some(badges) = value.get("badges").and_then(Value::as_array) {
        for item in badges {
            let Some(id) = item.get("id").and_then(|v| {
                v.as_str()
                    .map(str::to_string)
                    .or_else(|| v.as_u64().map(|n| n.to_string()))
            }) else {
                continue;
            };
            let urls = item.get("urls").and_then(Value::as_object);
            let image_url = urls
                .and_then(|m| m.get("4").or_else(|| m.get("2")).or_else(|| m.get("1")))
                .or_else(|| item.get("image"))
                .and_then(Value::as_str)
                .and_then(normalize_https);
            let Some(image_url) = image_url else {
                continue;
            };
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("FrankerFaceZ")
                .to_string();
            catalog.by_badge_id.insert(
                id.clone(),
                ChatBadge {
                    id: format!("ffz:{id}"),
                    badge_type: "ffz".to_string(),
                    text: title,
                    description: None,
                    image_url: Some(image_url),
                },
            );
        }
    }

    if let Some(users) = value.get("users").and_then(Value::as_object) {
        for (badge_id, list) in users {
            let Some(badge) = catalog.by_badge_id.get(badge_id).cloned() else {
                continue;
            };
            if let Some(arr) = list.as_array() {
                for user in arr {
                    let key = user
                        .as_str()
                        .map(|s| s.to_ascii_lowercase())
                        .or_else(|| user.as_u64().map(|n| n.to_string()));
                    if let Some(k) = key {
                        catalog
                            .by_user_key
                            .entry(k)
                            .or_default()
                            .push(badge.clone());
                    }
                }
            }
        }
    }
    catalog
}

pub fn parse_ffz_room_badges(
    channel_id: &str,
    room_value: &Value,
    global_catalog: &FfzBadgeCatalog,
) -> FfzRoomBadges {
    let mut out = FfzRoomBadges::default();
    let Some(room) = room_value.get("room") else {
        return out;
    };

    let make_role_badge = |field: &str, role: &str, label: &str| -> Option<ChatBadge> {
        let urls = room.get(field)?.as_object()?;
        let image_url = urls
            .get("4")
            .or_else(|| urls.get("2"))
            .or_else(|| urls.get("1"))
            .and_then(Value::as_str)
            .and_then(normalize_https)?;
        Some(ChatBadge {
            id: format!("ffz:{channel_id}:{role}"),
            badge_type: role.to_string(),
            text: label.to_string(),
            description: None,
            image_url: Some(image_url),
        })
    };

    out.moderator = make_role_badge("mod_urls", "moderator", "Moderator");
    out.vip = make_role_badge("vip_badge", "vip", "VIP");

    if let Some(user_badge_ids) = room.get("user_badge_ids").and_then(Value::as_object) {
        for (badge_id, ids) in user_badge_ids {
            let Some(badge) = global_catalog.by_badge_id.get(badge_id).cloned() else {
                continue;
            };
            if let Some(arr) = ids.as_array() {
                for uid in arr {
                    if let Some(id_str) = uid
                        .as_str()
                        .map(str::to_string)
                        .or_else(|| uid.as_u64().map(|n| n.to_string()))
                    {
                        out.users.entry(id_str).or_default().push(badge.clone());
                    }
                }
            }
        }
    }
    out
}

// ============================================================
// Community Badges (FFZ:AP, DankChat, Chatsen, Homies, Twir)
// ============================================================

fn valid_twitch_user_id(v: &Value) -> Option<String> {
    let s = v
        .as_str()
        .map(str::trim)
        .map(str::to_string)
        .or_else(|| v.as_u64().map(|n| n.to_string()))?;
    if !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit()) {
        Some(s)
    } else {
        None
    }
}

pub fn index_ffzap_badges(value: &Value) -> HashSet<String> {
    let mut ids = HashSet::new();
    if let Some(arr) = value.as_array() {
        for item in arr.iter().take(50_000) {
            if let Some(uid) = item.get("id").and_then(valid_twitch_user_id) {
                ids.insert(uid);
            }
        }
    }
    ids
}

pub fn build_ffzap_badge(user_id: &str) -> ChatBadge {
    let text = if user_id == FFZAP_DEVELOPER_ID {
        "FFZ:AP Developer"
    } else if FFZAP_HELPER_IDS.contains(&user_id) {
        "FFZ:AP Helper"
    } else {
        "FFZ:AP Supporter"
    };
    ChatBadge {
        id: format!("ffzap:{user_id}"),
        badge_type: "ffzap".to_string(),
        text: text.to_string(),
        description: None,
        image_url: Some(format!("https://api.ffzap.com/v1/user/badge/{user_id}/3")),
    }
}

pub fn index_dankchat_badges(value: &Value) -> HashMap<String, Vec<ChatBadge>> {
    let mut index: HashMap<String, Vec<ChatBadge>> = HashMap::new();
    let Some(arr) = value.as_array() else {
        return index;
    };
    for item in arr.iter().take(50_000) {
        let name = item
            .get("type")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if name.is_empty() || name == "DankChat Top Supporter" {
            continue;
        }
        let Some(image_url) = item
            .get("url")
            .and_then(Value::as_str)
            .and_then(normalize_https)
        else {
            continue;
        };
        let badge = ChatBadge {
            id: format!("dankchat:{name}"),
            badge_type: "dankchat".to_string(),
            text: name.to_string(),
            description: None,
            image_url: Some(image_url),
        };
        if let Some(users) = item.get("users").and_then(Value::as_array) {
            for user in users.iter().take(200_000) {
                if let Some(uid) = valid_twitch_user_id(user) {
                    index.entry(uid).or_insert_with(|| vec![badge.clone()]);
                }
            }
        }
    }
    index
}

pub fn index_chatsen_badges(value: &Value) -> HashMap<String, Vec<ChatBadge>> {
    let mut defs: HashMap<String, (ChatBadge, usize)> = HashMap::new();
    if let Some(badges) = value.get("badges").and_then(Value::as_array) {
        for item in badges.iter().take(50_000) {
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let Some(image_url) = item
                .get("image")
                .and_then(Value::as_str)
                .and_then(normalize_https)
            else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            let title = item
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(name);
            let description = item
                .get("description")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let priority = CHATSEN_PRIORITY_ORDER
                .iter()
                .position(|&p| p == name)
                .unwrap_or(999);
            defs.insert(
                name.to_string(),
                (
                    ChatBadge {
                        id: format!("chatsen:{name}"),
                        badge_type: "chatsen".to_string(),
                        text: title.to_string(),
                        description,
                        image_url: Some(image_url),
                    },
                    priority,
                ),
            );
        }
    }

    let mut index: HashMap<String, Vec<ChatBadge>> = HashMap::new();
    if let Some(users) = value.get("users").and_then(Value::as_array) {
        for user in users.iter().take(50_000) {
            let Some(uid) = user.get("id").and_then(valid_twitch_user_id) else {
                continue;
            };
            let mut best: Option<&(ChatBadge, usize)> = None;
            if let Some(assigned) = user.get("badges").and_then(Value::as_array) {
                for a in assigned.iter().take(128) {
                    if let Some(bname) = a.get("badgeName").and_then(Value::as_str)
                        && let Some(def) = defs.get(bname)
                        && best.is_none_or(|b| def.1 < b.1)
                    {
                        best = Some(def);
                    }
                }
            }
            if let Some((badge, _)) = best {
                index.insert(uid, vec![badge.clone()]);
            }
        }
    }
    index
}

pub fn index_homies_badges(value: &Value) -> HashMap<String, Vec<ChatBadge>> {
    let mut index: HashMap<String, Vec<ChatBadge>> = HashMap::new();
    let entries = value
        .as_array()
        .or_else(|| value.get("badges").and_then(Value::as_array));
    let Some(entries) = entries else {
        return index;
    };
    for item in entries.iter().take(20_000) {
        let Some(uid) = item.get("userId").and_then(valid_twitch_user_id) else {
            continue;
        };
        let image_url = item
            .get("image3")
            .or_else(|| item.get("image2"))
            .or_else(|| item.get("image1"))
            .and_then(Value::as_str)
            .and_then(normalize_https);
        let Some(image_url) = image_url else {
            continue;
        };
        let badge_id = format!(
            "homies-custom:{}",
            item.get("badgeId")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(&uid)
        );
        let tooltip = item
            .get("tooltip")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Homies Custom Badge");
        // Last-wins matching Leafyrino/TwirChat desktop.
        index.insert(
            uid,
            vec![ChatBadge {
                id: badge_id,
                badge_type: "homies".to_string(),
                text: tooltip.to_string(),
                description: None,
                image_url: Some(image_url),
            }],
        );
    }
    index
}

pub fn index_twir_badges(value: &Value) -> HashMap<String, Vec<ChatBadge>> {
    let mut index: HashMap<String, Vec<ChatBadge>> = HashMap::new();
    let Some(arr) = value.as_array() else {
        return index;
    };
    for item in arr.iter().take(50_000) {
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let Some(image_url) = item
            .get("url")
            .and_then(Value::as_str)
            .and_then(normalize_https)
        else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Twir Badge");
        let badge = ChatBadge {
            id: format!("twir:{id}"),
            badge_type: "twir".to_string(),
            text: name.to_string(),
            description: None,
            image_url: Some(image_url),
        };
        if let Some(users) = item.get("users").and_then(Value::as_array) {
            for user in users.iter().take(200_000) {
                if let Some(uid) = valid_twitch_user_id(user) {
                    let entry = index.entry(uid).or_default();
                    if !entry.iter().any(|b| b.id == badge.id) {
                        entry.push(badge.clone());
                    }
                }
            }
        }
    }
    index
}

#[derive(Default)]
struct CommunityBadgeCaches {
    ffzap: Option<(HashSet<String>, Instant)>,
    dankchat: Option<(HashMap<String, Vec<ChatBadge>>, Instant)>,
    chatsen: Option<(HashMap<String, Vec<ChatBadge>>, Instant)>,
    homies: Option<(HashMap<String, Vec<ChatBadge>>, Instant)>,
    twir: Option<(HashMap<String, Vec<ChatBadge>>, Instant)>,
}

// ============================================================
// Twitch Badges (SQLite-backed) & Helix Emotes
// ============================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwitchAuthContext {
    pub access_token: String,
    pub client_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwitchSubEmoteEntry {
    pub entry: EmoteCatalogEntry,
    pub tier: Option<u8>,
}

/// Parses Helix `/chat/badges/global` or `/chat/badges?broadcaster_id=` payload (or backend
/// `/api/twitch/badges` `{ data: [...] }` or flat badge map) into `"set_id/version_id" -> ChatBadge`.
pub fn parse_twitch_badges_payload(payload: &Value) -> HashMap<String, ChatBadge> {
    let mut out = HashMap::new();
    let sets = payload
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| payload.as_array());
    if let Some(sets) = sets {
        for set in sets {
            let Some(set_id) = set.get("set_id").and_then(Value::as_str) else {
                continue;
            };
            let Some(versions) = set.get("versions").and_then(Value::as_array) else {
                continue;
            };
            for ver in versions {
                let Some(ver_id) = ver.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let image_url = ver
                    .get("image_url_2x")
                    .or_else(|| ver.get("image_url_4x"))
                    .or_else(|| ver.get("image_url_1x"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let title = ver
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or(set_id)
                    .to_string();
                let description = ver
                    .get("description")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let key = format!("{set_id}/{ver_id}");
                out.insert(
                    key.clone(),
                    ChatBadge {
                        id: key,
                        badge_type: set_id.to_string(),
                        text: title,
                        description,
                        image_url,
                    },
                );
            }
        }
        return out;
    }

    // Also support pre-flattened map `{ "subscriber/0": ChatBadge }` from backend proxy.
    if let Some(obj) = payload.as_object() {
        for (k, v) in obj {
            if let Ok(badge) = serde_json::from_value::<ChatBadge>(v.clone()) {
                out.insert(k.clone(), badge);
            }
        }
    }
    out
}

pub fn parse_twitch_helix_emotes(
    payload: &Value,
    source: EmoteSource,
    unlocked_ids: Option<&HashSet<String>>,
) -> Vec<TwitchSubEmoteEntry> {
    let template = payload.get("template").and_then(Value::as_str).unwrap_or(
        "https://static-cdn.jtvnw.net/emoticons/v2/{{id}}/{{format}}/{{theme_mode}}/{{scale}}",
    );
    let Some(data) = payload.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    data.iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?;
            let name = item.get("name")?.as_str()?;
            let formats = item.get("format").and_then(Value::as_array);
            let animated =
                formats.is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some("animated")));
            let format_str = if animated { "animated" } else { "static" };
            let image_url = template
                .replace("{{id}}", id)
                .replace("{{format}}", format_str)
                .replace("{{theme_mode}}", "dark")
                .replace("{{scale}}", "3.0");
            let tier = item
                .get("tier")
                .and_then(Value::as_str)
                .and_then(|t| match t {
                    "1000" => Some(1),
                    "2000" => Some(2),
                    "3000" => Some(3),
                    _ => None,
                });
            let emote_type = item
                .get("emote_type")
                .and_then(Value::as_str)
                .map(str::to_string);
            let is_sub_emote = emote_type.as_deref() == Some("subscriptions") || tier.is_some();
            let locked = is_sub_emote && unlocked_ids.is_some_and(|set| !set.contains(id));

            Some(TwitchSubEmoteEntry {
                entry: EmoteCatalogEntry {
                    id: id.to_string(),
                    name: name.to_string(),
                    image_url,
                    animated,
                    zero_width: false,
                    aspect_ratio: Some(1.0),
                    provider: Some(EmoteProvider::Twitch),
                    source: Some(source),
                    original_name: None,
                    locked,
                    tier,
                    twitch_emote_type: emote_type,
                },
                tier,
            })
        })
        .collect()
}

// ============================================================
// Combined Providers Service (BTTV + FFZ + Twitch + Community)
// ============================================================

type TimedBadgeMapCache = Arc<Mutex<Option<(HashMap<String, Vec<ChatBadge>>, Instant)>>>;

#[derive(Clone)]
pub struct EmoteProvidersClient {
    http: reqwest::Client,
    bttv_api_url: String,
    ffz_api_url: String,
    twitch_helix_url: String,
    backend_url: String,
    client_secret: Option<String>,
    badge_store: Option<TwitchBadgeCatalogStore>,
    community_caches: Arc<Mutex<CommunityBadgeCaches>>,
    bttv_badges_cache: TimedBadgeMapCache,
    ffz_badges_cache: Arc<Mutex<Option<(FfzBadgeCatalog, Instant)>>>,
}

impl EmoteProvidersClient {
    pub fn new(
        bttv_api_url: impl Into<String>,
        ffz_api_url: impl Into<String>,
        twitch_helix_url: impl Into<String>,
        backend_url: impl Into<String>,
        client_secret: Option<String>,
        badge_store: Option<TwitchBadgeCatalogStore>,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .user_agent("TwirChat-CPUI/0.1")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            bttv_api_url: bttv_api_url.into().trim_end_matches('/').to_string(),
            ffz_api_url: ffz_api_url.into().trim_end_matches('/').to_string(),
            twitch_helix_url: twitch_helix_url.into().trim_end_matches('/').to_string(),
            backend_url: backend_url.into().trim_end_matches('/').to_string(),
            client_secret,
            badge_store,
            community_caches: Arc::new(Mutex::new(CommunityBadgeCaches::default())),
            bttv_badges_cache: Arc::new(Mutex::new(None)),
            ffz_badges_cache: Arc::new(Mutex::new(None)),
        }
    }

    pub fn default_client(badge_store: Option<TwitchBadgeCatalogStore>) -> Self {
        Self::new(
            DEFAULT_BTTV_API_URL,
            DEFAULT_FFZ_API_URL,
            DEFAULT_TWITCH_HELIX_URL,
            crate::config::DEFAULT_BACKEND_URL,
            None,
            badge_store,
        )
    }

    pub async fn fetch_bttv_global(&self) -> Result<Vec<EmoteCatalogEntry>, ProviderError> {
        let url = format!("{}/cached/emotes/global", self.bttv_api_url);
        let val = self.get_json(&url).await?;
        Ok(parse_bttv_emotes(&val, true))
    }

    pub async fn fetch_bttv_channel(
        &self,
        twitch_user_id: &str,
    ) -> Result<Vec<EmoteCatalogEntry>, ProviderError> {
        let url = format!(
            "{}/cached/users/twitch/{}",
            self.bttv_api_url,
            urlencoding::encode(twitch_user_id)
        );
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        if resp.status().as_u16() == 404 {
            return Ok(Vec::new());
        }
        if !resp.status().is_success() {
            return Err(ProviderError::HttpStatus(resp.status().as_u16()));
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
        Ok(parse_bttv_emotes(&val, false))
    }

    pub async fn fetch_ffz_global(&self) -> Result<Vec<EmoteCatalogEntry>, ProviderError> {
        let url = format!("{}/set/global", self.ffz_api_url);
        let val = self.get_json(&url).await?;
        Ok(parse_ffz_emotes(&val, true))
    }

    pub async fn fetch_ffz_room(
        &self,
        channel_login_or_id: &str,
    ) -> Result<(Vec<EmoteCatalogEntry>, FfzRoomBadges), ProviderError> {
        let clean = channel_login_or_id.trim_start_matches('#');
        let url = if clean.bytes().all(|b| b.is_ascii_digit()) {
            format!(
                "{}/room/id/{}",
                self.ffz_api_url,
                urlencoding::encode(clean)
            )
        } else {
            format!(
                "{}/room/{}",
                self.ffz_api_url,
                urlencoding::encode(&clean.to_ascii_lowercase())
            )
        };
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        if resp.status().as_u16() == 404 {
            return Ok((Vec::new(), FfzRoomBadges::default()));
        }
        if !resp.status().is_success() {
            return Err(ProviderError::HttpStatus(resp.status().as_u16()));
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
        let emotes = parse_ffz_emotes(&val, false);
        let ffz_global = self.get_ffz_badges().await.unwrap_or_default();
        let room_badges = parse_ffz_room_badges(clean, &val, &ffz_global);
        Ok((emotes, room_badges))
    }

    pub async fn get_bttv_badges(&self) -> Result<HashMap<String, Vec<ChatBadge>>, ProviderError> {
        {
            let guard = self.bttv_badges_cache.lock().await;
            if let Some((map, exp)) = guard.as_ref()
                && *exp > Instant::now()
            {
                return Ok(map.clone());
            }
        }
        let url = format!("{}/cached/badges", self.bttv_api_url);
        let val = self.get_json(&url).await?;
        let parsed = parse_bttv_badges(&val);
        let mut guard = self.bttv_badges_cache.lock().await;
        *guard = Some((parsed.clone(), Instant::now() + COMMUNITY_BADGE_TTL));
        Ok(parsed)
    }

    pub async fn get_ffz_badges(&self) -> Result<FfzBadgeCatalog, ProviderError> {
        {
            let guard = self.ffz_badges_cache.lock().await;
            if let Some((cat, exp)) = guard.as_ref()
                && *exp > Instant::now()
            {
                return Ok(cat.clone());
            }
        }
        let url = format!("{}/badges", self.ffz_api_url);
        let val = self.get_json(&url).await?;
        let parsed = parse_ffz_badges(&val);
        let mut guard = self.ffz_badges_cache.lock().await;
        *guard = Some((parsed.clone(), Instant::now() + COMMUNITY_BADGE_TTL));
        Ok(parsed)
    }

    /// Resolves BTTV, FFZ, and all enabled community badges for a Twitch user.
    pub async fn get_provider_and_community_badges(
        &self,
        platform: Platform,
        user_id: &str,
        username: Option<&str>,
        prefs: &CommunityBadgePreferences,
        badges_enabled: bool,
    ) -> Vec<ChatBadge> {
        if platform != Platform::Twitch || !badges_enabled || user_id.is_empty() {
            return Vec::new();
        }
        let mut result = Vec::new();

        if let Ok(bttv) = self.get_bttv_badges().await
            && let Some(list) = bttv.get(user_id)
        {
            result.extend(list.iter().cloned());
        }

        if let Ok(ffz) = self.get_ffz_badges().await {
            let mut seen = HashSet::new();
            for key in [
                Some(user_id.to_ascii_lowercase()),
                username.map(str::to_ascii_lowercase),
            ]
            .into_iter()
            .flatten()
            {
                if let Some(list) = ffz.by_user_key.get(&key) {
                    for b in list {
                        if seen.insert(b.id.clone()) {
                            result.push(b.clone());
                        }
                    }
                }
            }
        }

        if prefs.ffzap {
            let ids = self.get_ffzap_ids().await;
            if ids.contains(user_id) {
                result.push(build_ffzap_badge(user_id));
            }
        }
        if prefs.dankchat {
            let map = self.get_dankchat_map().await;
            if let Some(list) = map.get(user_id) {
                result.extend(list.iter().cloned());
            }
        }
        if prefs.chatsen {
            let map = self.get_chatsen_map().await;
            if let Some(list) = map.get(user_id) {
                result.extend(list.iter().cloned());
            }
        }
        if prefs.homies {
            let map = self.get_homies_map().await;
            if let Some(list) = map.get(user_id) {
                result.extend(list.iter().cloned());
            }
        }
        if prefs.twir {
            let map = self.get_twir_map().await;
            if let Some(list) = map.get(user_id) {
                result.extend(list.iter().cloned());
            }
        }

        result
    }

    async fn get_ffzap_ids(&self) -> HashSet<String> {
        {
            let guard = self.community_caches.lock().await;
            if let Some((set, exp)) = &guard.ffzap
                && *exp > Instant::now()
            {
                return set.clone();
            }
        }
        let parsed = self
            .get_json("https://api.ffzap.com/v1/supporters")
            .await
            .map(|v| index_ffzap_badges(&v))
            .unwrap_or_default();
        let mut guard = self.community_caches.lock().await;
        guard.ffzap = Some((parsed.clone(), Instant::now() + COMMUNITY_BADGE_TTL));
        parsed
    }

    async fn get_dankchat_map(&self) -> HashMap<String, Vec<ChatBadge>> {
        {
            let guard = self.community_caches.lock().await;
            if let Some((m, exp)) = &guard.dankchat
                && *exp > Instant::now()
            {
                return m.clone();
            }
        }
        let parsed = self
            .get_json("https://flxrs.com/api/badges")
            .await
            .map(|v| index_dankchat_badges(&v))
            .unwrap_or_default();
        let mut guard = self.community_caches.lock().await;
        guard.dankchat = Some((parsed.clone(), Instant::now() + COMMUNITY_BADGE_TTL));
        parsed
    }

    async fn get_chatsen_map(&self) -> HashMap<String, Vec<ChatBadge>> {
        {
            let guard = self.community_caches.lock().await;
            if let Some((m, exp)) = &guard.chatsen
                && *exp > Instant::now()
            {
                return m.clone();
            }
        }
        let parsed = self
            .get_json("https://raw.githubusercontent.com/chatsen/resources/master/assets/data.json")
            .await
            .map(|v| index_chatsen_badges(&v))
            .unwrap_or_default();
        let mut guard = self.community_caches.lock().await;
        guard.chatsen = Some((parsed.clone(), Instant::now() + COMMUNITY_BADGE_TTL));
        parsed
    }

    async fn get_homies_map(&self) -> HashMap<String, Vec<ChatBadge>> {
        {
            let guard = self.community_caches.lock().await;
            if let Some((m, exp)) = &guard.homies
                && *exp > Instant::now()
            {
                return m.clone();
            }
        }
        let parsed = self
            .get_json("https://chatterinohomies.com/api/badges/list")
            .await
            .map(|v| index_homies_badges(&v))
            .unwrap_or_default();
        let mut guard = self.community_caches.lock().await;
        guard.homies = Some((parsed.clone(), Instant::now() + COMMUNITY_BADGE_TTL));
        parsed
    }

    async fn get_twir_map(&self) -> HashMap<String, Vec<ChatBadge>> {
        {
            let guard = self.community_caches.lock().await;
            if let Some((m, exp)) = &guard.twir
                && *exp > Instant::now()
            {
                return m.clone();
            }
        }
        let parsed = self
            .get_json("https://twir.app/api/v1/public/badges")
            .await
            .map(|v| index_twir_badges(&v))
            .unwrap_or_default();
        let mut guard = self.community_caches.lock().await;
        guard.twir = Some((parsed.clone(), Instant::now() + COMMUNITY_BADGE_TTL));
        parsed
    }

    /// Loads global Twitch badges, checking `TwitchBadgeCatalogStore` in SQLite (2h TTL) first,
    /// then fetching via direct Helix (when authenticated) or backend `/api/twitch/badges`.
    pub async fn fetch_twitch_global_badges(
        &self,
        auth: Option<&TwitchAuthContext>,
    ) -> Result<HashMap<String, ChatBadge>, ProviderError> {
        let now_secs = Utc::now().timestamp();
        if let Some(store) = &self.badge_store
            && let Ok(Some(cached)) = store.read(GLOBAL_TWITCH_BADGE_SCOPE)
            && now_secs - cached.fetched_at < TWITCH_GLOBAL_BADGE_TTL_SECS
        {
            return Ok(parse_twitch_badges_payload(&cached.payload));
        }

        let payload = if let Some(auth) = auth {
            let url = format!("{}/chat/badges/global", self.twitch_helix_url);
            self.get_helix_json(&url, auth).await?
        } else {
            let url = format!("{}/api/twitch/badges", self.backend_url);
            self.get_backend_json(&url).await?
        };

        if let Some(store) = &self.badge_store {
            let _ = store.write(GLOBAL_TWITCH_BADGE_SCOPE, &payload, now_secs);
        }
        Ok(parse_twitch_badges_payload(&payload))
    }

    /// Loads channel Twitch badges, checking `TwitchBadgeCatalogStore` in SQLite (`channel:<login>`,
    /// 45m TTL) first, then fetching via direct Helix `/chat/badges?broadcaster_id=` or backend
    /// `/api/twitch/badges?broadcasterLogin=<login>&scope=channel`.
    pub async fn fetch_twitch_channel_badges(
        &self,
        channel_login: &str,
        broadcaster_id: Option<&str>,
        auth: Option<&TwitchAuthContext>,
    ) -> Result<HashMap<String, ChatBadge>, ProviderError> {
        let login = channel_login.trim_start_matches('#').to_ascii_lowercase();
        let scope = format!("channel:{login}");
        let now_secs = Utc::now().timestamp();

        if let Some(store) = &self.badge_store
            && let Ok(Some(cached)) = store.read(&scope)
            && now_secs - cached.fetched_at < TWITCH_CHANNEL_BADGE_TTL_SECS
        {
            return Ok(parse_twitch_badges_payload(&cached.payload));
        }

        let payload = match (auth, broadcaster_id) {
            (Some(auth), Some(bid)) if !bid.is_empty() => {
                let url = format!(
                    "{}/chat/badges?broadcaster_id={}",
                    self.twitch_helix_url,
                    urlencoding::encode(bid)
                );
                self.get_helix_json(&url, auth).await?
            }
            _ => {
                let url = format!(
                    "{}/api/twitch/badges?broadcasterLogin={}&scope=channel",
                    self.backend_url,
                    urlencoding::encode(&login)
                );
                self.get_backend_json(&url).await?
            }
        };

        if let Some(store) = &self.badge_store {
            let _ = store.write(&scope, &payload, now_secs);
        }
        Ok(parse_twitch_badges_payload(&payload))
    }

    /// Fetches Twitch global, channel, and user-unlocked emotes from Helix for `EmotePicker`,
    /// marking tier 1/2/3 & locked subscriber emotes.
    pub async fn fetch_twitch_helix_emotes(
        &self,
        auth: &TwitchAuthContext,
        broadcaster_id: Option<&str>,
        user_id: Option<&str>,
    ) -> Result<
        (
            Vec<EmoteCatalogEntry>,
            Vec<TwitchSubEmoteEntry>,
            Vec<EmoteCatalogEntry>,
        ),
        ProviderError,
    > {
        let global_url = format!("{}/chat/emotes/global", self.twitch_helix_url);
        let global_json = self.get_helix_json(&global_url, auth).await?;
        let global_emotes: Vec<EmoteCatalogEntry> =
            parse_twitch_helix_emotes(&global_json, EmoteSource::Global, None)
                .into_iter()
                .map(|e| e.entry)
                .collect();

        let mut user_emotes = Vec::new();
        let mut unlocked_ids = HashSet::new();
        if let Some(uid) = user_id.filter(|s| !s.is_empty()) {
            let mut cursor: Option<String> = None;
            for _ in 0..8 {
                let mut url = format!(
                    "{}/chat/emotes/user?user_id={}",
                    self.twitch_helix_url,
                    urlencoding::encode(uid)
                );
                if let Some(bid) = broadcaster_id.filter(|s| !s.is_empty()) {
                    url.push_str("&broadcaster_id=");
                    url.push_str(&urlencoding::encode(bid));
                }
                if let Some(ref c) = cursor {
                    url.push_str("&after=");
                    url.push_str(&urlencoding::encode(c));
                }
                let page = self.get_helix_json(&url, auth).await?;
                let parsed = parse_twitch_helix_emotes(&page, EmoteSource::Collectibles, None);
                for item in parsed {
                    unlocked_ids.insert(item.entry.id.clone());
                    user_emotes.push(item.entry);
                }
                cursor = page
                    .get("pagination")
                    .and_then(|p| p.get("cursor"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                if cursor.is_none() {
                    break;
                }
            }
        }

        let mut channel_emotes = Vec::new();
        if let Some(bid) = broadcaster_id.filter(|s| !s.is_empty()) {
            let ch_url = format!(
                "{}/chat/emotes?broadcaster_id={}",
                self.twitch_helix_url,
                urlencoding::encode(bid)
            );
            let ch_json = self.get_helix_json(&ch_url, auth).await?;
            let unlocked_ref = if user_id.is_some() {
                Some(&unlocked_ids)
            } else {
                None
            };
            channel_emotes =
                parse_twitch_helix_emotes(&ch_json, EmoteSource::Channel, unlocked_ref);
        }

        Ok((global_emotes, channel_emotes, user_emotes))
    }

    async fn get_json(&self, url: &str) -> Result<Value, ProviderError> {
        let resp = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(ProviderError::HttpStatus(resp.status().as_u16()));
        }
        resp.json()
            .await
            .map_err(|e| ProviderError::InvalidJson(e.to_string()))
    }

    async fn get_helix_json(
        &self,
        url: &str,
        auth: &TwitchAuthContext,
    ) -> Result<Value, ProviderError> {
        let resp = self
            .http
            .get(url)
            .header("Authorization", format!("Bearer {}", auth.access_token))
            .header("Client-Id", &auth.client_id)
            .send()
            .await
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(ProviderError::HttpStatus(resp.status().as_u16()));
        }
        resp.json()
            .await
            .map_err(|e| ProviderError::InvalidJson(e.to_string()))
    }

    async fn get_backend_json(&self, url: &str) -> Result<Value, ProviderError> {
        let mut req = self.http.get(url);
        if let Some(secret) = &self.client_secret {
            req = req.header(DESKTOP_CLIENT_SECRET_HEADER, secret);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(ProviderError::HttpStatus(resp.status().as_u16()));
        }
        resp.json()
            .await
            .map_err(|e| ProviderError::InvalidJson(e.to_string()))
    }
}

// ============================================================
// Avatar Resolver (Twitch + Kick, 2,000-entry LRU, in-flight dedup)
// ============================================================

struct AvatarCacheEntry {
    url: Option<String>,
    expires_at: Instant,
}

#[derive(Default)]
struct AvatarCacheState {
    entries: HashMap<(Platform, String), AvatarCacheEntry>,
    order: VecDeque<(Platform, String)>,
    inflight: HashMap<(Platform, String), Arc<Notify>>,
}

impl AvatarCacheState {
    fn get(&mut self, key: &(Platform, String), now: Instant) -> Option<Option<String>> {
        let entry = self.entries.get(key)?;
        if entry.expires_at <= now {
            return None;
        }
        let val = entry.url.clone();
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.clone());
        Some(val)
    }

    fn insert(&mut self, key: (Platform, String), url: Option<String>, ttl: Duration) {
        let expires_at = Instant::now() + ttl;
        if self.entries.contains_key(&key) {
            self.entries
                .insert(key.clone(), AvatarCacheEntry { url, expires_at });
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
            self.order.push_back(key);
            return;
        }
        while self.entries.len() >= AVATAR_CACHE_CAPACITY {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&oldest);
        }
        self.entries
            .insert(key.clone(), AvatarCacheEntry { url, expires_at });
        self.order.push_back(key);
    }
}

#[derive(Clone)]
pub struct AvatarResolver {
    http: reqwest::Client,
    backend_url: String,
    twitch_helix_url: String,
    kick_api_url: String,
    client_secret: Option<String>,
    state: Arc<Mutex<AvatarCacheState>>,
}

impl AvatarResolver {
    pub fn new(
        backend_url: impl Into<String>,
        twitch_helix_url: impl Into<String>,
        kick_api_url: impl Into<String>,
        client_secret: Option<String>,
    ) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(3))
            .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            backend_url: backend_url.into().trim_end_matches('/').to_string(),
            twitch_helix_url: twitch_helix_url.into().trim_end_matches('/').to_string(),
            kick_api_url: kick_api_url.into().trim_end_matches('/').to_string(),
            client_secret,
            state: Arc::new(Mutex::new(AvatarCacheState::default())),
        }
    }

    pub fn default_resolver() -> Self {
        Self::new(
            crate::config::DEFAULT_BACKEND_URL,
            DEFAULT_TWITCH_HELIX_URL,
            DEFAULT_KICK_API_URL,
            None,
        )
    }

    /// Resolves a user's avatar URL with 2,000-entry LRU caching (24h positive / 10m negative)
    /// and in-flight request deduplication.
    pub async fn resolve(
        &self,
        platform: Platform,
        user_id_or_slug: &str,
        twitch_auth: Option<&TwitchAuthContext>,
    ) -> Option<String> {
        let normalized_id = user_id_or_slug.trim().to_ascii_lowercase();
        if normalized_id.is_empty() {
            return None;
        }
        let key = (platform, normalized_id.clone());

        loop {
            let waiter = {
                let mut guard = self.state.lock().await;
                if let Some(hit) = guard.get(&key, Instant::now()) {
                    return hit;
                }
                if let Some(notify) = guard.inflight.get(&key) {
                    Some(Arc::clone(notify))
                } else {
                    guard.inflight.insert(key.clone(), Arc::new(Notify::new()));
                    None
                }
            };
            if let Some(notify) = waiter {
                notify.notified().await;
                continue;
            }
            break;
        }

        let resolved = match platform {
            Platform::Twitch => self.fetch_twitch_avatar(&normalized_id, twitch_auth).await,
            Platform::Kick => self.fetch_kick_avatar(&normalized_id).await,
            _ => None,
        };

        let ttl = if resolved.is_some() {
            AVATAR_POSITIVE_TTL
        } else {
            AVATAR_NEGATIVE_TTL
        };
        let mut guard = self.state.lock().await;
        guard.insert(key.clone(), resolved.clone(), ttl);
        if let Some(notify) = guard.inflight.remove(&key) {
            notify.notify_waiters();
        }
        resolved
    }

    async fn fetch_twitch_avatar(
        &self,
        user_id: &str,
        auth: Option<&TwitchAuthContext>,
    ) -> Option<String> {
        if let Some(auth) = auth {
            let is_numeric = user_id.bytes().all(|b| b.is_ascii_digit());
            let query = if is_numeric {
                format!("id={}", urlencoding::encode(user_id))
            } else {
                format!("login={}", urlencoding::encode(user_id))
            };
            let url = format!("{}/users?{query}", self.twitch_helix_url);
            if let Ok(resp) = self
                .http
                .get(&url)
                .header("Authorization", format!("Bearer {}", auth.access_token))
                .header("Client-Id", &auth.client_id)
                .send()
                .await
                && resp.status().is_success()
                && let Ok(val) = resp.json::<Value>().await
            {
                return val
                    .get("data")
                    .and_then(Value::as_array)
                    .and_then(|arr| arr.first())
                    .and_then(|u| u.get("profile_image_url"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
        }

        let url = format!(
            "{}/api/twitch/user?userId={}",
            self.backend_url,
            urlencoding::encode(user_id)
        );
        let mut req = self.http.get(&url);
        if let Some(secret) = &self.client_secret {
            req = req.header(DESKTOP_CLIENT_SECRET_HEADER, secret);
        }
        let resp = req.send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let val: Value = resp.json().await.ok()?;
        val.get("avatarUrl")
            .or_else(|| val.get("profile_image_url"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    async fn fetch_kick_avatar(&self, slug: &str) -> Option<String> {
        let url = format!(
            "{}/api/v2/channels/{}",
            self.kick_api_url,
            urlencoding::encode(slug)
        );
        let resp = self
            .http
            .get(&url)
            .header("Accept", "application/json")
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let val: Value = resp.json().await.ok()?;
        val.get("user")
            .and_then(|u| u.get("profile_pic"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }
}
