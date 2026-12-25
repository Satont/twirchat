use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

use crate::cosmetics::paint::CosmeticPaint;
use crate::cosmetics::providers::FfzRoomBadges;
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
    pub kind: EmotePickerSectionKind,
    pub title: String,
    pub emotes: Vec<EmoteCatalogEntry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sub_groups: Vec<EmotePickerSubGroup>,
}

type CompiledEmoteMap = Arc<HashMap<Box<str>, Arc<EmoteCatalogEntry>>>;

#[derive(Debug, Clone, Default)]
struct ChannelCatalogState {
    twitch_channel: Vec<Arc<EmoteCatalogEntry>>,
    seventv_channel: Vec<Arc<EmoteCatalogEntry>>,
    bttv_channel: Vec<Arc<EmoteCatalogEntry>>,
    ffz_channel: Vec<Arc<EmoteCatalogEntry>>,
    ffz_room_badges: FfzRoomBadges,
}

#[derive(Debug, Clone, Default)]
struct RegistryInner {
    preferences: EmotePreferences,
    global_revision: u64,
    global_twitch: Vec<Arc<EmoteCatalogEntry>>,
    global_seventv: Vec<Arc<EmoteCatalogEntry>>,
    global_bttv: Vec<Arc<EmoteCatalogEntry>>,
    global_ffz: Vec<Arc<EmoteCatalogEntry>>,
    channels: HashMap<(Platform, String), ChannelCatalogState>,
    /// Pre-compiled lookup tables keyed by `(platform, norm_channel_id)` -> `(global_revision, map)`.
    compiled_channels: HashMap<(Platform, String), (u64, CompiledEmoteMap)>,
    /// Author-scoped personal 7TV emote sets keyed by `(platform, user_id)`.
    personal_emotes: HashMap<(Platform, String), Vec<Arc<EmoteCatalogEntry>>>,
    /// Pre-compiled personal lookup maps keyed by `(platform, user_id)`.
    compiled_personal: HashMap<(Platform, String), CompiledEmoteMap>,
    /// Cached 7TV user cosmetics (active badge, paint, inventory badges).
    user_cosmetics: HashMap<(Platform, String), SevenTvUserCosmetics>,
    /// Cached non-7TV provider & community badges keyed by `(platform, user_id)`.
    user_provider_badges: HashMap<(Platform, String), Vec<ChatBadge>>,
}

impl RegistryInner {
    fn bump_global(&mut self) {
        self.global_revision = self.global_revision.wrapping_add(1);
        self.compiled_channels.clear();
    }

    fn compile_channel_map(&self, chan_key: &(Platform, String)) -> CompiledEmoteMap {
        let prefs = &self.preferences;
        let chan = self.channels.get(chan_key);
        let mut map: HashMap<Box<str>, Arc<EmoteCatalogEntry>> = HashMap::new();

        for &provider in &prefs.precedence {
            if !prefs.enabled.get(&provider).copied().unwrap_or(true) {
                continue;
            }
            // Within a single provider: channel emotes beat global emotes.
            let channel_slice: &[Arc<EmoteCatalogEntry>] = match (provider, chan) {
                (EmoteProvider::Twitch, Some(c)) => &c.twitch_channel,
                (EmoteProvider::SevenTv, Some(c)) => &c.seventv_channel,
                (EmoteProvider::Bttv, Some(c)) => &c.bttv_channel,
                (EmoteProvider::Ffz, Some(c)) => &c.ffz_channel,
                _ => &[],
            };
            let global_slice: &[Arc<EmoteCatalogEntry>] = match provider {
                EmoteProvider::Twitch => &self.global_twitch,
                EmoteProvider::SevenTv => &self.global_seventv,
                EmoteProvider::Bttv => &self.global_bttv,
                EmoteProvider::Ffz => &self.global_ffz,
            };

            // Pass 1: non-global entries in channel_slice, then global entries in channel_slice
            for entry in channel_slice
                .iter()
                .filter(|e| e.source != Some(EmoteSource::Global))
                .chain(
                    channel_slice
                        .iter()
                        .filter(|e| e.source == Some(EmoteSource::Global)),
                )
                .chain(global_slice.iter())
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
            match provider {
                EmoteProvider::Twitch => g.global_twitch = emotes,
                EmoteProvider::SevenTv => g.global_seventv = emotes,
                EmoteProvider::Bttv => g.global_bttv = emotes,
                EmoteProvider::Ffz => g.global_ffz = emotes,
            }
            g.bump_global();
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
            let entry = g.channels.entry(key.clone()).or_default();
            match provider {
                EmoteProvider::Twitch => entry.twitch_channel = emotes,
                EmoteProvider::SevenTv => entry.seventv_channel = emotes,
                EmoteProvider::Bttv => entry.bttv_channel = emotes,
                EmoteProvider::Ffz => entry.ffz_channel = emotes,
            }
            g.compiled_channels.remove(&key);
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
            } else {
                let normalized: Vec<Arc<EmoteCatalogEntry>> = emotes
                    .into_iter()
                    .map(|mut e| {
                        e.provider = Some(EmoteProvider::SevenTv);
                        e.source = Some(EmoteSource::Personal);
                        Arc::new(e)
                    })
                    .collect();
                let mut map: HashMap<Box<str>, Arc<EmoteCatalogEntry>> =
                    HashMap::with_capacity(normalized.len());
                for e in &normalized {
                    map.entry(e.name.as_str().into())
                        .or_insert_with(|| Arc::clone(e));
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
        if let Ok(mut g) = self.inner.write() {
            g.user_cosmetics
                .insert((platform, user_id.to_string()), cosmetics);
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
        if let Ok(mut g) = self.inner.write() {
            g.user_provider_badges
                .insert((platform, user_id.to_string()), badges);
        }
    }

    pub fn get_user_paint(&self, platform: Platform, user_id: &str) -> Option<CosmeticPaint> {
        let guard = self.inner.read().ok()?;
        if !guard.preferences.paints {
            return None;
        }
        guard
            .user_cosmetics
            .get(&(platform, user_id.to_string()))
            .and_then(|c| c.paint.clone())
    }

    pub fn get_user_cosmetics(
        &self,
        platform: Platform,
        user_id: &str,
    ) -> Option<SevenTvUserCosmetics> {
        let guard = self.inner.read().ok()?;
        guard
            .user_cosmetics
            .get(&(platform, user_id.to_string()))
            .cloned()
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
            let base = channel_map.get(word);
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
        if !channel_map.is_empty() || personal_map.is_some() {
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
                let user_key = (message.platform, message.author.id.clone());
                if let Some(cosmetics) = guard.user_cosmetics.get(&user_key) {
                    append_unique_badges(&mut badges, &cosmetics.badges);
                }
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

    /// Builds grouped `EmotePicker` sections in exact GPUIX order
    /// (`Favorites` [if non-empty], `Channel` [if watched channel], `Global`, `7TV`, `FFZ`, `BTTV`)
    /// with live case-insensitive search filtering (prefix matches ranked before substring matches)
    /// and tier `sub_groups` for `Channel` emotes.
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
        let has_watched_channel = !channel_id.trim().is_empty();
        let chan_key = (platform, platform.normalize_channel_id(channel_id));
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
                kind: EmotePickerSectionKind::Favorites,
                title: "Favorites".to_string(),
                emotes: favorites,
                sub_groups: Vec::new(),
            });
        }

        // 2. Channel (if watched channel has emotes or when channel is watched)
        let twitch_enabled = prefs
            .enabled
            .get(&EmoteProvider::Twitch)
            .copied()
            .unwrap_or(true);
        if twitch_enabled && has_watched_channel {
            let ch_emotes = chan
                .map(|c| filter_and_sort(c.twitch_channel.iter().map(|e| (**e).clone()).collect()))
                .unwrap_or_default();
            if !ch_emotes.is_empty() {
                let sub_groups = build_channel_sub_groups(&ch_emotes);
                sections.push(EmotePickerSection {
                    kind: EmotePickerSectionKind::Channel,
                    title: "Channel".to_string(),
                    emotes: ch_emotes,
                    sub_groups,
                });
            }
        }

        // 3. Global (always included when Twitch is enabled)
        if twitch_enabled {
            let global_twitch =
                filter_and_sort(guard.global_twitch.iter().map(|e| (**e).clone()).collect());
            sections.push(EmotePickerSection {
                kind: EmotePickerSectionKind::Global,
                title: "Global".to_string(),
                emotes: global_twitch,
                sub_groups: Vec::new(),
            });
        }

        // 4. 7TV (personal + channel + global; always included when enabled)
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
                kind: EmotePickerSectionKind::SevenTv,
                title: "7TV".to_string(),
                emotes: filtered,
                sub_groups: Vec::new(),
            });
        }

        // 5. FFZ (channel + global; always included when enabled — exact GPUIX order before BTTV)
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
                kind: EmotePickerSectionKind::Ffz,
                title: "FFZ".to_string(),
                emotes: filtered,
                sub_groups: Vec::new(),
            });
        }

        // 6. BTTV (channel + global; always included when enabled)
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
                kind: EmotePickerSectionKind::Bttv,
                title: "BTTV".to_string(),
                emotes: filtered,
                sub_groups: Vec::new(),
            });
        }

        sections
    }
}

fn is_channel_points_emote(entry: &EmoteCatalogEntry) -> bool {
    matches!(
        entry
            .twitch_emote_type
            .as_deref()
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("channel_points" | "rewards" | "unlocked")
    )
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
