use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::sync::{Arc, RwLock as StdRwLock};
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
    ChatBadge, CommunityBadgePreferences, EmoteCatalogEntry, EmoteOwnerInfo, EmoteProvider,
    EmoteScaleUrls, EmoteSource, InlineEmoteScale, Platform,
};
use crate::store::{GLOBAL_TWITCH_BADGE_SCOPE, TwitchBadgeCatalogStore};

const TWITCH_GLOBAL_BADGE_TTL_SECS: i64 = 2 * 60 * 60;
const TWITCH_CHANNEL_BADGE_TTL_SECS: i64 = 45 * 60;
const TWITCH_USER_EMOTES_TTL: Duration = Duration::from_secs(5 * 60);
const MAX_TWITCH_USER_EMOTE_PAGES: usize = 100;
const MAX_TWITCH_USER_EMOTES: usize = 20_000;
const MAX_TWITCH_OWNER_PROFILES: usize = 2_000;
const PROCESS_GLOBAL_CATALOG_TTL: Duration = Duration::from_secs(365 * 24 * 60 * 60);
const COMMUNITY_BADGE_ERROR_TTL: Duration = Duration::from_secs(60);
const AVATAR_CACHE_CAPACITY: usize = 2_000;
const AVATAR_POSITIVE_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const AVATAR_NEGATIVE_TTL: Duration = Duration::from_secs(10 * 60);

const DEFAULT_FFZAP_BADGES_URL: &str = "https://api.ffzap.com/v1/supporters";
const DEFAULT_DANKCHAT_BADGES_URL: &str = "https://flxrs.com/api/badges";
const DEFAULT_CHATSEN_BADGES_URL: &str =
    "https://raw.githubusercontent.com/chatsen/resources/master/assets/data.json";
const DEFAULT_HOMIES_BADGES_URL: &str = "https://chatterinohomies.com/api/badges/list";
const DEFAULT_TWIR_BADGES_URL: &str = "https://twir.app/api/v1/public/badges";
const DEFAULT_IVR_TWITCH_USER_URL: &str = "https://api.ivr.fi/v2/twitch/user";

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

// ============================================================
// Compact Badge Index Types (Zero-Clone In-Place Lookup)
// ============================================================

/// Compact inline storage for up to 4 deduplicated badge definition indices per user (16 bytes),
/// spilling to a boxed `Vec<u16>` only if a user holds > 4 badges from the same provider.
#[derive(Debug, Clone)]
pub enum SmallBadgeIndices {
    Inline { ids: [u16; 4], len: u8 },
    Heap(Box<Vec<u16>>),
}

impl Default for SmallBadgeIndices {
    fn default() -> Self {
        Self::Inline {
            ids: [0; 4],
            len: 0,
        }
    }
}

impl SmallBadgeIndices {
    pub fn single(idx: u16) -> Self {
        Self::Inline {
            ids: [idx, 0, 0, 0],
            len: 1,
        }
    }

    pub fn as_slice(&self) -> &[u16] {
        match self {
            Self::Inline { ids, len } => &ids[..usize::from(*len)],
            Self::Heap(vec) => vec.as_slice(),
        }
    }

    pub fn push(&mut self, idx: u16) {
        if self.as_slice().contains(&idx) {
            return;
        }
        match self {
            Self::Inline { ids, len } => {
                let n = usize::from(*len);
                if n < 4 {
                    ids[n] = idx;
                    *len += 1;
                } else {
                    let mut v = Vec::with_capacity(6);
                    v.extend_from_slice(ids);
                    v.push(idx);
                    *self = Self::Heap(Box::new(v));
                }
            }
            Self::Heap(vec) => vec.push(idx),
        }
    }

    pub fn replace_single(&mut self, idx: u16) {
        *self = Self::single(idx);
    }
}

/// Memory-compact user -> badges index that deduplicates `ChatBadge` definitions into `defs`
/// and maps numeric Twitch user IDs via `HashMap<u64, SmallBadgeIndices>` (24 bytes/entry)
/// with a `HashMap<Box<str>, SmallBadgeIndices>` fallback for non-numeric keys.
#[derive(Debug, Clone, Default)]
pub struct CompactBadgeIndex {
    pub defs: Vec<ChatBadge>,
    pub by_user_num: HashMap<u64, SmallBadgeIndices>,
    pub by_user_str: HashMap<Box<str>, SmallBadgeIndices>,
}

impl CompactBadgeIndex {
    pub fn user_count(&self) -> usize {
        self.by_user_num.len() + self.by_user_str.len()
    }

    pub fn def_count(&self) -> usize {
        self.defs.len()
    }

    fn push_def(&mut self, badge: ChatBadge) -> Option<u16> {
        let idx = u16::try_from(self.defs.len()).ok()?;
        self.defs.push(badge);
        Some(idx)
    }

    fn assign_user(&mut self, raw_key: &str, def_idx: u16, replace: bool) {
        if let Ok(num) = raw_key.parse::<u64>() {
            if replace {
                self.by_user_num
                    .insert(num, SmallBadgeIndices::single(def_idx));
            } else {
                self.by_user_num.entry(num).or_default().push(def_idx);
            }
        } else if replace {
            self.by_user_str
                .insert(raw_key.into(), SmallBadgeIndices::single(def_idx));
        } else if let Some(slot) = self.by_user_str.get_mut(raw_key) {
            slot.push(def_idx);
        } else {
            self.by_user_str
                .insert(raw_key.into(), SmallBadgeIndices::single(def_idx));
        }
    }

    /// Reads in-place and ONLY clones the 0–4 matched `ChatBadge`s for `user_id`.
    pub fn extend_user_badges(&self, user_id: &str, out: &mut Vec<ChatBadge>) {
        let indices = if let Ok(num) = user_id.parse::<u64>() {
            self.by_user_num.get(&num)
        } else {
            self.by_user_str.get(user_id)
        };
        if let Some(slot) = indices {
            for &idx in slot.as_slice() {
                if let Some(badge) = self.defs.get(usize::from(idx)) {
                    out.push(badge.clone());
                }
            }
        }
    }

    pub fn lookup_user(&self, user_id: &str) -> Vec<ChatBadge> {
        let mut out = Vec::new();
        self.extend_user_badges(user_id, &mut out);
        out
    }

    pub fn to_legacy_map(&self) -> HashMap<String, Vec<ChatBadge>> {
        let mut out = HashMap::with_capacity(self.user_count());
        for (&uid, slot) in &self.by_user_num {
            let badges: Vec<ChatBadge> = slot
                .as_slice()
                .iter()
                .filter_map(|&idx| self.defs.get(usize::from(idx)).cloned())
                .collect();
            if !badges.is_empty() {
                out.insert(uid.to_string(), badges);
            }
        }
        for (key, slot) in &self.by_user_str {
            let badges: Vec<ChatBadge> = slot
                .as_slice()
                .iter()
                .filter_map(|&idx| self.defs.get(usize::from(idx)).cloned())
                .collect();
            if !badges.is_empty() {
                out.insert(key.to_string(), badges);
            }
        }
        out
    }
}

/// Compact FFZ:AP supporter catalog: sorted `Box<[u64]>` queried via `binary_search` (~8 bytes/user)
/// plus a fallback `HashSet<Box<str>>` for any non-u64 IDs.
#[derive(Debug, Clone, Default)]
pub struct FfzApCatalog {
    numeric_ids: Box<[u64]>,
    other_ids: HashSet<Box<str>>,
}

impl FfzApCatalog {
    pub fn from_raw_ids(mut nums: Vec<u64>, other_ids: HashSet<Box<str>>) -> Self {
        nums.sort_unstable();
        nums.dedup();
        Self {
            numeric_ids: nums.into_boxed_slice(),
            other_ids,
        }
    }

    pub fn contains(&self, user_id: &str) -> bool {
        if let Ok(n) = user_id.parse::<u64>() {
            self.numeric_ids.binary_search(&n).is_ok()
        } else {
            self.other_ids.contains(user_id)
        }
    }

    pub fn len(&self) -> usize {
        self.numeric_ids.len() + self.other_ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.numeric_ids.is_empty() && self.other_ids.is_empty()
    }
}

/// Compact FFZ global badge catalog supporting O(1) lookup by numeric user ID or lowercase login
/// without duplicating `ChatBadge` strings across 40,000+ users.
#[derive(Debug, Clone, Default)]
pub struct FfzBadgeCatalog {
    pub defs: Vec<ChatBadge>,
    pub by_badge_id: HashMap<Box<str>, u16>,
    pub by_user_num: HashMap<u64, SmallBadgeIndices>,
    pub by_user_login: HashMap<Box<str>, SmallBadgeIndices>,
}

impl FfzBadgeCatalog {
    pub fn badge_by_id(&self, badge_id: &str) -> Option<&ChatBadge> {
        let idx = *self.by_badge_id.get(badge_id)?;
        self.defs.get(usize::from(idx))
    }

    pub fn user_count(&self) -> usize {
        self.by_user_num.len() + self.by_user_login.len()
    }

    pub fn def_count(&self) -> usize {
        self.defs.len()
    }

    /// Looks up all FFZ badges for `(user_id, username)` in-place and appends only matched badges.
    pub fn extend_user_badges(
        &self,
        user_id: &str,
        username: Option<&str>,
        out: &mut Vec<ChatBadge>,
    ) {
        let mut seen_defs: [u16; 8] = [0; 8];
        let mut seen_len = 0usize;
        let mut seen_overflow: Option<Vec<u16>> = None;

        let mut emit_slot = |slot: &SmallBadgeIndices| {
            for &idx in slot.as_slice() {
                let already = seen_defs[..seen_len].contains(&idx)
                    || seen_overflow.as_ref().is_some_and(|v| v.contains(&idx));
                if already {
                    continue;
                }
                if seen_len < seen_defs.len() {
                    seen_defs[seen_len] = idx;
                    seen_len += 1;
                } else {
                    seen_overflow.get_or_insert_with(Vec::new).push(idx);
                }
                if let Some(badge) = self.defs.get(usize::from(idx)) {
                    out.push(badge.clone());
                }
            }
        };

        if let Ok(num) = user_id.parse::<u64>() {
            if let Some(slot) = self.by_user_num.get(&num) {
                emit_slot(slot);
            }
        } else if !user_id.is_empty() {
            let lower = user_id.to_ascii_lowercase();
            if let Some(slot) = self.by_user_login.get(lower.as_str()) {
                emit_slot(slot);
            }
        }

        if let Some(uname) = username.filter(|s| !s.is_empty()) {
            if uname.bytes().all(|b| !b.is_ascii_uppercase()) {
                if let Some(slot) = self.by_user_login.get(uname) {
                    emit_slot(slot);
                }
            } else {
                let lower = uname.to_ascii_lowercase();
                if let Some(slot) = self.by_user_login.get(lower.as_str()) {
                    emit_slot(slot);
                }
            }
        }
    }

    pub fn lookup_user(&self, user_id: &str, username: Option<&str>) -> Vec<ChatBadge> {
        let mut out = Vec::new();
        self.extend_user_badges(user_id, username, &mut out);
        out
    }
}

#[derive(Debug, Clone, Default)]
pub struct FfzRoomBadges {
    pub moderator: Option<ChatBadge>,
    pub vip: Option<ChatBadge>,
    pub users: HashMap<String, Vec<ChatBadge>>,
}

// ============================================================
// Per-Resource Single-Flight Cache (Zero-Clone Arc<T>)
// ============================================================

type TimedCachedSlot<T> = Arc<StdRwLock<Option<(Arc<T>, Instant)>>>;

struct SingleFlightCache<T> {
    fetch_lock: Arc<Mutex<()>>,
    value: TimedCachedSlot<T>,
}

impl<T> Clone for SingleFlightCache<T> {
    fn clone(&self) -> Self {
        Self {
            fetch_lock: Arc::clone(&self.fetch_lock),
            value: Arc::clone(&self.value),
        }
    }
}

impl<T> Default for SingleFlightCache<T> {
    fn default() -> Self {
        Self {
            fetch_lock: Arc::new(Mutex::new(())),
            value: Arc::new(StdRwLock::new(None)),
        }
    }
}

impl<T> SingleFlightCache<T> {
    fn read_fresh(&self) -> Option<Arc<T>> {
        let guard = self.value.read().ok()?;
        let (val, exp) = guard.as_ref()?;
        (*exp > Instant::now()).then(|| Arc::clone(val))
    }

    async fn get_or_try_init<F, Fut, E>(&self, ttl: Duration, fetch: F) -> Result<Arc<T>, E>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        if let Some(hit) = self.read_fresh() {
            return Ok(hit);
        }
        let _flight = self.fetch_lock.lock().await;
        if let Some(hit) = self.read_fresh() {
            return Ok(hit);
        }
        let built = Arc::new(fetch().await?);
        if let Ok(mut guard) = self.value.write() {
            *guard = Some((Arc::clone(&built), Instant::now() + ttl));
        }
        Ok(built)
    }

    async fn get_or_init_default_on_err<F, Fut, E>(
        &self,
        positive_ttl: Duration,
        negative_ttl: Duration,
        fetch: F,
    ) -> Arc<T>
    where
        T: Default,
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        if let Some(hit) = self.read_fresh() {
            return hit;
        }
        let _flight = self.fetch_lock.lock().await;
        if let Some(hit) = self.read_fresh() {
            return hit;
        }
        let (built, ttl) = match fetch().await {
            Ok(v) => (Arc::new(v), positive_ttl),
            Err(_) => (Arc::new(T::default()), negative_ttl),
        };
        if let Ok(mut guard) = self.value.write() {
            *guard = Some((Arc::clone(&built), Instant::now() + ttl));
        }
        built
    }
}

// ============================================================
// Typed Serde Wire Helpers (Avoid serde_json::Value DOM)
// ============================================================

#[derive(Deserialize)]
#[serde(untagged)]
enum JsonId {
    Num(u64),
    Str(String),
}

impl JsonId {
    fn into_trimmed_string(self) -> Option<String> {
        match self {
            Self::Num(n) => Some(n.to_string()),
            Self::Str(s) => {
                let t = s.trim();
                if t.is_empty() {
                    None
                } else if t.len() == s.len() {
                    Some(s)
                } else {
                    Some(t.to_string())
                }
            }
        }
    }

    fn as_valid_twitch_num(&self) -> Option<u64> {
        match self {
            Self::Num(n) => Some(*n),
            Self::Str(s) => {
                let t = s.trim();
                if !t.is_empty() && t.len() <= 20 && t.bytes().all(|b| b.is_ascii_digit()) {
                    t.parse::<u64>().ok()
                } else {
                    None
                }
            }
        }
    }

    fn as_valid_twitch_id_str(&self) -> Option<String> {
        match self {
            Self::Num(n) => Some(n.to_string()),
            Self::Str(s) => {
                let t = s.trim();
                if !t.is_empty() && t.len() <= 20 && t.bytes().all(|b| b.is_ascii_digit()) {
                    Some(t.to_string())
                } else {
                    None
                }
            }
        }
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

#[derive(Deserialize)]
struct BttvEmoteWire {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    code: Option<String>,
    #[serde(default)]
    animated: bool,
    #[serde(default, rename = "imageType")]
    image_type: Option<String>,
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    height: Option<f64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum BttvEmotesWire {
    Global(Vec<BttvEmoteWire>),
    Channel {
        #[serde(default, rename = "channelEmotes")]
        channel_emotes: Vec<BttvEmoteWire>,
        #[serde(default, rename = "sharedEmotes")]
        shared_emotes: Vec<BttvEmoteWire>,
    },
}

#[derive(Deserialize)]
struct BttvBadgeInnerWire {
    #[serde(default)]
    svg: Option<String>,
    #[serde(default, rename = "type")]
    badge_type: Option<JsonId>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Deserialize)]
struct BttvBadgeItemWire {
    #[serde(default, rename = "providerId")]
    provider_id: Option<JsonId>,
    #[serde(default)]
    badge: Option<BttvBadgeInnerWire>,
}

pub fn is_bttv_zero_width(name: &str) -> bool {
    BTTV_ZERO_WIDTH_NAMES.contains(&name)
}

fn build_bttv_emotes(payload: BttvEmotesWire, global: bool) -> Vec<EmoteCatalogEntry> {
    let items: Vec<BttvEmoteWire> = match payload {
        BttvEmotesWire::Global(arr) => arr,
        BttvEmotesWire::Channel {
            mut channel_emotes,
            shared_emotes,
        } => {
            channel_emotes.extend(shared_emotes);
            channel_emotes
        }
    };

    items
        .into_iter()
        .filter_map(|item| {
            let id = item.id?.trim().to_string();
            let code = item.code?.trim().to_string();
            if id.is_empty() || code.is_empty() {
                return None;
            }
            let animated = item.animated || item.image_type.as_deref() == Some("gif");
            let zero_width = is_bttv_zero_width(&code);
            let encoded_id = urlencoding::encode(&id);
            let url_1x = format!("https://cdn.betterttv.net/emote/{encoded_id}/1x.webp");
            let url_2x = format!("https://cdn.betterttv.net/emote/{encoded_id}/2x.webp");
            let url_3x = format!("https://cdn.betterttv.net/emote/{encoded_id}/3x.webp");
            let scale_urls = EmoteScaleUrls {
                url_1x: Some(url_1x.clone()),
                url_2x: Some(url_2x),
                url_4x: Some(url_3x),
            };
            Some(EmoteCatalogEntry {
                id,
                name: code,
                image_url: url_1x,
                scale_urls: Some(Box::new(scale_urls)),
                animated,
                zero_width,
                aspect_ratio: Some(clamp_aspect(item.width, item.height)),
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
                owner: None,
            })
        })
        .collect()
}

pub fn parse_bttv_emotes_bytes(
    bytes: &[u8],
    global: bool,
) -> Result<Vec<EmoteCatalogEntry>, ProviderError> {
    let wire: BttvEmotesWire =
        serde_json::from_slice(bytes).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
    Ok(build_bttv_emotes(wire, global))
}

pub fn parse_bttv_emotes(value: &Value, global: bool) -> Vec<EmoteCatalogEntry> {
    serde_json::from_value::<BttvEmotesWire>(value.clone())
        .map(|w| build_bttv_emotes(w, global))
        .unwrap_or_default()
}

fn build_bttv_badges_compact(items: Vec<BttvBadgeItemWire>) -> CompactBadgeIndex {
    let mut index = CompactBadgeIndex::default();
    let mut def_dedup: HashMap<(String, String, String), u16> = HashMap::new();

    for item in items {
        let Some(provider_id) = item.provider_id.and_then(JsonId::into_trimmed_string) else {
            continue;
        };
        let Some(badge) = item.badge else {
            continue;
        };
        let Some(svg_url) = badge.svg.as_deref().and_then(normalize_https) else {
            continue;
        };
        let badge_type = badge
            .badge_type
            .and_then(JsonId::into_trimmed_string)
            .unwrap_or_else(|| "badge".to_string());
        let description = badge.description.unwrap_or_else(|| "BetterTTV".to_string());
        let id = format!("bttv:{badge_type}");
        let dedup_key = (id.clone(), description.clone(), svg_url.clone());

        let def_idx = if let Some(&existing) = def_dedup.get(&dedup_key) {
            existing
        } else {
            let Some(new_idx) = index.push_def(ChatBadge {
                id,
                badge_type: "bttv".to_string(),
                text: description,
                description: None,
                image_url: Some(svg_url),
            }) else {
                continue;
            };
            def_dedup.insert(dedup_key, new_idx);
            new_idx
        };

        index.assign_user(&provider_id, def_idx, false);
    }
    index
}

pub fn parse_bttv_badges_bytes(bytes: &[u8]) -> Result<CompactBadgeIndex, ProviderError> {
    let items: Vec<BttvBadgeItemWire> =
        serde_json::from_slice(bytes).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
    Ok(build_bttv_badges_compact(items))
}

pub fn parse_bttv_badges(value: &Value) -> HashMap<String, Vec<ChatBadge>> {
    serde_json::from_value::<Vec<BttvBadgeItemWire>>(value.clone())
        .map(|items| build_bttv_badges_compact(items).to_legacy_map())
        .unwrap_or_default()
}

// ============================================================
// FFZ Emotes & Badges
// ============================================================

#[derive(Deserialize, Default)]
struct FfzUrlsWire {
    #[serde(default, rename = "1")]
    u1: Option<String>,
    #[serde(default, rename = "2")]
    u2: Option<String>,
    #[serde(default, rename = "4")]
    u4: Option<String>,
}

impl FfzUrlsWire {
    fn best_https(&self) -> Option<String> {
        self.u4
            .as_deref()
            .or(self.u2.as_deref())
            .or(self.u1.as_deref())
            .and_then(normalize_https)
    }

    fn to_scale_urls(&self) -> EmoteScaleUrls {
        EmoteScaleUrls {
            url_1x: self.u1.as_deref().and_then(normalize_https),
            url_2x: self.u2.as_deref().and_then(normalize_https),
            url_4x: self.u4.as_deref().and_then(normalize_https),
        }
    }

    fn is_non_empty(&self) -> bool {
        self.u1.is_some() || self.u2.is_some() || self.u4.is_some()
    }
}

#[derive(Deserialize)]
struct FfzEmoteWire {
    #[serde(default)]
    id: Option<JsonId>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    animated: Option<FfzUrlsWire>,
    #[serde(default)]
    urls: Option<FfzUrlsWire>,
    #[serde(default)]
    modifier: bool,
    #[serde(default)]
    width: Option<f64>,
    #[serde(default)]
    height: Option<f64>,
}

#[derive(Deserialize)]
struct FfzEmoteSetWire {
    #[serde(default)]
    id: Option<JsonId>,
    #[serde(default)]
    emoticons: Vec<FfzEmoteWire>,
}

#[derive(Deserialize)]
struct FfzEmotesResponseWire {
    #[serde(default)]
    default_sets: Vec<JsonId>,
    #[serde(default)]
    sets: HashMap<String, FfzEmoteSetWire>,
}

#[derive(Deserialize)]
struct FfzBadgeDefWire {
    #[serde(default)]
    id: Option<JsonId>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    urls: Option<FfzUrlsWire>,
}

#[derive(Deserialize)]
struct FfzBadgesResponseWire {
    #[serde(default)]
    badges: Vec<FfzBadgeDefWire>,
    #[serde(default)]
    users: HashMap<String, Vec<JsonId>>,
}

#[derive(Deserialize)]
struct FfzRoomWire {
    #[serde(default)]
    mod_urls: Option<FfzUrlsWire>,
    #[serde(default)]
    vip_badge: Option<FfzUrlsWire>,
    #[serde(default)]
    user_badge_ids: HashMap<String, Vec<JsonId>>,
}

#[derive(Deserialize)]
struct FfzRoomResponseWire {
    #[serde(default)]
    room: Option<FfzRoomWire>,
    #[serde(default)]
    sets: HashMap<String, FfzEmoteSetWire>,
}

fn build_ffz_emotes(
    default_sets: Vec<JsonId>,
    sets: HashMap<String, FfzEmoteSetWire>,
    global: bool,
) -> Vec<EmoteCatalogEntry> {
    let default_set_ids: HashSet<String> = default_sets
        .into_iter()
        .filter_map(JsonId::into_trimmed_string)
        .collect();

    let mut out = Vec::new();
    for set in sets.into_values() {
        let set_id = set
            .id
            .and_then(JsonId::into_trimmed_string)
            .unwrap_or_default();
        if global && !default_set_ids.contains(&set_id) {
            continue;
        }
        for emote in set.emoticons {
            let Some(id) = emote.id.and_then(JsonId::into_trimmed_string) else {
                continue;
            };
            let Some(name) = emote.name.map(|s| s.trim().to_string()) else {
                continue;
            };
            if id.is_empty() || name.is_empty() {
                continue;
            }
            let has_animated = emote
                .animated
                .as_ref()
                .is_some_and(FfzUrlsWire::is_non_empty);
            let scale_urls = if has_animated {
                emote.animated.as_ref().map(FfzUrlsWire::to_scale_urls)
            } else {
                emote.urls.as_ref().map(FfzUrlsWire::to_scale_urls)
            };
            let Some(scale_urls) = scale_urls.filter(|u| !u.is_empty()) else {
                continue;
            };
            let Some(image_url) = scale_urls
                .url_for_inline(InlineEmoteScale::Scale1x)
                .map(str::to_string)
            else {
                continue;
            };
            out.push(EmoteCatalogEntry {
                id,
                name,
                image_url,
                scale_urls: Some(Box::new(scale_urls)),
                animated: has_animated,
                zero_width: emote.modifier,
                aspect_ratio: Some(clamp_aspect(emote.width, emote.height)),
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
                owner: None,
            });
        }
    }
    out
}

pub fn parse_ffz_emotes_bytes(
    bytes: &[u8],
    global: bool,
) -> Result<Vec<EmoteCatalogEntry>, ProviderError> {
    let wire: FfzEmotesResponseWire =
        serde_json::from_slice(bytes).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
    Ok(build_ffz_emotes(wire.default_sets, wire.sets, global))
}

pub fn parse_ffz_emotes(value: &Value, global: bool) -> Vec<EmoteCatalogEntry> {
    serde_json::from_value::<FfzEmotesResponseWire>(value.clone())
        .map(|w| build_ffz_emotes(w.default_sets, w.sets, global))
        .unwrap_or_default()
}

fn build_ffz_badges(wire: FfzBadgesResponseWire) -> FfzBadgeCatalog {
    let mut catalog = FfzBadgeCatalog::default();
    catalog.defs.reserve(wire.badges.len());
    catalog.by_badge_id.reserve(wire.badges.len());

    for item in wire.badges {
        let Some(id) = item.id.and_then(JsonId::into_trimmed_string) else {
            continue;
        };
        let image_url = item
            .urls
            .as_ref()
            .and_then(FfzUrlsWire::best_https)
            .or_else(|| item.image.as_deref().and_then(normalize_https));
        let Some(image_url) = image_url else {
            continue;
        };
        let title = item.title.unwrap_or_else(|| "FrankerFaceZ".to_string());
        let Ok(def_idx) = u16::try_from(catalog.defs.len()) else {
            break;
        };
        catalog.defs.push(ChatBadge {
            id: format!("ffz:{id}"),
            badge_type: "ffz".to_string(),
            text: title,
            description: None,
            image_url: Some(image_url),
        });
        catalog.by_badge_id.insert(id.into_boxed_str(), def_idx);
    }

    for (badge_id, list) in wire.users {
        let Some(&def_idx) = catalog.by_badge_id.get(badge_id.as_str()) else {
            continue;
        };
        for user in list {
            match user {
                JsonId::Num(n) => {
                    catalog.by_user_num.entry(n).or_default().push(def_idx);
                }
                JsonId::Str(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    if let Ok(n) = trimmed.parse::<u64>() {
                        catalog.by_user_num.entry(n).or_default().push(def_idx);
                    } else {
                        let lower = trimmed.to_ascii_lowercase();
                        if let Some(slot) = catalog.by_user_login.get_mut(lower.as_str()) {
                            slot.push(def_idx);
                        } else {
                            catalog
                                .by_user_login
                                .insert(lower.into_boxed_str(), SmallBadgeIndices::single(def_idx));
                        }
                    }
                }
            }
        }
    }
    catalog
}

pub fn parse_ffz_badges_bytes(bytes: &[u8]) -> Result<FfzBadgeCatalog, ProviderError> {
    let wire: FfzBadgesResponseWire =
        serde_json::from_slice(bytes).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
    Ok(build_ffz_badges(wire))
}

pub fn parse_ffz_badges(value: &Value) -> FfzBadgeCatalog {
    serde_json::from_value::<FfzBadgesResponseWire>(value.clone())
        .map(build_ffz_badges)
        .unwrap_or_default()
}

fn build_ffz_room_badges(
    channel_id: &str,
    room: Option<FfzRoomWire>,
    global_catalog: &FfzBadgeCatalog,
) -> FfzRoomBadges {
    let mut out = FfzRoomBadges::default();
    let Some(room) = room else {
        return out;
    };

    let make_role_badge =
        |urls: Option<FfzUrlsWire>, role: &str, label: &str| -> Option<ChatBadge> {
            let image_url = urls?.best_https()?;
            Some(ChatBadge {
                id: format!("ffz:{channel_id}:{role}"),
                badge_type: role.to_string(),
                text: label.to_string(),
                description: None,
                image_url: Some(image_url),
            })
        };

    out.moderator = make_role_badge(room.mod_urls, "moderator", "Moderator");
    out.vip = make_role_badge(room.vip_badge, "vip", "VIP");

    for (badge_id, ids) in room.user_badge_ids {
        let Some(badge) = global_catalog.badge_by_id(&badge_id) else {
            continue;
        };
        for uid in ids {
            if let Some(id_str) = uid.into_trimmed_string() {
                out.users.entry(id_str).or_default().push(badge.clone());
            }
        }
    }
    out
}

pub fn parse_ffz_room_badges(
    channel_id: &str,
    room_value: &Value,
    global_catalog: &FfzBadgeCatalog,
) -> FfzRoomBadges {
    let wire = serde_json::from_value::<FfzRoomResponseWire>(room_value.clone()).ok();
    build_ffz_room_badges(channel_id, wire.and_then(|w| w.room), global_catalog)
}

// ============================================================
// Community Badges (FFZ:AP, DankChat, Chatsen, Homies, Twir)
// ============================================================

#[derive(Deserialize)]
struct FfzApItemWire {
    #[serde(default)]
    id: Option<JsonId>,
}

#[derive(Deserialize)]
struct DankChatItemWire {
    #[serde(default, rename = "type")]
    badge_type: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    users: Vec<JsonId>,
}

#[derive(Deserialize)]
struct ChatsenBadgeDefWire {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Deserialize)]
struct ChatsenAssignedBadgeWire {
    #[serde(default, rename = "badgeName")]
    badge_name: Option<String>,
}

#[derive(Deserialize)]
struct ChatsenUserWire {
    #[serde(default)]
    id: Option<JsonId>,
    #[serde(default)]
    badges: Vec<ChatsenAssignedBadgeWire>,
}

#[derive(Deserialize)]
struct ChatsenResponseWire {
    #[serde(default)]
    badges: Vec<ChatsenBadgeDefWire>,
    #[serde(default)]
    users: Vec<ChatsenUserWire>,
}

#[derive(Deserialize)]
struct HomiesBadgeItemWire {
    #[serde(default, rename = "userId")]
    user_id: Option<JsonId>,
    #[serde(default, rename = "badgeId")]
    badge_id: Option<String>,
    #[serde(default)]
    image1: Option<String>,
    #[serde(default)]
    image2: Option<String>,
    #[serde(default)]
    image3: Option<String>,
    #[serde(default)]
    tooltip: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum HomiesPayloadWire {
    Array(Vec<HomiesBadgeItemWire>),
    Wrapped {
        #[serde(default)]
        badges: Vec<HomiesBadgeItemWire>,
    },
}

#[derive(Deserialize)]
struct TwirBadgeItemWire {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    users: Vec<JsonId>,
}

fn build_ffzap_catalog(items: Vec<FfzApItemWire>) -> FfzApCatalog {
    let mut nums = Vec::with_capacity(items.len().min(50_000));
    let mut others = HashSet::new();
    for item in items.into_iter().take(50_000) {
        let Some(id) = item.id else {
            continue;
        };
        if let Some(n) = id.as_valid_twitch_num() {
            nums.push(n);
        } else if let Some(s) = id.as_valid_twitch_id_str() {
            others.insert(s.into_boxed_str());
        }
    }
    FfzApCatalog::from_raw_ids(nums, others)
}

pub fn parse_ffzap_badges_bytes(bytes: &[u8]) -> Result<FfzApCatalog, ProviderError> {
    let items: Vec<FfzApItemWire> =
        serde_json::from_slice(bytes).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
    Ok(build_ffzap_catalog(items))
}

pub fn index_ffzap_badges(value: &Value) -> HashSet<String> {
    let mut ids = HashSet::new();
    if let Ok(items) = serde_json::from_value::<Vec<FfzApItemWire>>(value.clone()) {
        for item in items.into_iter().take(50_000) {
            if let Some(uid) = item.id.and_then(|id| id.as_valid_twitch_id_str()) {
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

fn build_dankchat_compact(items: Vec<DankChatItemWire>) -> CompactBadgeIndex {
    let mut index = CompactBadgeIndex::default();
    for item in items.into_iter().take(50_000) {
        let name = item.badge_type.as_deref().map(str::trim).unwrap_or("");
        if name.is_empty() || name == "DankChat Top Supporter" {
            continue;
        }
        let Some(image_url) = item.url.as_deref().and_then(normalize_https) else {
            continue;
        };
        let Some(def_idx) = index.push_def(ChatBadge {
            id: format!("dankchat:{name}"),
            badge_type: "dankchat".to_string(),
            text: name.to_string(),
            description: None,
            image_url: Some(image_url),
        }) else {
            break;
        };
        for user in item.users.into_iter().take(200_000) {
            if let Some(n) = user.as_valid_twitch_num() {
                // First badge wins (matches previous `or_insert_with`).
                index
                    .by_user_num
                    .entry(n)
                    .or_insert_with(|| SmallBadgeIndices::single(def_idx));
            } else if let Some(s) = user.as_valid_twitch_id_str()
                && !index.by_user_str.contains_key(s.as_str())
            {
                index
                    .by_user_str
                    .insert(s.into_boxed_str(), SmallBadgeIndices::single(def_idx));
            }
        }
    }
    index
}

pub fn parse_dankchat_badges_bytes(bytes: &[u8]) -> Result<CompactBadgeIndex, ProviderError> {
    let items: Vec<DankChatItemWire> =
        serde_json::from_slice(bytes).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
    Ok(build_dankchat_compact(items))
}

pub fn index_dankchat_badges(value: &Value) -> HashMap<String, Vec<ChatBadge>> {
    serde_json::from_value::<Vec<DankChatItemWire>>(value.clone())
        .map(|items| build_dankchat_compact(items).to_legacy_map())
        .unwrap_or_default()
}

fn build_chatsen_compact(wire: ChatsenResponseWire) -> CompactBadgeIndex {
    let mut index = CompactBadgeIndex::default();
    let mut def_by_name: HashMap<String, (u16, usize)> = HashMap::new();

    for item in wire.badges.into_iter().take(50_000) {
        let name = item.name.as_deref().map(str::trim).unwrap_or("");
        let Some(image_url) = item.image.as_deref().and_then(normalize_https) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let title = item
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(name);
        let description = item
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let priority = CHATSEN_PRIORITY_ORDER
            .iter()
            .position(|&p| p == name)
            .unwrap_or(999);
        let Some(def_idx) = index.push_def(ChatBadge {
            id: format!("chatsen:{name}"),
            badge_type: "chatsen".to_string(),
            text: title.to_string(),
            description,
            image_url: Some(image_url),
        }) else {
            break;
        };
        def_by_name.insert(name.to_string(), (def_idx, priority));
    }

    for user in wire.users.into_iter().take(50_000) {
        let Some(uid) = user.id else {
            continue;
        };
        let mut best: Option<(u16, usize)> = None;
        for assigned in user.badges.into_iter().take(128) {
            if let Some(bname) = assigned.badge_name.as_deref()
                && let Some(&candidate) = def_by_name.get(bname)
                && best.is_none_or(|b| candidate.1 < b.1)
            {
                best = Some(candidate);
            }
        }
        if let Some((def_idx, _)) = best {
            if let Some(n) = uid.as_valid_twitch_num() {
                index
                    .by_user_num
                    .insert(n, SmallBadgeIndices::single(def_idx));
            } else if let Some(s) = uid.as_valid_twitch_id_str() {
                index
                    .by_user_str
                    .insert(s.into_boxed_str(), SmallBadgeIndices::single(def_idx));
            }
        }
    }
    index
}

pub fn parse_chatsen_badges_bytes(bytes: &[u8]) -> Result<CompactBadgeIndex, ProviderError> {
    let wire: ChatsenResponseWire =
        serde_json::from_slice(bytes).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
    Ok(build_chatsen_compact(wire))
}

pub fn index_chatsen_badges(value: &Value) -> HashMap<String, Vec<ChatBadge>> {
    serde_json::from_value::<ChatsenResponseWire>(value.clone())
        .map(|w| build_chatsen_compact(w).to_legacy_map())
        .unwrap_or_default()
}

fn build_homies_compact(wire: HomiesPayloadWire) -> CompactBadgeIndex {
    let entries = match wire {
        HomiesPayloadWire::Array(v) => v,
        HomiesPayloadWire::Wrapped { badges } => badges,
    };
    let mut index = CompactBadgeIndex::default();
    let mut def_dedup: HashMap<(String, String, String), u16> = HashMap::new();

    for item in entries.into_iter().take(20_000) {
        let Some(uid) = item.user_id else {
            continue;
        };
        let uid_num = uid.as_valid_twitch_num();
        let uid_str = if uid_num.is_none() {
            uid.as_valid_twitch_id_str()
        } else {
            None
        };
        if uid_num.is_none() && uid_str.is_none() {
            continue;
        }
        let image_url = item
            .image3
            .as_deref()
            .or(item.image2.as_deref())
            .or(item.image1.as_deref())
            .and_then(normalize_https);
        let Some(image_url) = image_url else {
            continue;
        };
        let badge_id = match item.badge_id.as_deref().filter(|s| !s.is_empty()) {
            Some(bid) => format!("homies-custom:{bid}"),
            None => match uid_num {
                Some(n) => format!("homies-custom:{n}"),
                None => format!("homies-custom:{}", uid_str.as_deref().unwrap_or("")),
            },
        };
        let tooltip = item
            .tooltip
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Homies Custom Badge")
            .to_string();

        let dedup_key = (badge_id.clone(), tooltip.clone(), image_url.clone());
        let def_idx = if let Some(&existing) = def_dedup.get(&dedup_key) {
            existing
        } else {
            let Some(new_idx) = index.push_def(ChatBadge {
                id: badge_id,
                badge_type: "homies".to_string(),
                text: tooltip,
                description: None,
                image_url: Some(image_url),
            }) else {
                continue;
            };
            def_dedup.insert(dedup_key, new_idx);
            new_idx
        };

        // Last-wins matching Leafyrino/TwirChat desktop.
        if let Some(n) = uid_num {
            index
                .by_user_num
                .insert(n, SmallBadgeIndices::single(def_idx));
        } else if let Some(s) = uid_str {
            index
                .by_user_str
                .insert(s.into_boxed_str(), SmallBadgeIndices::single(def_idx));
        }
    }
    index
}

pub fn parse_homies_badges_bytes(bytes: &[u8]) -> Result<CompactBadgeIndex, ProviderError> {
    let wire: HomiesPayloadWire =
        serde_json::from_slice(bytes).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
    Ok(build_homies_compact(wire))
}

pub fn index_homies_badges(value: &Value) -> HashMap<String, Vec<ChatBadge>> {
    serde_json::from_value::<HomiesPayloadWire>(value.clone())
        .map(|w| build_homies_compact(w).to_legacy_map())
        .unwrap_or_default()
}

fn build_twir_compact(items: Vec<TwirBadgeItemWire>) -> CompactBadgeIndex {
    let mut index = CompactBadgeIndex::default();
    for item in items.into_iter().take(50_000) {
        let id = item.id.as_deref().map(str::trim).unwrap_or("");
        let Some(image_url) = item.url.as_deref().and_then(normalize_https) else {
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let name = item
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Twir Badge");
        let Some(def_idx) = index.push_def(ChatBadge {
            id: format!("twir:{id}"),
            badge_type: "twir".to_string(),
            text: name.to_string(),
            description: None,
            image_url: Some(image_url),
        }) else {
            break;
        };
        for user in item.users.into_iter().take(200_000) {
            if let Some(n) = user.as_valid_twitch_num() {
                index.by_user_num.entry(n).or_default().push(def_idx);
            } else if let Some(s) = user.as_valid_twitch_id_str() {
                if let Some(slot) = index.by_user_str.get_mut(s.as_str()) {
                    slot.push(def_idx);
                } else {
                    index
                        .by_user_str
                        .insert(s.into_boxed_str(), SmallBadgeIndices::single(def_idx));
                }
            }
        }
    }
    index
}

pub fn parse_twir_badges_bytes(bytes: &[u8]) -> Result<CompactBadgeIndex, ProviderError> {
    let items: Vec<TwirBadgeItemWire> =
        serde_json::from_slice(bytes).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
    Ok(build_twir_compact(items))
}

pub fn index_twir_badges(value: &Value) -> HashMap<String, Vec<ChatBadge>> {
    serde_json::from_value::<Vec<TwirBadgeItemWire>>(value.clone())
        .map(|items| build_twir_compact(items).to_legacy_map())
        .unwrap_or_default()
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

#[derive(Deserialize)]
struct TwitchBadgeVersionWire {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    image_url_1x: Option<String>,
    #[serde(default)]
    image_url_2x: Option<String>,
    #[serde(default)]
    image_url_4x: Option<String>,
}

#[derive(Deserialize)]
struct TwitchBadgeSetWire {
    #[serde(default)]
    set_id: Option<String>,
    #[serde(default)]
    versions: Vec<TwitchBadgeVersionWire>,
}

#[derive(Deserialize)]
struct TwitchBadgeMetaWire {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TwitchBadgesPayloadWire {
    Backend {
        badges: HashMap<String, String>,
        #[serde(default, rename = "badgeMetadata")]
        badge_metadata: HashMap<String, TwitchBadgeMetaWire>,
    },
    Wrapped {
        data: Vec<TwitchBadgeSetWire>,
    },
    Array(Vec<TwitchBadgeSetWire>),
    Flat(HashMap<String, ChatBadge>),
}

/// Normalizes a `twitch_badge_catalogs.fetched_at` timestamp (stored in Unix milliseconds by
/// GPUIX/desktop-cpui or Unix seconds by legacy callers) into Unix seconds.
pub fn normalize_badge_fetched_at_secs(fetched_at: i64) -> i64 {
    if fetched_at > 10_000_000_000 {
        fetched_at / 1000
    } else {
        fetched_at
    }
}

/// Serializes a Twitch badge catalog in the GPUIX/backend `{ badges, badgeMetadata }` JSON shape
/// so `~/.twirchat/db.sqlite` stays 100% bidirectionally compatible across desktop runtimes.
pub fn serialize_twitch_badges_for_store(badges: &HashMap<String, ChatBadge>) -> Value {
    let mut urls = serde_json::Map::with_capacity(badges.len());
    let mut metadata = serde_json::Map::with_capacity(badges.len());
    for (key, badge) in badges {
        if let Some(url) = badge.image_url.as_deref().filter(|s| !s.is_empty()) {
            urls.insert(key.clone(), Value::String(url.to_string()));
            metadata.insert(
                key.clone(),
                serde_json::json!({
                    "title": badge.text,
                    "description": badge.description.as_deref().unwrap_or(""),
                }),
            );
        }
    }
    serde_json::json!({
        "badges": urls,
        "badgeMetadata": metadata,
    })
}

fn build_twitch_badges(wire: TwitchBadgesPayloadWire) -> HashMap<String, ChatBadge> {
    let sets = match wire {
        TwitchBadgesPayloadWire::Backend {
            badges,
            badge_metadata,
        } => {
            let mut out = HashMap::with_capacity(badges.len());
            for (key, url) in badges {
                if key.is_empty() || url.is_empty() {
                    continue;
                }
                let badge_type = key.split('/').next().unwrap_or(&key).to_string();
                let meta = badge_metadata.get(&key);
                let text = meta
                    .and_then(|m| m.title.as_deref())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| badge_type.clone());
                let description = meta
                    .and_then(|m| m.description.as_deref())
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                out.insert(
                    key.clone(),
                    ChatBadge {
                        id: key,
                        badge_type,
                        text,
                        description,
                        image_url: Some(url),
                    },
                );
            }
            return out;
        }
        TwitchBadgesPayloadWire::Wrapped { data } => data,
        TwitchBadgesPayloadWire::Array(sets) => sets,
        TwitchBadgesPayloadWire::Flat(map) => return map,
    };

    let mut out = HashMap::new();
    for set in sets {
        let Some(set_id) = set.set_id else {
            continue;
        };
        for ver in set.versions {
            let Some(ver_id) = ver.id else {
                continue;
            };
            let image_url = ver.image_url_2x.or(ver.image_url_4x).or(ver.image_url_1x);
            let title = ver.title.unwrap_or_else(|| set_id.clone());
            let description = ver.description.filter(|s| !s.is_empty());
            let key = format!("{set_id}/{ver_id}");
            out.insert(
                key.clone(),
                ChatBadge {
                    id: key,
                    badge_type: set_id.clone(),
                    text: title,
                    description,
                    image_url,
                },
            );
        }
    }
    out
}

pub fn parse_twitch_badges_bytes(
    bytes: &[u8],
) -> Result<HashMap<String, ChatBadge>, ProviderError> {
    let wire: TwitchBadgesPayloadWire =
        serde_json::from_slice(bytes).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
    Ok(build_twitch_badges(wire))
}

/// Parses Helix `/chat/badges/global` or `/chat/badges?broadcaster_id=` payload (or backend
/// `/api/twitch/badges` `{ data: [...] }` or flat badge map) into `"set_id/version_id" -> ChatBadge`.
pub fn parse_twitch_badges_payload(payload: &Value) -> HashMap<String, ChatBadge> {
    if let Ok(wire) = serde_json::from_value::<TwitchBadgesPayloadWire>(payload.clone()) {
        return build_twitch_badges(wire);
    }
    HashMap::new()
}

#[derive(Deserialize)]
struct TwitchHelixEmoteWire {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    format: Vec<String>,
    #[serde(default)]
    scale: Vec<String>,
    #[serde(default)]
    tier: Option<String>,
    #[serde(default)]
    emote_type: Option<String>,
    #[serde(default)]
    owner_id: Option<String>,
}

fn normalize_twitch_owner_id(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() || trimmed == "0" || trimmed.eq_ignore_ascii_case("twitch") {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub(crate) fn is_twitch_platform_or_event_emote_type(emote_type: Option<&str>) -> bool {
    matches!(
        emote_type.map(str::to_ascii_lowercase).as_deref(),
        Some(
            "globals"
                | "smilies"
                | "twofactor"
                | "prime"
                | "turbo"
                | "hypetrain"
                | "limitedtime"
                | "owl2019"
        )
    )
}

#[derive(Deserialize)]
struct TwitchHelixPaginationWire {
    #[serde(default)]
    cursor: Option<String>,
}

#[derive(Deserialize)]
struct TwitchHelixEmotesResponseWire {
    #[serde(default)]
    template: Option<String>,
    #[serde(default)]
    data: Vec<TwitchHelixEmoteWire>,
    #[serde(default)]
    pagination: Option<TwitchHelixPaginationWire>,
}

fn build_twitch_helix_emotes(
    wire: TwitchHelixEmotesResponseWire,
    source: EmoteSource,
    unlocked_ids: Option<&HashSet<String>>,
) -> (Vec<TwitchSubEmoteEntry>, Option<String>) {
    let template = wire.template.as_deref().unwrap_or(
        "https://static-cdn.jtvnw.net/emoticons/v2/{{id}}/{{format}}/{{theme_mode}}/{{scale}}",
    );
    let cursor = wire
        .pagination
        .and_then(|p| p.cursor)
        .filter(|s| !s.is_empty());

    let entries = wire
        .data
        .into_iter()
        .filter_map(|item| {
            let id = item.id?;
            let name = item.name?;
            let animated = item.format.iter().any(|f| f == "animated");
            let format_str = if animated { "animated" } else { "static" };
            let render_scale = |scale_str: &str| {
                template
                    .replace("{{id}}", &id)
                    .replace("{{format}}", format_str)
                    .replace("{{theme_mode}}", "dark")
                    .replace("{{scale}}", scale_str)
            };
            let has_scale =
                |target: &str| item.scale.is_empty() || item.scale.iter().any(|s| s == target);
            let scale_urls = EmoteScaleUrls {
                url_1x: has_scale("1.0").then(|| render_scale("1.0")),
                url_2x: has_scale("2.0").then(|| render_scale("2.0")),
                url_4x: has_scale("3.0").then(|| render_scale("3.0")),
            };
            let image_url = scale_urls
                .url_for_inline(InlineEmoteScale::Scale1x)
                .map(str::to_string)
                .unwrap_or_else(|| render_scale("1.0"));
            let tier = item.tier.as_deref().and_then(|t| match t {
                "1000" => Some(1),
                "2000" => Some(2),
                "3000" => Some(3),
                _ => None,
            });
            let is_sub_emote =
                item.emote_type.as_deref() == Some("subscriptions") || tier.is_some();
            let locked = is_sub_emote && unlocked_ids.is_some_and(|set| !set.contains(&id));
            let raw_owner_id = normalize_twitch_owner_id(item.owner_id.as_deref());
            let (effective_source, owner_id) = if source == EmoteSource::Collectibles {
                if is_twitch_platform_or_event_emote_type(item.emote_type.as_deref())
                    || raw_owner_id.is_none()
                {
                    (EmoteSource::Global, None)
                } else {
                    (EmoteSource::Collectibles, raw_owner_id)
                }
            } else {
                (source, raw_owner_id)
            };

            let owner = owner_id.map(|oid| {
                Box::new(EmoteOwnerInfo {
                    owner_id: Some(oid),
                    owner_name: None,
                    owner_avatar_url: None,
                })
            });

            Some(TwitchSubEmoteEntry {
                entry: EmoteCatalogEntry {
                    id,
                    name,
                    image_url,
                    scale_urls: Some(Box::new(scale_urls)),
                    animated,
                    zero_width: false,
                    aspect_ratio: Some(1.0),
                    provider: Some(EmoteProvider::Twitch),
                    source: Some(effective_source),
                    original_name: None,
                    locked,
                    tier,
                    twitch_emote_type: item.emote_type,
                    owner,
                },
                tier,
            })
        })
        .collect();
    (entries, cursor)
}

pub fn parse_twitch_helix_emotes_bytes(
    bytes: &[u8],
    source: EmoteSource,
    unlocked_ids: Option<&HashSet<String>>,
) -> Result<(Vec<TwitchSubEmoteEntry>, Option<String>), ProviderError> {
    let wire: TwitchHelixEmotesResponseWire =
        serde_json::from_slice(bytes).map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
    Ok(build_twitch_helix_emotes(wire, source, unlocked_ids))
}

pub fn parse_twitch_helix_emotes(
    payload: &Value,
    source: EmoteSource,
    unlocked_ids: Option<&HashSet<String>>,
) -> Vec<TwitchSubEmoteEntry> {
    serde_json::from_value::<TwitchHelixEmotesResponseWire>(payload.clone())
        .map(|w| build_twitch_helix_emotes(w, source, unlocked_ids).0)
        .unwrap_or_default()
}

// ============================================================
// Combined Providers Service (BTTV + FFZ + Twitch + Community)
// ============================================================

#[derive(Debug, Clone)]
pub struct CommunityBadgeUrls {
    pub ffzap: String,
    pub dankchat: String,
    pub chatsen: String,
    pub homies: String,
    pub twir: String,
}

impl CommunityBadgeUrls {
    pub fn from_env() -> Self {
        let env_or = |key: &str, default: &str| {
            std::env::var(key)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| default.to_string())
        };
        Self {
            ffzap: env_or("TWIRCHAT_FFZAP_BADGES_URL", DEFAULT_FFZAP_BADGES_URL),
            dankchat: env_or("TWIRCHAT_DANKCHAT_BADGES_URL", DEFAULT_DANKCHAT_BADGES_URL),
            chatsen: env_or("TWIRCHAT_CHATSEN_BADGES_URL", DEFAULT_CHATSEN_BADGES_URL),
            homies: env_or("TWIRCHAT_HOMIES_BADGES_URL", DEFAULT_HOMIES_BADGES_URL),
            twir: env_or("TWIRCHAT_TWIR_BADGES_URL", DEFAULT_TWIR_BADGES_URL),
        }
    }
}

impl Default for CommunityBadgeUrls {
    fn default() -> Self {
        Self::from_env()
    }
}

type TimedUserEmotesEntry = (Arc<Vec<EmoteCatalogEntry>>, Instant);
type TwitchUserEmotesCache = Arc<StdRwLock<HashMap<String, TimedUserEmotesEntry>>>;
type TwitchOwnerProfile = (String, Option<String>);
type TwitchOwnerProfilesCache = Arc<StdRwLock<HashMap<String, TwitchOwnerProfile>>>;

#[derive(Clone)]
pub struct EmoteProvidersClient {
    http: reqwest::Client,
    bttv_api_url: String,
    ffz_api_url: String,
    twitch_helix_url: String,
    backend_url: String,
    community_urls: CommunityBadgeUrls,
    client_secret: Option<String>,
    badge_store: Option<TwitchBadgeCatalogStore>,
    ffzap_cache: SingleFlightCache<FfzApCatalog>,
    dankchat_cache: SingleFlightCache<CompactBadgeIndex>,
    chatsen_cache: SingleFlightCache<CompactBadgeIndex>,
    homies_cache: SingleFlightCache<CompactBadgeIndex>,
    twir_cache: SingleFlightCache<CompactBadgeIndex>,
    bttv_badges_cache: SingleFlightCache<CompactBadgeIndex>,
    ffz_badges_cache: SingleFlightCache<FfzBadgeCatalog>,
    bttv_global_emotes_cache: SingleFlightCache<Vec<EmoteCatalogEntry>>,
    ffz_global_emotes_cache: SingleFlightCache<Vec<EmoteCatalogEntry>>,
    twitch_global_badges_cache: SingleFlightCache<HashMap<String, ChatBadge>>,
    twitch_global_emotes_cache: SingleFlightCache<Vec<EmoteCatalogEntry>>,
    twitch_user_emotes_lock: Arc<Mutex<()>>,
    twitch_user_emotes_cache: TwitchUserEmotesCache,
    twitch_owner_profiles_cache: TwitchOwnerProfilesCache,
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
        let http = crate::net::http::shared_http_client();
        Self {
            http,
            bttv_api_url: bttv_api_url.into().trim_end_matches('/').to_string(),
            ffz_api_url: ffz_api_url.into().trim_end_matches('/').to_string(),
            twitch_helix_url: twitch_helix_url.into().trim_end_matches('/').to_string(),
            backend_url: backend_url.into().trim_end_matches('/').to_string(),
            community_urls: CommunityBadgeUrls::from_env(),
            client_secret,
            badge_store,
            ffzap_cache: SingleFlightCache::default(),
            dankchat_cache: SingleFlightCache::default(),
            chatsen_cache: SingleFlightCache::default(),
            homies_cache: SingleFlightCache::default(),
            twir_cache: SingleFlightCache::default(),
            bttv_badges_cache: SingleFlightCache::default(),
            ffz_badges_cache: SingleFlightCache::default(),
            bttv_global_emotes_cache: SingleFlightCache::default(),
            ffz_global_emotes_cache: SingleFlightCache::default(),
            twitch_global_badges_cache: SingleFlightCache::default(),
            twitch_global_emotes_cache: SingleFlightCache::default(),
            twitch_user_emotes_lock: Arc::new(Mutex::new(())),
            twitch_user_emotes_cache: Arc::new(StdRwLock::new(HashMap::new())),
            twitch_owner_profiles_cache: Arc::new(StdRwLock::new(HashMap::new())),
        }
    }

    pub fn with_community_urls(mut self, urls: CommunityBadgeUrls) -> Self {
        self.community_urls = urls;
        self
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

    pub async fn fetch_bttv_global(&self) -> Result<Arc<Vec<EmoteCatalogEntry>>, ProviderError> {
        let url = format!("{}/cached/emotes/global", self.bttv_api_url);
        self.bttv_global_emotes_cache
            .get_or_try_init(PROCESS_GLOBAL_CATALOG_TTL, || async move {
                let bytes = self.get_bytes(&url).await?;
                parse_bttv_emotes_bytes(&bytes, true)
            })
            .await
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
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        parse_bttv_emotes_bytes(&bytes, false)
    }

    pub async fn fetch_ffz_global(&self) -> Result<Arc<Vec<EmoteCatalogEntry>>, ProviderError> {
        let url = format!("{}/set/global", self.ffz_api_url);
        self.ffz_global_emotes_cache
            .get_or_try_init(PROCESS_GLOBAL_CATALOG_TTL, || async move {
                let bytes = self.get_bytes(&url).await?;
                parse_ffz_emotes_bytes(&bytes, true)
            })
            .await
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
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        let wire: FfzRoomResponseWire = serde_json::from_slice(&bytes)
            .map_err(|e| ProviderError::InvalidJson(e.to_string()))?;
        let emotes = build_ffz_emotes(Vec::new(), wire.sets, false);
        // Never trigger a global FFZ badge fetch from a per-channel room fetch; only consult
        // the already-loaded global FFZ catalog if present.
        let room_badges = if let Some(ffz_global) = self.ffz_badges_cache.read_fresh() {
            build_ffz_room_badges(clean, wire.room, &ffz_global)
        } else {
            build_ffz_room_badges(clean, wire.room, &FfzBadgeCatalog::default())
        };
        Ok((emotes, room_badges))
    }

    pub async fn get_bttv_badges(&self) -> Result<Arc<CompactBadgeIndex>, ProviderError> {
        let url = format!("{}/cached/badges", self.bttv_api_url);
        self.bttv_badges_cache
            .get_or_try_init(PROCESS_GLOBAL_CATALOG_TTL, || async move {
                let bytes = self.get_bytes(&url).await?;
                parse_bttv_badges_bytes(&bytes)
            })
            .await
    }

    pub async fn get_ffz_badges(&self) -> Result<Arc<FfzBadgeCatalog>, ProviderError> {
        let url = format!("{}/badges", self.ffz_api_url);
        self.ffz_badges_cache
            .get_or_try_init(PROCESS_GLOBAL_CATALOG_TTL, || async move {
                let bytes = self.get_bytes(&url).await?;
                parse_ffz_badges_bytes(&bytes)
            })
            .await
    }

    /// Resolves BTTV, FFZ, and all enabled community badges for a single Twitch user by reading
    /// `Arc`-backed compact catalogs in-place (cloning ONLY the 0–4 matched `ChatBadge`s).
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
        let (bttv_res, ffz_res, ffzap_opt, dankchat_opt, chatsen_opt, homies_opt, twir_opt) = tokio::join!(
            self.get_bttv_badges(),
            self.get_ffz_badges(),
            async {
                if prefs.ffzap {
                    Some(self.get_ffzap_catalog().await)
                } else {
                    None
                }
            },
            async {
                if prefs.dankchat {
                    Some(self.get_dankchat_index().await)
                } else {
                    None
                }
            },
            async {
                if prefs.chatsen {
                    Some(self.get_chatsen_index().await)
                } else {
                    None
                }
            },
            async {
                if prefs.homies {
                    Some(self.get_homies_index().await)
                } else {
                    None
                }
            },
            async {
                if prefs.twir {
                    Some(self.get_twir_index().await)
                } else {
                    None
                }
            },
        );

        let mut result = Vec::new();
        if let Ok(bttv) = bttv_res {
            bttv.extend_user_badges(user_id, &mut result);
        }
        if let Ok(ffz) = ffz_res {
            ffz.extend_user_badges(user_id, username, &mut result);
        }
        if let Some(catalog) = ffzap_opt
            && catalog.contains(user_id)
        {
            result.push(build_ffzap_badge(user_id));
        }
        if let Some(index) = dankchat_opt {
            index.extend_user_badges(user_id, &mut result);
        }
        if let Some(index) = chatsen_opt {
            index.extend_user_badges(user_id, &mut result);
        }
        if let Some(index) = homies_opt {
            index.extend_user_badges(user_id, &mut result);
        }
        if let Some(index) = twir_opt {
            index.extend_user_badges(user_id, &mut result);
        }

        result
    }

    async fn get_ffzap_catalog(&self) -> Arc<FfzApCatalog> {
        let url = self.community_urls.ffzap.clone();
        self.ffzap_cache
            .get_or_init_default_on_err(
                PROCESS_GLOBAL_CATALOG_TTL,
                COMMUNITY_BADGE_ERROR_TTL,
                || async {
                    let bytes = self.get_bytes(&url).await?;
                    parse_ffzap_badges_bytes(&bytes)
                },
            )
            .await
    }

    async fn get_dankchat_index(&self) -> Arc<CompactBadgeIndex> {
        let url = self.community_urls.dankchat.clone();
        self.dankchat_cache
            .get_or_init_default_on_err(
                PROCESS_GLOBAL_CATALOG_TTL,
                COMMUNITY_BADGE_ERROR_TTL,
                || async {
                    let bytes = self.get_bytes(&url).await?;
                    parse_dankchat_badges_bytes(&bytes)
                },
            )
            .await
    }

    async fn get_chatsen_index(&self) -> Arc<CompactBadgeIndex> {
        let url = self.community_urls.chatsen.clone();
        self.chatsen_cache
            .get_or_init_default_on_err(
                PROCESS_GLOBAL_CATALOG_TTL,
                COMMUNITY_BADGE_ERROR_TTL,
                || async {
                    let bytes = self.get_bytes(&url).await?;
                    parse_chatsen_badges_bytes(&bytes)
                },
            )
            .await
    }

    async fn get_homies_index(&self) -> Arc<CompactBadgeIndex> {
        let url = self.community_urls.homies.clone();
        self.homies_cache
            .get_or_init_default_on_err(
                PROCESS_GLOBAL_CATALOG_TTL,
                COMMUNITY_BADGE_ERROR_TTL,
                || async {
                    let bytes = self.get_bytes(&url).await?;
                    parse_homies_badges_bytes(&bytes)
                },
            )
            .await
    }

    async fn get_twir_index(&self) -> Arc<CompactBadgeIndex> {
        let url = self.community_urls.twir.clone();
        self.twir_cache
            .get_or_init_default_on_err(
                PROCESS_GLOBAL_CATALOG_TTL,
                COMMUNITY_BADGE_ERROR_TTL,
                || async {
                    let bytes = self.get_bytes(&url).await?;
                    parse_twir_badges_bytes(&bytes)
                },
            )
            .await
    }

    /// Loads global Twitch badges with single-flight deduplication (fetched once per process),
    /// checking `TwitchBadgeCatalogStore` in SQLite (2h TTL) first, then fetching via direct Helix
    /// (when authenticated) or backend `/api/twitch/badges`.
    pub async fn fetch_twitch_global_badges(
        &self,
        auth: Option<&TwitchAuthContext>,
    ) -> Result<Arc<HashMap<String, ChatBadge>>, ProviderError> {
        self.twitch_global_badges_cache
            .get_or_try_init(PROCESS_GLOBAL_CATALOG_TTL, || async move {
                let now_secs = Utc::now().timestamp();
                if let Some(store) = &self.badge_store
                    && let Ok(Some(cached)) = store.read(GLOBAL_TWITCH_BADGE_SCOPE)
                {
                    let fetched_secs = normalize_badge_fetched_at_secs(cached.fetched_at);
                    if now_secs.saturating_sub(fetched_secs) < TWITCH_GLOBAL_BADGE_TTL_SECS {
                        let parsed = parse_twitch_badges_payload(&cached.payload);
                        if !parsed.is_empty() {
                            return Ok(parsed);
                        }
                    }
                }

                let bytes = if let Some(auth) = auth {
                    let url = format!("{}/chat/badges/global", self.twitch_helix_url);
                    match self.get_helix_bytes(&url, auth).await {
                        Ok(b) => b,
                        Err(helix_err) => {
                            let fallback_url = format!("{}/api/twitch/badges", self.backend_url);
                            self.get_backend_bytes(&fallback_url)
                                .await
                                .map_err(|_| helix_err)?
                        }
                    }
                } else {
                    let url = format!("{}/api/twitch/badges", self.backend_url);
                    self.get_backend_bytes(&url).await?
                };

                let parsed = parse_twitch_badges_bytes(&bytes)?;
                if parsed.is_empty() {
                    return Err(ProviderError::InvalidJson(
                        "empty twitch global badges payload".to_string(),
                    ));
                }
                if let Some(store) = &self.badge_store {
                    let payload_val = serialize_twitch_badges_for_store(&parsed);
                    let _ = store.write(
                        GLOBAL_TWITCH_BADGE_SCOPE,
                        &payload_val,
                        Utc::now().timestamp_millis(),
                    );
                }
                Ok(parsed)
            })
            .await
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
        {
            let fetched_secs = normalize_badge_fetched_at_secs(cached.fetched_at);
            if now_secs.saturating_sub(fetched_secs) < TWITCH_CHANNEL_BADGE_TTL_SECS {
                let parsed = parse_twitch_badges_payload(&cached.payload);
                if !parsed.is_empty() {
                    return Ok(parsed);
                }
            }
        }

        let bytes = match (auth, broadcaster_id) {
            (Some(auth), Some(bid)) if !bid.is_empty() => {
                let url = format!(
                    "{}/chat/badges?broadcaster_id={}",
                    self.twitch_helix_url,
                    urlencoding::encode(bid)
                );
                match self.get_helix_bytes(&url, auth).await {
                    Ok(b) => b,
                    Err(helix_err) => {
                        let fallback_url = format!(
                            "{}/api/twitch/badges?broadcasterLogin={}&scope=channel",
                            self.backend_url,
                            urlencoding::encode(&login)
                        );
                        self.get_backend_bytes(&fallback_url)
                            .await
                            .map_err(|_| helix_err)?
                    }
                }
            }
            _ => {
                let url = format!(
                    "{}/api/twitch/badges?broadcasterLogin={}&scope=channel",
                    self.backend_url,
                    urlencoding::encode(&login)
                );
                self.get_backend_bytes(&url).await?
            }
        };

        let parsed = parse_twitch_badges_bytes(&bytes)?;
        if !parsed.is_empty()
            && let Some(store) = &self.badge_store
        {
            let payload_val = serialize_twitch_badges_for_store(&parsed);
            let _ = store.write(&scope, &payload_val, Utc::now().timestamp_millis());
        }
        Ok(parsed)
    }

    /// Fetches Twitch global emotes strictly once per process with single-flight deduplication.
    pub async fn fetch_twitch_global_emotes(
        &self,
        auth: &TwitchAuthContext,
    ) -> Result<Arc<Vec<EmoteCatalogEntry>>, ProviderError> {
        let url = format!("{}/chat/emotes/global", self.twitch_helix_url);
        self.twitch_global_emotes_cache
            .get_or_try_init(PROCESS_GLOBAL_CATALOG_TTL, || async move {
                let bytes = self.get_helix_bytes(&url, auth).await?;
                let (parsed, _) =
                    parse_twitch_helix_emotes_bytes(&bytes, EmoteSource::Global, None)?;
                Ok(parsed.into_iter().map(|e| e.entry).collect())
            })
            .await
    }

    /// Batch-resolves Twitch user IDs to `(display_name, avatar_url)` via Helix `GET /users?id=...`
    /// in chunks of 100, caching resolved profiles in-memory.
    async fn resolve_twitch_owner_profiles(
        &self,
        auth: &TwitchAuthContext,
        owner_ids: &[String],
    ) -> HashMap<String, (String, Option<String>)> {
        let mut resolved = HashMap::new();
        let mut missing = Vec::new();
        if let Ok(cache) = self.twitch_owner_profiles_cache.read() {
            for id in owner_ids {
                if let Some(hit) = cache.get(id) {
                    resolved.insert(id.clone(), hit.clone());
                } else {
                    missing.push(id.clone());
                }
            }
        } else {
            missing.extend(owner_ids.iter().cloned());
        }

        if !missing.is_empty() {
            let mut newly_resolved = Vec::new();
            for chunk in missing.chunks(100) {
                let mut url = format!("{}/users?", self.twitch_helix_url);
                for (idx, id) in chunk.iter().enumerate() {
                    if idx > 0 {
                        url.push('&');
                    }
                    url.push_str("id=");
                    url.push_str(&urlencoding::encode(id));
                }
                if let Ok(bytes) = self.get_helix_bytes(&url, auth).await
                    && let Ok(parsed) = serde_json::from_slice::<TwitchUsersAvatarResponse>(&bytes)
                {
                    for user in parsed.data {
                        let Some(id) = user.id.filter(|s| !s.is_empty()) else {
                            continue;
                        };
                        let name = user
                            .display_name
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| user.login.filter(|s| !s.trim().is_empty()))
                            .unwrap_or_else(|| id.clone());
                        let avatar = user
                            .profile_image_url
                            .filter(|s| s.starts_with("https://") || s.starts_with("http://"));
                        newly_resolved.push((id, (name, avatar)));
                    }
                }
            }

            if !newly_resolved.is_empty() {
                if let Ok(mut cache) = self.twitch_owner_profiles_cache.write() {
                    if cache.len() + newly_resolved.len() > MAX_TWITCH_OWNER_PROFILES {
                        cache.clear();
                    }
                    for (id, profile) in &newly_resolved {
                        cache.insert(id.clone(), profile.clone());
                    }
                }
                for (id, profile) in newly_resolved {
                    resolved.insert(id, profile);
                }
            }
        }

        resolved
    }

    /// Invalidates cached `/chat/emotes/user` entries for `user_id` so the next fetch pulls fresh
    /// unlocked emotes immediately.
    pub fn invalidate_twitch_user_emotes(&self, user_id: &str) {
        let uid = user_id.trim();
        if !uid.is_empty()
            && let Ok(mut guard) = self.twitch_user_emotes_cache.write()
        {
            guard.remove(uid);
        }
    }

    /// Fetches all Twitch emotes available to `user_id` via paginated Helix `/chat/emotes/user`,
    /// resolves channel owner names & avatars via batched `/users?id=...`, and caches the result
    /// per user with single-flight deduplication (5 min TTL unless `force` is true).
    pub async fn fetch_twitch_user_emotes(
        &self,
        auth: &TwitchAuthContext,
        user_id: &str,
        force: bool,
    ) -> Result<Arc<Vec<EmoteCatalogEntry>>, ProviderError> {
        let uid = user_id.trim();
        if uid.is_empty() {
            return Ok(Arc::new(Vec::new()));
        }
        if !force
            && let Ok(guard) = self.twitch_user_emotes_cache.read()
            && let Some((cached, exp)) = guard.get(uid)
            && *exp > Instant::now()
        {
            return Ok(Arc::clone(cached));
        }

        let _flight = self.twitch_user_emotes_lock.lock().await;
        if !force
            && let Ok(guard) = self.twitch_user_emotes_cache.read()
            && let Some((cached, exp)) = guard.get(uid)
            && *exp > Instant::now()
        {
            return Ok(Arc::clone(cached));
        }

        let mut user_emotes = Vec::new();
        let mut seen_cursors = HashSet::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_TWITCH_USER_EMOTE_PAGES {
            let mut url = format!(
                "{}/chat/emotes/user?user_id={}",
                self.twitch_helix_url,
                urlencoding::encode(uid)
            );
            if let Some(ref c) = cursor {
                url.push_str("&after=");
                url.push_str(&urlencoding::encode(c));
            }
            let bytes = self.get_helix_bytes(&url, auth).await?;
            let (parsed, next_cursor) =
                parse_twitch_helix_emotes_bytes(&bytes, EmoteSource::Collectibles, None)?;
            user_emotes.extend(parsed.into_iter().map(|item| item.entry));
            if user_emotes.len() >= MAX_TWITCH_USER_EMOTES {
                break;
            }
            match next_cursor {
                Some(next) if seen_cursors.insert(next.clone()) => cursor = Some(next),
                _ => break,
            }
        }

        let mut owner_id_set = HashSet::new();
        let mut owner_ids = Vec::new();
        for emote in &user_emotes {
            if let Some(oid) = emote.owner_id()
                && owner_id_set.insert(oid.to_string())
            {
                owner_ids.push(oid.to_string());
            }
        }
        if !owner_ids.is_empty() {
            let profiles = self.resolve_twitch_owner_profiles(auth, &owner_ids).await;
            for emote in &mut user_emotes {
                if let Some(oid) = emote.owner_id().map(str::to_string)
                    && let Some((name, avatar)) = profiles.get(&oid)
                {
                    let owner = emote.owner_mut();
                    owner.owner_name = Some(name.clone());
                    owner.owner_avatar_url = avatar.clone();
                }
            }
        }

        let built = Arc::new(user_emotes);
        if let Ok(mut guard) = self.twitch_user_emotes_cache.write() {
            if guard.len() >= 16 && !guard.contains_key(uid) {
                guard.clear();
            }
            guard.insert(
                uid.to_string(),
                (Arc::clone(&built), Instant::now() + TWITCH_USER_EMOTES_TTL),
            );
        }
        Ok(built)
    }

    /// Fetches channel-scoped (and optional user-unlocked) Twitch Helix emotes WITHOUT re-fetching
    /// `/chat/emotes/global`.
    pub async fn fetch_twitch_channel_helix_emotes(
        &self,
        auth: &TwitchAuthContext,
        broadcaster_id: Option<&str>,
        user_id: Option<&str>,
    ) -> Result<(Vec<TwitchSubEmoteEntry>, Vec<EmoteCatalogEntry>), ProviderError> {
        let mut user_emotes = Vec::new();
        let mut unlocked_ids = HashSet::new();
        if let Some(uid) = user_id.filter(|s| !s.is_empty()) {
            let fetched = self.fetch_twitch_user_emotes(auth, uid, false).await?;
            for item in fetched.iter() {
                unlocked_ids.insert(item.id.clone());
            }
            user_emotes = (*fetched).clone();
        }

        let mut channel_emotes = Vec::new();
        if let Some(bid) = broadcaster_id.filter(|s| !s.is_empty()) {
            let ch_url = format!(
                "{}/chat/emotes?broadcaster_id={}",
                self.twitch_helix_url,
                urlencoding::encode(bid)
            );
            let bytes = self.get_helix_bytes(&ch_url, auth).await?;
            let is_own_channel = user_id.is_some_and(|uid| uid == bid);
            let unlocked_ref = if user_id.is_some() && !is_own_channel {
                Some(&unlocked_ids)
            } else {
                None
            };
            let (mut parsed, _) =
                parse_twitch_helix_emotes_bytes(&bytes, EmoteSource::Channel, unlocked_ref)?;

            let cached_owner = self
                .twitch_owner_profiles_cache
                .read()
                .ok()
                .and_then(|c| c.get(bid).cloned());
            for item in &mut parsed {
                if item.entry.owner_id().is_none() {
                    item.entry.owner_mut().owner_id = Some(bid.to_string());
                }
                if let Some((name, avatar)) = &cached_owner {
                    let owner = item.entry.owner_mut();
                    if owner.owner_name.is_none() {
                        owner.owner_name = Some(name.clone());
                    }
                    if owner.owner_avatar_url.is_none() {
                        owner.owner_avatar_url = avatar.clone();
                    }
                }
            }

            // Apply unlocked channel-points emotes for this broadcaster (including modified emotes
            // like `<emote>_BW` that do not appear in `/chat/emotes?broadcaster_id=`).
            let cp_for_channel: Vec<&EmoteCatalogEntry> = user_emotes
                .iter()
                .filter(|e| e.owner_id() == Some(bid) && e.is_channel_points_emote())
                .collect();
            if !cp_for_channel.is_empty() {
                let mut existing_idx: HashMap<String, usize> = parsed
                    .iter()
                    .enumerate()
                    .map(|(i, item)| (item.entry.id.clone(), i))
                    .collect();
                for cp in cp_for_channel {
                    if let Some(&idx) = existing_idx.get(&cp.id) {
                        parsed[idx].entry.locked = false;
                        parsed[idx].entry.twitch_emote_type = Some("channel_points".to_string());
                    } else {
                        let mut extra = cp.clone();
                        extra.source = Some(EmoteSource::Channel);
                        extra.locked = false;
                        existing_idx.insert(extra.id.clone(), parsed.len());
                        parsed.push(TwitchSubEmoteEntry {
                            tier: extra.tier,
                            entry: extra,
                        });
                    }
                }
            }

            channel_emotes = parsed;
        }

        Ok((channel_emotes, user_emotes))
    }

    /// Fetches Twitch global (single-flight cached), channel, and user-unlocked emotes from Helix
    /// for `EmotePicker`, marking tier 1/2/3 & locked subscriber emotes.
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
        let global_emotes = (*self.fetch_twitch_global_emotes(auth).await?).clone();
        let (channel_emotes, user_emotes) = self
            .fetch_twitch_channel_helix_emotes(auth, broadcaster_id, user_id)
            .await?;
        Ok((global_emotes, channel_emotes, user_emotes))
    }

    async fn get_bytes(&self, url: &str) -> Result<Vec<u8>, ProviderError> {
        let resp = self
            .http
            .get(url)
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(ProviderError::HttpStatus(resp.status().as_u16()));
        }
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| ProviderError::Http(e.to_string()))
    }

    async fn get_helix_bytes(
        &self,
        url: &str,
        auth: &TwitchAuthContext,
    ) -> Result<Vec<u8>, ProviderError> {
        let resp = self
            .http
            .get(url)
            .timeout(Duration::from_secs(12))
            .header("Authorization", format!("Bearer {}", auth.access_token))
            .header("Client-Id", &auth.client_id)
            .send()
            .await
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(ProviderError::HttpStatus(resp.status().as_u16()));
        }
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| ProviderError::Http(e.to_string()))
    }

    async fn get_backend_bytes(&self, url: &str) -> Result<Vec<u8>, ProviderError> {
        let mut req = self.http.get(url).timeout(Duration::from_secs(12));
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
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| ProviderError::Http(e.to_string()))
    }
}

// ============================================================
// Avatar Resolver (Twitch + Kick, 2,000-entry LRU, in-flight dedup)
// ============================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTwitchUserProfile {
    pub id: String,
    pub login: String,
    pub display_name: String,
    pub avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct TwitchUsersAvatarResponse {
    #[serde(default)]
    data: Vec<TwitchUserAvatarItem>,
}

#[derive(Deserialize)]
struct TwitchUserAvatarItem {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    login: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    profile_image_url: Option<String>,
}

#[derive(Deserialize, Default)]
struct BackendUserFields {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    login: Option<String>,
    #[serde(default, rename = "displayName", alias = "display_name")]
    display_name: Option<String>,
    #[serde(
        default,
        rename = "avatarUrl",
        alias = "profile_image_url",
        alias = "profileImageUrl"
    )]
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct BackendUserAvatarResponse {
    #[serde(default)]
    user: Option<BackendUserFields>,
    #[serde(flatten)]
    flat: BackendUserFields,
}

#[derive(Deserialize)]
struct IvrTwitchUser {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    login: Option<String>,
    #[serde(default, rename = "displayName")]
    display_name: Option<String>,
    #[serde(default)]
    logo: Option<String>,
}

#[derive(Deserialize)]
struct KickChannelAvatarResponse {
    #[serde(default)]
    user: Option<KickChannelAvatarUser>,
}

#[derive(Deserialize)]
struct KickChannelAvatarUser {
    #[serde(default)]
    profile_pic: Option<String>,
}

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

    fn clear_negative(&mut self) {
        self.entries.retain(|_, v| v.url.is_some());
        self.order.retain(|k| self.entries.contains_key(k));
    }
}

#[derive(Clone)]
pub struct AvatarResolver {
    http: reqwest::Client,
    backend_url: String,
    twitch_helix_url: String,
    kick_api_url: String,
    ivr_api_url: String,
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
        let http = crate::net::http::shared_http_client();
        Self {
            http,
            backend_url: backend_url.into().trim_end_matches('/').to_string(),
            twitch_helix_url: twitch_helix_url.into().trim_end_matches('/').to_string(),
            kick_api_url: kick_api_url.into().trim_end_matches('/').to_string(),
            ivr_api_url: DEFAULT_IVR_TWITCH_USER_URL.to_string(),
            client_secret,
            state: Arc::new(Mutex::new(AvatarCacheState::default())),
        }
    }

    pub fn with_ivr_url(mut self, ivr_url: impl Into<String>) -> Self {
        self.ivr_api_url = ivr_url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn default_resolver() -> Self {
        Self::new(
            crate::config::DEFAULT_BACKEND_URL,
            DEFAULT_TWITCH_HELIX_URL,
            DEFAULT_KICK_API_URL,
            None,
        )
    }

    pub async fn clear_negative_cache(&self) {
        self.state.lock().await.clear_negative();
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

    /// Resolves a full Twitch user profile (`id`, `login`, `display_name`, `avatar_url`) using
    /// Helix (when authenticated) -> TwirChat Backend (`/api/twitch/user`) -> unauthenticated IVR.
    pub async fn resolve_twitch_user_profile(
        &self,
        id_or_login: &str,
        by_id: bool,
        twitch_auth: Option<&(String, String)>,
    ) -> Option<ResolvedTwitchUserProfile> {
        let clean = id_or_login
            .trim()
            .trim_start_matches(['#', '@'])
            .to_ascii_lowercase();
        if clean.is_empty() {
            return None;
        }

        // 1. Direct Helix `/users`
        if let Some((access_token, client_id)) = twitch_auth {
            let query = if by_id {
                format!("id={}", urlencoding::encode(&clean))
            } else {
                format!("login={}", urlencoding::encode(&clean))
            };
            let url = format!("{}/users?{query}", self.twitch_helix_url);
            if let Ok(resp) = self
                .http
                .get(&url)
                .timeout(Duration::from_secs(4))
                .header("Authorization", format!("Bearer {access_token}"))
                .header("Client-Id", client_id)
                .send()
                .await
                && resp.status().is_success()
                && let Ok(parsed) = resp.json::<TwitchUsersAvatarResponse>().await
                && let Some(user) = parsed.data.into_iter().next()
                && let Some(id) = user.id.filter(|s| !s.is_empty())
            {
                let login = user
                    .login
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| clean.clone());
                let display_name = user
                    .display_name
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| login.clone());
                return Some(ResolvedTwitchUserProfile {
                    id,
                    login,
                    display_name,
                    avatar_url: user.profile_image_url.filter(|s| !s.is_empty()),
                });
            }
        }

        // 2. TwirChat Backend `/api/twitch/user?userId=...` or `?login=...`
        let backend_param = if by_id { "userId" } else { "login" };
        let backend_url = format!(
            "{}/api/twitch/user?{backend_param}={}",
            self.backend_url,
            urlencoding::encode(&clean)
        );
        let mut req = self.http.get(&backend_url).timeout(Duration::from_secs(4));
        if let Some(secret) = &self.client_secret {
            req = req.header(DESKTOP_CLIENT_SECRET_HEADER, secret);
        }
        if let Ok(resp) = req.send().await
            && resp.status().is_success()
            && let Ok(parsed) = resp.json::<BackendUserAvatarResponse>().await
        {
            let fields = parsed.user.unwrap_or(parsed.flat);
            let avatar_url = fields.avatar_url.filter(|s| !s.is_empty());
            let id = fields
                .id
                .filter(|s| !s.is_empty())
                .or_else(|| by_id.then(|| clean.clone()));
            if let Some(id) = id
                && (avatar_url.is_some() || fields.login.is_some() || fields.display_name.is_some())
            {
                let login = fields
                    .login
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| if by_id { id.clone() } else { clean.clone() });
                let display_name = fields
                    .display_name
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| login.clone());
                return Some(ResolvedTwitchUserProfile {
                    id,
                    login,
                    display_name,
                    avatar_url,
                });
            }
        }

        // 3. Unauthenticated public IVR fallback (`GET https://api.ivr.fi/v2/twitch/user`)
        let ivr_param = if by_id { "id" } else { "login" };
        let ivr_url = format!(
            "{}?{ivr_param}={}",
            self.ivr_api_url,
            urlencoding::encode(&clean)
        );
        if let Ok(resp) = self
            .http
            .get(&ivr_url)
            .timeout(Duration::from_secs(4))
            .header("Accept", "application/json")
            .send()
            .await
            && resp.status().is_success()
            && let Ok(users) = resp.json::<Vec<IvrTwitchUser>>().await
            && let Some(user) = users.into_iter().next()
            && let Some(id) = user.id.filter(|s| !s.is_empty())
        {
            let login = user
                .login
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| clean.clone());
            let display_name = user
                .display_name
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| login.clone());
            return Some(ResolvedTwitchUserProfile {
                id,
                login,
                display_name,
                avatar_url: user.logo.filter(|s| !s.is_empty()),
            });
        }

        None
    }

    async fn fetch_twitch_avatar(
        &self,
        user_id: &str,
        auth: Option<&TwitchAuthContext>,
    ) -> Option<String> {
        let is_numeric = user_id.bytes().all(|b| b.is_ascii_digit());
        let auth_pair = auth.map(|a| (a.access_token.clone(), a.client_id.clone()));
        self.resolve_twitch_user_profile(user_id, is_numeric, auth_pair.as_ref())
            .await
            .and_then(|profile| profile.avatar_url)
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
            .timeout(Duration::from_secs(4))
            .header("Accept", "application/json")
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let parsed: KickChannelAvatarResponse = resp.json().await.ok()?;
        parsed
            .user
            .and_then(|u| u.profile_pic)
            .filter(|s| !s.is_empty())
    }
}
