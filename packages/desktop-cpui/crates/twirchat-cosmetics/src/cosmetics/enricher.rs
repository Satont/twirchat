use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, RwLock, Weak};

use serde::{Deserialize, Serialize};

use crate::cosmetics::paint::CosmeticPaint;
use crate::cosmetics::providers::{FfzRoomBadges, is_twitch_platform_or_event_emote_type};
use crate::cosmetics::seventv::SevenTvUserCosmetics;
use crate::model::{
    ChatBadge, EmoteCatalogEntry, EmoteOccurrence, EmotePreferences, EmoteProvider, EmoteSource,
    EmoteSpan, NormalizedChatMessage, Platform,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmotePickerSectionKind {
    Favorites,
    Channel,
    SubscribedChannel,
    ChannelPoints,
    Global,
    SevenTv,
    Bttv,
    Ffz,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmotePickerSubGroup {
    pub label: String,
    pub emotes: Vec<EmoteCatalogEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmotePickerSection {
    pub id: String,
    pub kind: EmotePickerSectionKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_avatar_url: Option<String>,
    pub emotes: Vec<EmoteCatalogEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sub_groups: Vec<EmotePickerSubGroup>,
}

type CompiledEmoteMap = Arc<HashMap<Box<str>, Arc<EmoteCatalogEntry>>>;
type InternKey = (EmoteProvider, Box<str>, Box<str>);

const MAX_USER_COSMETICS: usize = 1_024;
const MAX_USER_PROVIDER_BADGES: usize = 1_024;
const MAX_PERSONAL_EMOTE_USERS: usize = 256;
const INTERN_POOL_PRUNE_THRESHOLD: usize = 4_096;

#[derive(Debug, Clone, Default)]
struct ChannelCatalogState {
    twitch_channel: Vec<Arc<EmoteCatalogEntry>>,
    twitch_channel_owner_id: Option<String>,
    twitch_channel_display_name: Option<String>,
    twitch_channel_avatar_url: Option<String>,
    seventv_channel: Vec<Arc<EmoteCatalogEntry>>,
    bttv_channel: Vec<Arc<EmoteCatalogEntry>>,
    ffz_channel: Vec<Arc<EmoteCatalogEntry>>,
    ffz_room_badges: FfzRoomBadges,
}

#[derive(Debug)]
struct StoredUserCosmetics {
    cosmetics: SevenTvUserCosmetics,
    paint: Option<Arc<CosmeticPaint>>,
    last_used_seq: u64,
}

#[derive(Debug, Default)]
struct RegistryInner {
    preferences: EmotePreferences,
    global_revision: u64,
    global_twitch: Vec<Arc<EmoteCatalogEntry>>,
    global_seventv: Vec<Arc<EmoteCatalogEntry>>,
    global_bttv: Vec<Arc<EmoteCatalogEntry>>,
    global_ffz: Vec<Arc<EmoteCatalogEntry>>,
    /// Global lookup map compiled once per global/preference change (NEVER copied per channel).
    compiled_globals: CompiledEmoteMap,
    /// Weak interning pool so identical emotes shared across channels reuse one `Arc`.
    emote_intern_pool: HashMap<InternKey, Weak<EmoteCatalogEntry>>,
    channels: HashMap<(Platform, String), ChannelCatalogState>,
    /// Pre-compiled channel-only lookup tables keyed by `(platform, norm_channel_id)`.
    compiled_channels: HashMap<(Platform, String), (u64, CompiledEmoteMap)>,
    /// User-scoped Twitch emotes from Helix `/chat/emotes/user`, keyed by Twitch user ID
    /// (own channel, subscribed channels, channel-points unlocks, and platform/event emotes).
    user_twitch_emotes: HashMap<String, Vec<Arc<EmoteCatalogEntry>>>,
    /// Author-scoped personal 7TV emote sets keyed by `(platform, user_id)` (max 256).
    personal_emotes: HashMap<(Platform, String), Vec<Arc<EmoteCatalogEntry>>>,
    /// Pre-compiled personal lookup maps keyed by `(platform, user_id)` (max 256).
    compiled_personal: HashMap<(Platform, String), CompiledEmoteMap>,
    personal_emotes_order: VecDeque<(Platform, String)>,
    /// Cached 7TV user cosmetics (active badge, `Arc<CosmeticPaint>`, inventory badges; max 1,024).
    /// Nested by `Platform` so lookups take `&str` with zero `String` allocation.
    user_cosmetics: HashMap<Platform, HashMap<String, StoredUserCosmetics>>,
    user_cosmetics_count: usize,
    user_cosmetics_seq: u64,
    /// Cached non-7TV provider & community badges keyed by `(platform, user_id)` (max 1,024).
    user_provider_badges: HashMap<(Platform, String), Vec<ChatBadge>>,
    user_provider_badges_order: VecDeque<(Platform, String)>,
}

impl RegistryInner {
    fn bump_global(&mut self) {
        self.global_revision = self.global_revision.wrapping_add(1);
        self.compiled_globals = self.compile_global_map();
        self.compiled_channels.clear();
    }

    fn prune_intern_pool_if_needed(&mut self, force: bool) {
        if force || self.emote_intern_pool.len() > INTERN_POOL_PRUNE_THRESHOLD {
            self.emote_intern_pool
                .retain(|_, weak| weak.strong_count() > 0);
        }
    }

    fn intern_arc(
        &mut self,
        provider: EmoteProvider,
        entry: Arc<EmoteCatalogEntry>,
    ) -> Arc<EmoteCatalogEntry> {
        let key: InternKey = (
            provider,
            entry.id.as_str().into(),
            entry.name.as_str().into(),
        );
        if let Some(existing) = self.emote_intern_pool.get(&key).and_then(Weak::upgrade)
            && existing.image_url == entry.image_url
            && existing.scale_urls == entry.scale_urls
            && existing.animated == entry.animated
            && existing.zero_width == entry.zero_width
            && existing.source == entry.source
            && existing.locked == entry.locked
            && existing.tier == entry.tier
            && existing.twitch_emote_type == entry.twitch_emote_type
            && existing.owner == entry.owner
        {
            return existing;
        }
        let arc = if entry.provider == Some(provider) {
            entry
        } else {
            let mut cloned = (*entry).clone();
            cloned.provider = Some(provider);
            Arc::new(cloned)
        };
        self.emote_intern_pool.insert(key, Arc::downgrade(&arc));
        self.prune_intern_pool_if_needed(false);
        arc
    }

    fn compile_global_map(&self) -> CompiledEmoteMap {
        let prefs = &self.preferences;
        let mut map: HashMap<Box<str>, Arc<EmoteCatalogEntry>> = HashMap::new();

        for &provider in &prefs.precedence {
            if !prefs.enabled.get(&provider).copied().unwrap_or(true) {
                continue;
            }
            let global_slice: &[Arc<EmoteCatalogEntry>] = match provider {
                EmoteProvider::Twitch => &self.global_twitch,
                EmoteProvider::SevenTv => &self.global_seventv,
                EmoteProvider::Bttv => &self.global_bttv,
                EmoteProvider::Ffz => &self.global_ffz,
            };
            for entry in global_slice {
                if entry.source == Some(EmoteSource::Personal) && !prefs.personal {
                    continue;
                }
                if map.contains_key(entry.name.as_str()) {
                    continue;
                }
                map.insert(entry.name.as_str().into(), Arc::clone(entry));
            }
        }

        Arc::new(map)
    }

    /// Compiles ONLY channel-specific emotes for `chan_key` (never duplicates global emotes).
    fn compile_channel_map(&self, chan_key: &(Platform, String)) -> CompiledEmoteMap {
        let prefs = &self.preferences;
        let Some(chan) = self.channels.get(chan_key) else {
            return Arc::new(HashMap::new());
        };
        let mut map: HashMap<Box<str>, Arc<EmoteCatalogEntry>> = HashMap::new();

        for &provider in &prefs.precedence {
            if !prefs.enabled.get(&provider).copied().unwrap_or(true) {
                continue;
            }
            let channel_slice: &[Arc<EmoteCatalogEntry>] = match provider {
                EmoteProvider::Twitch => &chan.twitch_channel,
                EmoteProvider::SevenTv => &chan.seventv_channel,
                EmoteProvider::Bttv => &chan.bttv_channel,
                EmoteProvider::Ffz => &chan.ffz_channel,
            };

            for entry in channel_slice
                .iter()
                .filter(|e| e.source != Some(EmoteSource::Global))
                .chain(
                    channel_slice
                        .iter()
                        .filter(|e| e.source == Some(EmoteSource::Global)),
                )
            {
                if entry.source == Some(EmoteSource::Personal) && !prefs.personal {
                    continue;
                }
                if map.contains_key(entry.name.as_str()) {
                    continue;
                }
                map.insert(entry.name.as_str().into(), Arc::clone(entry));
            }
        }

        Arc::new(map)
    }
}

#[derive(Debug, Clone, Default)]
pub struct UnlockedTwitchEmoteKeys {
    /// Emote IDs currently entitled/unlocked for the viewer (from Helix `/chat/emotes/user`
    /// and unlocked channel catalog entries).
    pub unlocked_ids: HashSet<String>,
    /// Channel-scoped emote names/tokens currently entitled/unlocked for the viewer.
    pub unlocked_tokens: HashSet<String>,
    /// Emote IDs specifically unlocked via Channel Points (base or modified variants).
    pub channel_points_ids: HashSet<String>,
}

/// Thread-safe coordinator for emotes, badges, 7TV paints, author-scoped personal emote sets,
/// and `EmotePicker` catalog queries.
#[derive(Clone, Default)]
pub struct CosmeticsRegistry {
    inner: Arc<RwLock<RegistryInner>>,
}

impl CosmeticsRegistry {
    pub fn new(preferences: EmotePreferences) -> Self {
        Self {
            inner: Arc::new(RwLock::new(RegistryInner {
                preferences,
                ..Default::default()
            })),
        }
    }

    pub fn preferences(&self) -> EmotePreferences {
        self.inner
            .read()
            .map(|g| g.preferences.clone())
            .unwrap_or_default()
    }

    pub fn set_preferences(&self, preferences: EmotePreferences) {
        if let Ok(mut g) = self.inner.write() {
            g.preferences = preferences;
            g.bump_global();
        }
    }

    pub fn set_global_emotes(&self, provider: EmoteProvider, emotes: Vec<EmoteCatalogEntry>) {
        let shared: Vec<Arc<EmoteCatalogEntry>> = emotes
            .into_iter()
            .map(|mut e| {
                e.provider = Some(provider);
                Arc::new(e)
            })
            .collect();
        self.set_global_emotes_shared(provider, shared);
    }

    pub fn set_global_emotes_shared(
        &self,
        provider: EmoteProvider,
        emotes: Vec<Arc<EmoteCatalogEntry>>,
    ) {
        if let Ok(mut g) = self.inner.write() {
            let interned: Vec<Arc<EmoteCatalogEntry>> = emotes
                .into_iter()
                .map(|e| g.intern_arc(provider, e))
                .collect();
            match provider {
                EmoteProvider::Twitch => g.global_twitch = interned,
                EmoteProvider::SevenTv => g.global_seventv = interned,
                EmoteProvider::Bttv => g.global_bttv = interned,
                EmoteProvider::Ffz => g.global_ffz = interned,
            }
            g.bump_global();
            g.prune_intern_pool_if_needed(true);
        }
    }

    pub fn set_channel_emotes(
        &self,
        platform: Platform,
        channel_id: &str,
        provider: EmoteProvider,
        emotes: Vec<EmoteCatalogEntry>,
    ) {
        let shared: Vec<Arc<EmoteCatalogEntry>> = emotes
            .into_iter()
            .map(|mut e| {
                e.provider = Some(provider);
                Arc::new(e)
            })
            .collect();
        self.set_channel_emotes_shared(platform, channel_id, provider, shared);
    }

    pub fn set_channel_emotes_shared(
        &self,
        platform: Platform,
        channel_id: &str,
        provider: EmoteProvider,
        emotes: Vec<Arc<EmoteCatalogEntry>>,
    ) {
        let key = (platform, platform.normalize_channel_id(channel_id));
        if let Ok(mut g) = self.inner.write() {
            let interned: Vec<Arc<EmoteCatalogEntry>> = emotes
                .into_iter()
                .map(|e| g.intern_arc(provider, e))
                .collect();
            let entry = g.channels.entry(key.clone()).or_default();
            match provider {
                EmoteProvider::Twitch => entry.twitch_channel = interned,
                EmoteProvider::SevenTv => entry.seventv_channel = interned,
                EmoteProvider::Bttv => entry.bttv_channel = interned,
                EmoteProvider::Ffz => entry.ffz_channel = interned,
            }
            g.compiled_channels.remove(&key);
        }
    }

    /// Stores resolved broadcaster identity metadata (`owner_id`, `display_name`, `avatar_url`)
    /// for a channel so `EmotePicker` can display its username and avatar and avoid duplicating
    /// the current channel in the user's subscribed-channel rail tabs.
    pub fn set_channel_identity(
        &self,
        platform: Platform,
        channel_id: &str,
        owner_id: Option<String>,
        display_name: Option<String>,
        avatar_url: Option<String>,
    ) {
        let key = (platform, platform.normalize_channel_id(channel_id));
        if let Ok(mut g) = self.inner.write() {
            let entry = g.channels.entry(key).or_default();
            if owner_id.is_some() {
                entry.twitch_channel_owner_id = owner_id;
            }
            if display_name
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
            {
                entry.twitch_channel_display_name = display_name;
            }
            if avatar_url.as_deref().is_some_and(|s| !s.trim().is_empty()) {
                entry.twitch_channel_avatar_url = avatar_url;
            }
        }
    }

    /// Stores user-scoped Twitch emotes fetched from Helix `/chat/emotes/user` (own channel,
    /// subscribed channels, channel-points unlocks, and platform/event emotes) keyed by Twitch
    /// user ID without overwriting `global_twitch`.
    pub fn set_user_twitch_emotes(&self, user_id: &str, emotes: Vec<EmoteCatalogEntry>) {
        let shared: Vec<Arc<EmoteCatalogEntry>> = emotes
            .into_iter()
            .map(|mut e| {
                e.provider = Some(EmoteProvider::Twitch);
                Arc::new(e)
            })
            .collect();
        self.set_user_twitch_emotes_shared(user_id, shared);
    }

    pub fn set_user_twitch_emotes_shared(
        &self,
        user_id: &str,
        emotes: Vec<Arc<EmoteCatalogEntry>>,
    ) {
        let uid = user_id.trim();
        if uid.is_empty() {
            return;
        }
        if let Ok(mut g) = self.inner.write() {
            if g.user_twitch_emotes.len() >= 16 && !g.user_twitch_emotes.contains_key(uid) {
                g.user_twitch_emotes.clear();
            }
            let interned: Vec<Arc<EmoteCatalogEntry>> = emotes
                .into_iter()
                .map(|e| g.intern_arc(EmoteProvider::Twitch, e))
                .collect();
            g.user_twitch_emotes.insert(uid.to_string(), interned);
            g.prune_intern_pool_if_needed(true);
        }
    }

    /// Returns the Twitch emote IDs and channel-scoped tokens currently unlocked/entitled for
    /// `user_id` on `channel_id`, combining Helix `/chat/emotes/user` and unlocked channel emotes.
    pub fn unlocked_twitch_emote_keys(
        &self,
        channel_id: &str,
        user_id: Option<&str>,
        broadcaster_id: Option<&str>,
    ) -> UnlockedTwitchEmoteKeys {
        let mut out = UnlockedTwitchEmoteKeys::default();
        let Some(uid) = user_id.map(str::trim).filter(|s| !s.is_empty()) else {
            return out;
        };
        let Ok(guard) = self.inner.read() else {
            return out;
        };
        let norm = Platform::Twitch.normalize_channel_id(channel_id);
        let chan = (!norm.is_empty())
            .then(|| guard.channels.get(&(Platform::Twitch, norm)))
            .flatten();
        let effective_bid = broadcaster_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| chan.and_then(|c| c.twitch_channel_owner_id.clone()));

        if let Some(user_emotes) = guard.user_twitch_emotes.get(uid) {
            for emote in user_emotes {
                if emote.locked {
                    continue;
                }
                out.unlocked_ids.insert(emote.id.clone());
                if emote.is_channel_points_emote() {
                    out.channel_points_ids.insert(emote.id.clone());
                }
                if effective_bid
                    .as_deref()
                    .is_some_and(|bid| emote.owner_id() == Some(bid))
                {
                    out.unlocked_tokens.insert(emote.name.clone());
                }
            }
        }

        if let Some(chan) = chan {
            for emote in &chan.twitch_channel {
                if emote.locked {
                    continue;
                }
                out.unlocked_ids.insert(emote.id.clone());
                out.unlocked_tokens.insert(emote.name.clone());
                if emote.is_channel_points_emote() {
                    out.channel_points_ids.insert(emote.id.clone());
                }
            }
        }

        out
    }

    /// Drops all channel-scoped emotes, compiled lookup maps, and FFZ room badges when a channel closes.
    pub fn remove_channel(&self, platform: Platform, channel_id: &str) {
        let key = (platform, platform.normalize_channel_id(channel_id));
        if let Ok(mut g) = self.inner.write() {
            g.channels.remove(&key);
            g.compiled_channels.remove(&key);
            g.prune_intern_pool_if_needed(true);
        }
    }

    pub fn set_ffz_room_badges(
        &self,
        platform: Platform,
        channel_id: &str,
        room_badges: FfzRoomBadges,
    ) {
        let key = (platform, platform.normalize_channel_id(channel_id));
        if let Ok(mut g) = self.inner.write() {
            g.channels.entry(key).or_default().ffz_room_badges = room_badges;
        }
    }

    /// Registers an author-scoped personal 7TV emote set. These emotes are ONLY applied to
    /// messages authored by `author_id` and never leak to other users.
    pub fn set_personal_emotes(
        &self,
        platform: Platform,
        author_id: &str,
        emotes: Vec<EmoteCatalogEntry>,
    ) {
        if author_id.is_empty() {
            return;
        }
        let key = (platform, author_id.to_string());
        if let Ok(mut g) = self.inner.write() {
            if emotes.is_empty() {
                g.personal_emotes.remove(&key);
                g.compiled_personal.remove(&key);
                g.personal_emotes_order.retain(|k| k != &key);
            } else {
                let normalized: Vec<Arc<EmoteCatalogEntry>> = emotes
                    .into_iter()
                    .map(|mut e| {
                        e.provider = Some(EmoteProvider::SevenTv);
                        e.source = Some(EmoteSource::Personal);
                        g.intern_arc(EmoteProvider::SevenTv, Arc::new(e))
                    })
                    .collect();
                let mut map: HashMap<Box<str>, Arc<EmoteCatalogEntry>> =
                    HashMap::with_capacity(normalized.len());
                for e in &normalized {
                    map.entry(e.name.as_str().into())
                        .or_insert_with(|| Arc::clone(e));
                }
                if !g.personal_emotes.contains_key(&key) {
                    while g.personal_emotes.len() >= MAX_PERSONAL_EMOTE_USERS {
                        let Some(oldest) = g.personal_emotes_order.pop_front() else {
                            break;
                        };
                        g.personal_emotes.remove(&oldest);
                        g.compiled_personal.remove(&oldest);
                    }
                    g.personal_emotes_order.push_back(key.clone());
                } else {
                    if let Some(pos) = g.personal_emotes_order.iter().position(|k| k == &key) {
                        g.personal_emotes_order.remove(pos);
                    }
                    g.personal_emotes_order.push_back(key.clone());
                }
                g.personal_emotes.insert(key.clone(), normalized);
                g.compiled_personal.insert(key, Arc::new(map));
            }
        }
    }

    pub fn set_user_cosmetics(
        &self,
        platform: Platform,
        user_id: &str,
        cosmetics: SevenTvUserCosmetics,
    ) {
        if user_id.is_empty() {
            return;
        }
        let paint = cosmetics.paint.clone().map(Arc::new);
        if let Ok(mut g) = self.inner.write() {
            g.user_cosmetics_seq = g.user_cosmetics_seq.wrapping_add(1);
            let seq = g.user_cosmetics_seq;
            let already_present = g
                .user_cosmetics
                .get(&platform)
                .is_some_and(|m| m.contains_key(user_id));
            if !already_present {
                while g.user_cosmetics_count >= MAX_USER_COSMETICS {
                    let mut oldest: Option<(u64, Platform, String)> = None;
                    for (&plat, map) in &g.user_cosmetics {
                        for (uid, stored) in map {
                            if oldest
                                .as_ref()
                                .is_none_or(|(best, _, _)| stored.last_used_seq < *best)
                            {
                                oldest = Some((stored.last_used_seq, plat, uid.clone()));
                            }
                        }
                    }
                    let Some((_, plat, uid)) = oldest else {
                        break;
                    };
                    if let Some(map) = g.user_cosmetics.get_mut(&plat)
                        && map.remove(&uid).is_some()
                    {
                        g.user_cosmetics_count = g.user_cosmetics_count.saturating_sub(1);
                    }
                }
                g.user_cosmetics_count += 1;
            }
            let entry = StoredUserCosmetics {
                cosmetics,
                paint,
                last_used_seq: seq,
            };
            let by_user = g.user_cosmetics.entry(platform).or_default();
            if let Some(slot) = by_user.get_mut(user_id) {
                *slot = entry;
            } else {
                by_user.insert(user_id.to_string(), entry);
            }
        }
    }

    pub fn set_user_provider_badges(
        &self,
        platform: Platform,
        user_id: &str,
        badges: Vec<ChatBadge>,
    ) {
        if user_id.is_empty() {
            return;
        }
        let key = (platform, user_id.to_string());
        if let Ok(mut g) = self.inner.write() {
            if !g.user_provider_badges.contains_key(&key) {
                while g.user_provider_badges.len() >= MAX_USER_PROVIDER_BADGES {
                    let Some(oldest) = g.user_provider_badges_order.pop_front() else {
                        break;
                    };
                    g.user_provider_badges.remove(&oldest);
                }
                g.user_provider_badges_order.push_back(key.clone());
            } else {
                if let Some(pos) = g.user_provider_badges_order.iter().position(|k| k == &key) {
                    g.user_provider_badges_order.remove(pos);
                }
                g.user_provider_badges_order.push_back(key.clone());
            }
            g.user_provider_badges.insert(key, badges);
        }
    }

    /// Zero-clone, zero-allocation lookup of a user's active 7TV paint as a shared `Arc`.
    pub fn get_user_paint_arc(
        &self,
        platform: Platform,
        user_id: &str,
    ) -> Option<Arc<CosmeticPaint>> {
        let guard = self.inner.read().ok()?;
        if !guard.preferences.paints {
            return None;
        }
        guard
            .user_cosmetics
            .get(&platform)?
            .get(user_id)?
            .paint
            .as_ref()
            .map(Arc::clone)
    }

    pub fn get_user_paint(&self, platform: Platform, user_id: &str) -> Option<CosmeticPaint> {
        let guard = self.inner.read().ok()?;
        if !guard.preferences.paints {
            return None;
        }
        guard
            .user_cosmetics
            .get(&platform)?
            .get(user_id)?
            .paint
            .as_deref()
            .cloned()
    }

    pub fn get_user_cosmetics(
        &self,
        platform: Platform,
        user_id: &str,
    ) -> Option<SevenTvUserCosmetics> {
        let guard = self.inner.read().ok()?;
        guard
            .user_cosmetics
            .get(&platform)?
            .get(user_id)
            .map(|stored| stored.cosmetics.clone())
    }

    fn get_or_compile_channel_map(
        &self,
        chan_key: &(Platform, String),
    ) -> Option<CompiledEmoteMap> {
        // Fast path: read lock hit!
        if let Ok(guard) = self.inner.read()
            && let Some((rev, map)) = guard.compiled_channels.get(chan_key)
            && *rev == guard.global_revision
        {
            return Some(Arc::clone(map));
        }

        // Slow path: compile once per channel/global change and cache.
        let mut guard = self.inner.write().ok()?;
        if let Some((rev, map)) = guard.compiled_channels.get(chan_key)
            && *rev == guard.global_revision
        {
            return Some(Arc::clone(map));
        }
        let compiled = guard.compile_channel_map(chan_key);
        let rev = guard.global_revision;
        guard
            .compiled_channels
            .insert(chan_key.clone(), (rev, Arc::clone(&compiled)));
        Some(compiled)
    }

    /// Merges the active emote catalog for `(platform, channel_id)` (plus optional author-scoped
    /// personal emotes) honoring `EmotePreferences` provider precedence and channel > global priority.
    pub fn merged_catalog(
        &self,
        platform: Platform,
        channel_id: &str,
        author_id: Option<&str>,
    ) -> Vec<EmoteCatalogEntry> {
        let Ok(guard) = self.inner.read() else {
            return Vec::new();
        };
        merged_catalog_inner(&guard, platform, channel_id, author_id)
    }

    /// Enriches a `NormalizedChatMessage` in O(words) using pre-compiled per-channel lookup maps
    /// (zero catalog cloning per message):
    /// - Provider emotes respecting precedence (`['twitch', 'seventv', 'bttv', 'ffz']`),
    ///   channel > global priority, author-scoped personal 7TV emotes, and zero-width flags.
    /// - Badges: platform badges (with FFZ room Mod/VIP artwork overrides if present) +
    ///   7TV active badge + BTTV/FFZ user badges + enabled community badges.
    pub fn enrich_message(&self, message: &NormalizedChatMessage) -> NormalizedChatMessage {
        let chan_key = (
            message.platform,
            message.platform.normalize_channel_id(&message.channel_id),
        );
        let Some(channel_map) = self.get_or_compile_channel_map(&chan_key) else {
            return message.clone();
        };
        let Ok(guard) = self.inner.read() else {
            return message.clone();
        };
        let global_map = Arc::clone(&guard.compiled_globals);
        let prefs = &guard.preferences;
        let personal_map = if prefs.personal
            && !message.author.id.is_empty()
            && prefs
                .enabled
                .get(&EmoteProvider::SevenTv)
                .copied()
                .unwrap_or(true)
        {
            guard
                .compiled_personal
                .get(&(message.platform, message.author.id.clone()))
                .map(Arc::clone)
        } else {
            None
        };

        let precedence_rank = |provider: EmoteProvider| -> usize {
            prefs
                .precedence
                .iter()
                .position(|&p| p == provider)
                .unwrap_or(usize::MAX)
        };
        let stv_rank = precedence_rank(EmoteProvider::SevenTv);

        let lookup_word = |word: &str| -> Option<&Arc<EmoteCatalogEntry>> {
            let chan_hit = channel_map.get(word);
            let glob_hit = global_map.get(word);
            let base = match (chan_hit, glob_hit) {
                (Some(c), Some(g)) => {
                    let c_rank =
                        precedence_rank(infer_emote_provider(c.provider, c.source, &c.image_url));
                    let g_rank =
                        precedence_rank(infer_emote_provider(g.provider, g.source, &g.image_url));
                    if c_rank <= g_rank { Some(c) } else { Some(g) }
                }
                (Some(c), None) => Some(c),
                (None, Some(g)) => Some(g),
                (None, None) => None,
            };
            if let Some(ref pmap) = personal_map
                && let Some(personal_entry) = pmap.get(word)
            {
                match base {
                    None => return Some(personal_entry),
                    Some(b) => {
                        let b_provider = infer_emote_provider(b.provider, b.source, &b.image_url);
                        if stv_rank <= precedence_rank(b_provider) {
                            return Some(personal_entry);
                        }
                        return Some(b);
                    }
                }
            }
            base
        };

        // 1. Filter/re-validate existing (typically native Twitch/Kick) emotes against precedence.
        let mut retained: Vec<EmoteOccurrence> = Vec::with_capacity(message.emotes.len());
        let mut occupied: Vec<EmoteSpan> = Vec::new();
        if !message.emotes.is_empty() {
            let char_offsets: Vec<usize> = message.text.char_indices().map(|(b, _)| b).collect();
            let total_chars = char_offsets.len();
            let slice_chars = |start: usize, end: usize| -> Option<&str> {
                if start > end || end >= total_chars {
                    return None;
                }
                let b_start = char_offsets[start];
                let b_end = if end + 1 >= total_chars {
                    message.text.len()
                } else {
                    char_offsets[end + 1]
                };
                Some(&message.text[b_start..b_end])
            };

            for existing in &message.emotes {
                let provider =
                    infer_emote_provider(existing.provider, existing.source, &existing.image_url);
                if !prefs.enabled.get(&provider).copied().unwrap_or(true) {
                    continue;
                }
                if existing.source == Some(EmoteSource::Personal) && !prefs.personal {
                    continue;
                }
                let kept_positions: Vec<EmoteSpan> = existing
                    .positions
                    .iter()
                    .copied()
                    .filter(|pos| {
                        let Some(word) = slice_chars(pos.start, pos.end) else {
                            return false;
                        };
                        match lookup_word(word) {
                            Some(winner) => {
                                let winner_provider = infer_emote_provider(
                                    winner.provider,
                                    winner.source,
                                    &winner.image_url,
                                );
                                precedence_rank(provider) <= precedence_rank(winner_provider)
                            }
                            None => true,
                        }
                    })
                    .collect();
                if kept_positions.is_empty() {
                    continue;
                }
                occupied.extend(kept_positions.iter().copied());
                let mut updated = existing.clone();
                updated.positions = kept_positions;
                updated.provider = Some(provider);
                updated.zero_width = Some(prefs.zero_width && existing.zero_width.unwrap_or(false));
                retained.push(updated);
            }
        }

        // 2. Single-pass scan of whitespace-delimited tokens for third-party / personal emotes.
        if !channel_map.is_empty() || !global_map.is_empty() || personal_map.is_some() {
            let mut added_by_key: HashMap<(EmoteProvider, &str, &str), usize> = HashMap::new();
            let mut additions: Vec<EmoteOccurrence> = Vec::new();

            let mut in_word = false;
            let mut word_start_byte = 0usize;
            let mut word_start_char = 0usize;
            let mut char_idx = 0usize;

            for (byte_idx, ch) in message.text.char_indices() {
                if ch.is_whitespace() {
                    if in_word {
                        let word = &message.text[word_start_byte..byte_idx];
                        let start = word_start_char;
                        let end = char_idx - 1;
                        if let Some(entry) = lookup_word(word)
                            && !occupied.iter().any(|p| start <= p.end && end >= p.start)
                        {
                            let provider = infer_emote_provider(
                                entry.provider,
                                entry.source,
                                &entry.image_url,
                            );
                            let span = EmoteSpan { start, end };
                            occupied.push(span);
                            let key = (provider, entry.id.as_str(), entry.name.as_str());
                            if let Some(&idx) = added_by_key.get(&key) {
                                additions[idx].positions.push(span);
                            } else {
                                added_by_key.insert(key, additions.len());
                                additions.push(EmoteOccurrence {
                                    id: entry.id.clone(),
                                    name: entry.name.clone(),
                                    image_url: entry.image_url.clone(),
                                    scale_urls: entry.scale_urls.clone(),
                                    positions: vec![span],
                                    aspect_ratio: entry.aspect_ratio,
                                    source: entry.source,
                                    provider: Some(provider),
                                    animated: Some(entry.animated),
                                    zero_width: Some(prefs.zero_width && entry.zero_width),
                                    modifier: Some(false),
                                });
                            }
                        }
                        in_word = false;
                    }
                } else if !in_word {
                    in_word = true;
                    word_start_byte = byte_idx;
                    word_start_char = char_idx;
                }
                char_idx += 1;
            }

            if in_word {
                let word = &message.text[word_start_byte..];
                let start = word_start_char;
                let end = char_idx - 1;
                if let Some(entry) = lookup_word(word)
                    && !occupied.iter().any(|p| start <= p.end && end >= p.start)
                {
                    let provider =
                        infer_emote_provider(entry.provider, entry.source, &entry.image_url);
                    let span = EmoteSpan { start, end };
                    let key = (provider, entry.id.as_str(), entry.name.as_str());
                    if let Some(&idx) = added_by_key.get(&key) {
                        additions[idx].positions.push(span);
                    } else {
                        additions.push(EmoteOccurrence {
                            id: entry.id.clone(),
                            name: entry.name.clone(),
                            image_url: entry.image_url.clone(),
                            scale_urls: entry.scale_urls.clone(),
                            positions: vec![span],
                            aspect_ratio: entry.aspect_ratio,
                            source: entry.source,
                            provider: Some(provider),
                            animated: Some(entry.animated),
                            zero_width: Some(prefs.zero_width && entry.zero_width),
                            modifier: Some(false),
                        });
                    }
                }
            }

            retained.extend(additions);
        }

        // 3. Enrich badges: platform badges + FFZ custom room Mod/VIP + 7TV + BTTV/FFZ + community.
        let mut badges = message.author.badges.clone();
        if prefs.badges {
            if let Some(chan_state) = guard.channels.get(&chan_key) {
                for b in &mut badges {
                    if b.badge_type == "moderator"
                        && let Some(ffz_mod) = &chan_state.ffz_room_badges.moderator
                    {
                        b.image_url = ffz_mod.image_url.clone();
                    } else if b.badge_type == "vip"
                        && let Some(ffz_vip) = &chan_state.ffz_room_badges.vip
                    {
                        b.image_url = ffz_vip.image_url.clone();
                    }
                }
                if let Some(room_user_badges) =
                    chan_state.ffz_room_badges.users.get(&message.author.id)
                {
                    append_unique_badges(&mut badges, room_user_badges);
                }
            }

            if !message.author.id.is_empty() {
                if let Some(stored) = guard
                    .user_cosmetics
                    .get(&message.platform)
                    .and_then(|m| m.get(message.author.id.as_str()))
                {
                    append_unique_badges(&mut badges, &stored.cosmetics.badges);
                }
                let user_key = (message.platform, message.author.id.clone());
                if let Some(extra) = guard.user_provider_badges.get(&user_key) {
                    for b in extra {
                        if is_badge_allowed_by_prefs(b, prefs)
                            && !badges.iter().any(|existing| existing.id == b.id)
                        {
                            badges.push(b.clone());
                        }
                    }
                }
            }
        }

        let mut enriched = message.clone();
        enriched.emotes = retained;
        enriched.author.badges = badges;
        enriched
    }

    /// Builds grouped `EmotePicker` sections:
    /// `Favorites` [if non-empty], current channel's Twitch emotes titled by its username [if any],
    /// the user's own channel & subscribed Twitch channels (each titled by username),
    /// a dedicated `ChannelPoints` tab organized by channel [if any], `Global`, `7TV`, `FFZ`, `BTTV`
    /// with live case-insensitive search filtering (prefix matches ranked before substring matches).
    pub fn picker_sections(
        &self,
        platform: Platform,
        channel_id: &str,
        author_id: Option<&str>,
        query: &str,
    ) -> Vec<EmotePickerSection> {
        let Ok(guard) = self.inner.read() else {
            return Vec::new();
        };
        let prefs = &guard.preferences;
        let q = query.trim().to_ascii_lowercase();
        let raw_channel_name = channel_id.trim().trim_start_matches('#');
        let has_watched_channel = !raw_channel_name.is_empty();
        let norm_channel = platform.normalize_channel_id(channel_id);
        let chan_key = (platform, norm_channel.clone());
        let chan = guard.channels.get(&chan_key);

        let filter_and_sort = |items: Vec<EmoteCatalogEntry>| -> Vec<EmoteCatalogEntry> {
            let mut deduped = Vec::new();
            let mut seen = HashSet::new();
            for item in items {
                let key = format!("{}:{}", item.id, item.name);
                if !seen.insert(key) {
                    continue;
                }
                if !q.is_empty() && !item.name.to_ascii_lowercase().contains(&q) {
                    continue;
                }
                deduped.push(item);
            }
            if !q.is_empty() {
                deduped.sort_by(|a, b| {
                    let a_low = a.name.to_ascii_lowercase();
                    let b_low = b.name.to_ascii_lowercase();
                    let a_exact = a_low == q;
                    let b_exact = b_low == q;
                    let a_pref = a_low.starts_with(&q);
                    let b_pref = b_low.starts_with(&q);
                    b_exact
                        .cmp(&a_exact)
                        .then_with(|| b_pref.cmp(&a_pref))
                        .then_with(|| a_low.cmp(&b_low))
                });
            }
            deduped
        };

        let mut sections = Vec::new();

        // 1. Favorites (only if non-empty)
        let favorites = filter_and_sort(prefs.favorites.clone());
        if !favorites.is_empty() {
            sections.push(EmotePickerSection {
                id: "favorites".to_string(),
                kind: EmotePickerSectionKind::Favorites,
                title: "Favorites".to_string(),
                owner_id: None,
                owner_avatar_url: None,
                emotes: favorites,
                sub_groups: Vec::new(),
            });
        }

        let twitch_enabled = prefs
            .enabled
            .get(&EmoteProvider::Twitch)
            .copied()
            .unwrap_or(true);

        let current_owner_id: Option<String> = chan.and_then(|c| {
            c.twitch_channel_owner_id.clone().or_else(|| {
                c.twitch_channel
                    .iter()
                    .find_map(|e| e.owner_id().map(str::to_string))
            })
        });
        let current_channel_title: String = chan
            .and_then(|c| {
                c.twitch_channel_display_name.clone().or_else(|| {
                    c.twitch_channel
                        .iter()
                        .find_map(|e| e.owner_name().map(str::to_string))
                })
            })
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| raw_channel_name.to_string());
        let current_channel_avatar: Option<String> = chan.and_then(|c| {
            c.twitch_channel_avatar_url.clone().or_else(|| {
                c.twitch_channel
                    .iter()
                    .find_map(|e| e.owner_avatar_url().map(str::to_string))
            })
        });

        // 2. Current watched channel Twitch emotes (titled with channel username, if any)
        let mut emitted_current_channel = false;
        if twitch_enabled && has_watched_channel {
            let ch_emotes = chan
                .map(|c| filter_and_sort(c.twitch_channel.iter().map(|e| (**e).clone()).collect()))
                .unwrap_or_default();
            if !ch_emotes.is_empty() {
                let sub_groups = build_channel_sub_groups(&ch_emotes);
                sections.push(EmotePickerSection {
                    id: "channel".to_string(),
                    kind: EmotePickerSectionKind::Channel,
                    title: current_channel_title.clone(),
                    owner_id: current_owner_id.clone(),
                    owner_avatar_url: current_channel_avatar.clone(),
                    emotes: ch_emotes,
                    sub_groups,
                });
                emitted_current_channel = true;
            }
        }

        // 3. User's own Twitch channel, subscribed channels, and dedicated Channel Points tab
        let mut extra_twitch_globals: Vec<EmoteCatalogEntry> = Vec::new();
        if twitch_enabled && platform == Platform::Twitch {
            let mut owned_channels: HashMap<String, OwnedChannelBucket> = HashMap::new();
            let mut cp_by_channel: HashMap<String, (String, Vec<EmoteCatalogEntry>)> =
                HashMap::new();

            if let Some(uid) = author_id.filter(|s| !s.is_empty())
                && let Some(user_emotes) = guard.user_twitch_emotes.get(uid)
            {
                for arc_emote in user_emotes {
                    let emote = (**arc_emote).clone();
                    if !emote.locked && emote.is_channel_points_emote() {
                        let key = emote
                            .owner_id()
                            .map(str::to_string)
                            .or_else(|| emote.owner_name().map(str::to_ascii_lowercase))
                            .unwrap_or_else(|| {
                                if !norm_channel.is_empty() {
                                    norm_channel.clone()
                                } else {
                                    "channel_points".to_string()
                                }
                            });
                        let label = emote
                            .owner_name()
                            .or_else(|| emote.owner_id())
                            .filter(|s| !s.trim().is_empty())
                            .map(str::to_string)
                            .unwrap_or_else(|| {
                                if !current_channel_title.is_empty() {
                                    current_channel_title.clone()
                                } else {
                                    "Channel Points".to_string()
                                }
                            });
                        cp_by_channel
                            .entry(key)
                            .or_insert_with(|| (label, Vec::new()))
                            .1
                            .push(emote);
                        continue;
                    }

                    if is_twitch_platform_or_event_emote_type(emote.twitch_emote_type.as_deref())
                        || emote.owner_id().is_none()
                    {
                        extra_twitch_globals.push(emote);
                        continue;
                    }

                    let Some(oid) = emote.owner_id().map(str::to_string) else {
                        continue;
                    };
                    let matches_current_channel =
                        current_owner_id.as_deref().is_some_and(|cur| cur == oid)
                            || (current_owner_id.is_none()
                                && has_watched_channel
                                && emote
                                    .owner_name()
                                    .is_some_and(|n| n.eq_ignore_ascii_case(&norm_channel)));

                    // Follower emotes from other channels cannot be used outside their channel.
                    if emote
                        .twitch_emote_type
                        .as_deref()
                        .is_some_and(|t| t.eq_ignore_ascii_case("follower"))
                        && !matches_current_channel
                    {
                        continue;
                    }

                    if emitted_current_channel && matches_current_channel {
                        continue;
                    }

                    let owner_name = emote.owner_name().map(str::to_string);
                    let owner_avatar_url = emote.owner_avatar_url().map(str::to_string);
                    let entry = owned_channels
                        .entry(oid)
                        .or_insert_with(|| OwnedChannelBucket {
                            owner_name: owner_name.clone(),
                            owner_avatar_url: owner_avatar_url.clone(),
                            emotes: Vec::new(),
                        });
                    if entry.owner_name.is_none() && owner_name.is_some() {
                        entry.owner_name = owner_name;
                    }
                    if entry.owner_avatar_url.is_none() && owner_avatar_url.is_some() {
                        entry.owner_avatar_url = owner_avatar_url;
                    }
                    entry.emotes.push(emote);
                }
            }

            // Also include any unlocked channel-points emotes present on the current channel.
            if has_watched_channel && let Some(c) = chan {
                let current_cp_key = current_owner_id
                    .clone()
                    .unwrap_or_else(|| norm_channel.clone());
                let current_cp_label = if !current_channel_title.is_empty() {
                    current_channel_title.clone()
                } else {
                    norm_channel.clone()
                };
                for arc_emote in &c.twitch_channel {
                    if !arc_emote.locked && arc_emote.is_channel_points_emote() {
                        cp_by_channel
                            .entry(current_cp_key.clone())
                            .or_insert_with(|| (current_cp_label.clone(), Vec::new()))
                            .1
                            .push((**arc_emote).clone());
                    }
                }
            }

            // Emit own channel tab first, then subscribed channel tabs sorted alphabetically.
            let mut sorted_channels: Vec<(String, OwnedChannelBucket)> =
                owned_channels.into_iter().collect();
            sorted_channels.sort_by(|a, b| {
                let a_own = author_id.is_some_and(|uid| uid == a.0);
                let b_own = author_id.is_some_and(|uid| uid == b.0);
                let a_label =
                    a.1.owner_name
                        .as_deref()
                        .unwrap_or(&a.0)
                        .to_ascii_lowercase();
                let b_label =
                    b.1.owner_name
                        .as_deref()
                        .unwrap_or(&b.0)
                        .to_ascii_lowercase();
                b_own
                    .cmp(&a_own)
                    .then_with(|| a_label.cmp(&b_label))
                    .then_with(|| a.0.cmp(&b.0))
            });

            for (oid, bucket) in sorted_channels {
                let filtered = filter_and_sort(bucket.emotes);
                if filtered.is_empty() {
                    continue;
                }
                let sub_groups = if filtered.iter().any(|e| e.tier.is_some()) {
                    build_channel_sub_groups(&filtered)
                } else {
                    Vec::new()
                };
                let title = bucket
                    .owner_name
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| oid.clone());
                sections.push(EmotePickerSection {
                    id: format!("twitch_channel:{oid}"),
                    kind: EmotePickerSectionKind::SubscribedChannel,
                    title,
                    owner_id: Some(oid),
                    owner_avatar_url: bucket.owner_avatar_url,
                    emotes: filtered,
                    sub_groups,
                });
            }

            // Emit dedicated Channel Points tab organized by channel.
            let mut sorted_cp: Vec<(String, String, Vec<EmoteCatalogEntry>)> = cp_by_channel
                .into_iter()
                .map(|(key, (label, emotes))| (key, label, emotes))
                .collect();
            sorted_cp.sort_by(|a, b| {
                let a_cur = current_owner_id.as_deref() == Some(a.0.as_str())
                    || a.0.eq_ignore_ascii_case(&norm_channel)
                    || a.1.eq_ignore_ascii_case(&norm_channel);
                let b_cur = current_owner_id.as_deref() == Some(b.0.as_str())
                    || b.0.eq_ignore_ascii_case(&norm_channel)
                    || b.1.eq_ignore_ascii_case(&norm_channel);
                b_cur
                    .cmp(&a_cur)
                    .then_with(|| a.1.to_ascii_lowercase().cmp(&b.1.to_ascii_lowercase()))
                    .then_with(|| a.0.cmp(&b.0))
            });

            let mut cp_sub_groups = Vec::new();
            let mut cp_all_emotes = Vec::new();
            for (_key, label, raw_emotes) in sorted_cp {
                let filtered = filter_and_sort(raw_emotes);
                if filtered.is_empty() {
                    continue;
                }
                cp_all_emotes.extend(filtered.iter().cloned());
                cp_sub_groups.push(EmotePickerSubGroup {
                    label,
                    emotes: filtered,
                });
            }
            if !cp_all_emotes.is_empty() {
                sections.push(EmotePickerSection {
                    id: "channel_points".to_string(),
                    kind: EmotePickerSectionKind::ChannelPoints,
                    title: "Channel Points".to_string(),
                    owner_id: None,
                    owner_avatar_url: None,
                    emotes: cp_all_emotes,
                    sub_groups: cp_sub_groups,
                });
            }
        }

        // 4. Global (always included when Twitch is enabled)
        if twitch_enabled {
            let mut combined_globals: Vec<EmoteCatalogEntry> =
                guard.global_twitch.iter().map(|e| (**e).clone()).collect();
            combined_globals.extend(extra_twitch_globals);
            let global_twitch = filter_and_sort(combined_globals);
            sections.push(EmotePickerSection {
                id: "global".to_string(),
                kind: EmotePickerSectionKind::Global,
                title: "Global".to_string(),
                owner_id: None,
                owner_avatar_url: None,
                emotes: global_twitch,
                sub_groups: Vec::new(),
            });
        }

        // 5. 7TV (personal + channel + global; always included when enabled)
        if prefs
            .enabled
            .get(&EmoteProvider::SevenTv)
            .copied()
            .unwrap_or(true)
        {
            let mut items = Vec::new();
            if prefs.personal
                && let Some(aid) = author_id
                && let Some(personal) = guard.personal_emotes.get(&(platform, aid.to_string()))
            {
                items.extend(personal.iter().map(|e| (**e).clone()));
            }
            if let Some(c) = chan {
                items.extend(c.seventv_channel.iter().map(|e| (**e).clone()));
            }
            items.extend(guard.global_seventv.iter().map(|e| (**e).clone()));
            let filtered = filter_and_sort(items);
            sections.push(EmotePickerSection {
                id: "seventv".to_string(),
                kind: EmotePickerSectionKind::SevenTv,
                title: "7TV".to_string(),
                owner_id: None,
                owner_avatar_url: None,
                emotes: filtered,
                sub_groups: Vec::new(),
            });
        }

        // 6. FFZ (channel + global; always included when enabled — exact GPUIX order before BTTV)
        if prefs
            .enabled
            .get(&EmoteProvider::Ffz)
            .copied()
            .unwrap_or(true)
        {
            let mut items = Vec::new();
            if let Some(c) = chan {
                items.extend(c.ffz_channel.iter().map(|e| (**e).clone()));
            }
            items.extend(guard.global_ffz.iter().map(|e| (**e).clone()));
            let filtered = filter_and_sort(items);
            sections.push(EmotePickerSection {
                id: "ffz".to_string(),
                kind: EmotePickerSectionKind::Ffz,
                title: "FFZ".to_string(),
                owner_id: None,
                owner_avatar_url: None,
                emotes: filtered,
                sub_groups: Vec::new(),
            });
        }

        // 7. BTTV (channel + global; always included when enabled)
        if prefs
            .enabled
            .get(&EmoteProvider::Bttv)
            .copied()
            .unwrap_or(true)
        {
            let mut items = Vec::new();
            if let Some(c) = chan {
                items.extend(c.bttv_channel.iter().map(|e| (**e).clone()));
            }
            items.extend(guard.global_bttv.iter().map(|e| (**e).clone()));
            let filtered = filter_and_sort(items);
            sections.push(EmotePickerSection {
                id: "bttv".to_string(),
                kind: EmotePickerSectionKind::Bttv,
                title: "BTTV".to_string(),
                owner_id: None,
                owner_avatar_url: None,
                emotes: filtered,
                sub_groups: Vec::new(),
            });
        }

        sections
    }
}

struct OwnedChannelBucket {
    owner_name: Option<String>,
    owner_avatar_url: Option<String>,
    emotes: Vec<EmoteCatalogEntry>,
}

fn is_channel_points_emote(entry: &EmoteCatalogEntry) -> bool {
    entry.is_channel_points_emote()
}

fn build_channel_sub_groups(entries: &[EmoteCatalogEntry]) -> Vec<EmotePickerSubGroup> {
    let mut channel_points = Vec::new();
    let mut no_tier = Vec::new();
    let mut tier1 = Vec::new();
    let mut tier2 = Vec::new();
    let mut tier3 = Vec::new();

    for entry in entries {
        if !entry.locked && is_channel_points_emote(entry) {
            channel_points.push(entry.clone());
            continue;
        }
        match entry.tier {
            Some(1) => tier1.push(entry.clone()),
            Some(2) => tier2.push(entry.clone()),
            Some(3) => tier3.push(entry.clone()),
            _ => no_tier.push(entry.clone()),
        }
    }

    let mut groups = Vec::new();
    if !channel_points.is_empty() {
        groups.push(EmotePickerSubGroup {
            label: "CHANNEL POINTS".to_string(),
            emotes: channel_points,
        });
    }
    if !no_tier.is_empty() {
        groups.push(EmotePickerSubGroup {
            label: "NO TIER".to_string(),
            emotes: no_tier,
        });
    }
    if !tier1.is_empty() {
        groups.push(EmotePickerSubGroup {
            label: "TIER 1".to_string(),
            emotes: tier1,
        });
    }
    if !tier2.is_empty() {
        groups.push(EmotePickerSubGroup {
            label: "TIER 2".to_string(),
            emotes: tier2,
        });
    }
    if !tier3.is_empty() {
        groups.push(EmotePickerSubGroup {
            label: "TIER 3".to_string(),
            emotes: tier3,
        });
    }
    groups
}

fn merged_catalog_inner(
    guard: &RegistryInner,
    platform: Platform,
    channel_id: &str,
    author_id: Option<&str>,
) -> Vec<EmoteCatalogEntry> {
    let prefs = &guard.preferences;
    let chan_key = (platform, platform.normalize_channel_id(channel_id));
    let chan = guard.channels.get(&chan_key);
    let mut by_alias: HashMap<String, EmoteCatalogEntry> = HashMap::new();
    let mut order: Vec<String> = Vec::new();

    for &provider in &prefs.precedence {
        if !prefs.enabled.get(&provider).copied().unwrap_or(true) {
            continue;
        }
        // Within a single provider: channel / personal beat global.
        let mut provider_entries: Vec<Arc<EmoteCatalogEntry>> = Vec::new();
        match provider {
            EmoteProvider::Twitch => {
                if let Some(c) = chan {
                    provider_entries.extend(c.twitch_channel.iter().cloned());
                }
                if platform == Platform::Twitch
                    && let Some(uid) = author_id.filter(|s| !s.is_empty())
                    && let Some(user_emotes) = guard.user_twitch_emotes.get(uid)
                {
                    let current_owner_id = chan.and_then(|c| {
                        c.twitch_channel_owner_id
                            .as_deref()
                            .or_else(|| c.twitch_channel.iter().find_map(|e| e.owner_id()))
                    });
                    for e in user_emotes {
                        let is_other_follower = e
                            .twitch_emote_type
                            .as_deref()
                            .is_some_and(|t| t.eq_ignore_ascii_case("follower"))
                            && e.owner_id() != current_owner_id;
                        if !is_other_follower {
                            provider_entries.push(Arc::clone(e));
                        }
                    }
                }
                provider_entries.extend(guard.global_twitch.iter().cloned());
            }
            EmoteProvider::SevenTv => {
                if prefs.personal
                    && let Some(aid) = author_id
                    && let Some(personal) = guard.personal_emotes.get(&(platform, aid.to_string()))
                {
                    provider_entries.extend(personal.iter().cloned());
                }
                if let Some(c) = chan {
                    provider_entries.extend(c.seventv_channel.iter().cloned());
                }
                provider_entries.extend(guard.global_seventv.iter().cloned());
            }
            EmoteProvider::Bttv => {
                if let Some(c) = chan {
                    provider_entries.extend(c.bttv_channel.iter().cloned());
                }
                provider_entries.extend(guard.global_bttv.iter().cloned());
            }
            EmoteProvider::Ffz => {
                if let Some(c) = chan {
                    provider_entries.extend(c.ffz_channel.iter().cloned());
                }
                provider_entries.extend(guard.global_ffz.iter().cloned());
            }
        }

        // Ensure channel/personal precede global even if caller mixed sources.
        provider_entries.sort_by_key(|e| u8::from(e.source == Some(EmoteSource::Global)));

        for arc_entry in provider_entries {
            if arc_entry.source == Some(EmoteSource::Personal) && !prefs.personal {
                continue;
            }
            if by_alias.contains_key(&arc_entry.name) {
                continue;
            }
            let mut entry = (*arc_entry).clone();
            entry.provider = Some(provider);
            entry.zero_width = prefs.zero_width && entry.zero_width;
            order.push(entry.name.clone());
            by_alias.insert(entry.name.clone(), entry);
        }
    }

    order
        .into_iter()
        .filter_map(|alias| by_alias.remove(&alias))
        .collect()
}

pub fn infer_emote_provider(
    provider: Option<EmoteProvider>,
    source: Option<EmoteSource>,
    image_url: &str,
) -> EmoteProvider {
    if let Some(p) = provider {
        return p;
    }
    if matches!(source, Some(EmoteSource::SevenTv | EmoteSource::Personal))
        || image_url.contains("7tv.")
        || image_url.contains("/proxy/7tv/")
    {
        return EmoteProvider::SevenTv;
    }
    if source == Some(EmoteSource::Bttv) || image_url.contains("betterttv.") {
        return EmoteProvider::Bttv;
    }
    if source == Some(EmoteSource::Ffz) || image_url.contains("frankerfacez.") {
        return EmoteProvider::Ffz;
    }
    EmoteProvider::Twitch
}

fn append_unique_badges(target: &mut Vec<ChatBadge>, incoming: &[ChatBadge]) {
    for badge in incoming {
        if !target.iter().any(|existing| existing.id == badge.id) {
            target.push(badge.clone());
        }
    }
}

fn is_badge_allowed_by_prefs(badge: &ChatBadge, prefs: &EmotePreferences) -> bool {
    match badge.badge_type.as_str() {
        "ffzap" => prefs.community_badges.ffzap,
        "dankchat" => prefs.community_badges.dankchat,
        "chatsen" => prefs.community_badges.chatsen,
        "homies" => prefs.community_badges.homies,
        "twir" => prefs.community_badges.twir,
        _ => true,
    }
}
