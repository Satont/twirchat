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
pub struct EmotePickerSection {
    pub kind: EmotePickerSectionKind,
    pub title: String,
    pub emotes: Vec<EmoteCatalogEntry>,
}

#[derive(Debug, Clone, Default)]
struct ChannelCatalogState {
    twitch_channel: Vec<EmoteCatalogEntry>,
    seventv_channel: Vec<EmoteCatalogEntry>,
    bttv_channel: Vec<EmoteCatalogEntry>,
    ffz_channel: Vec<EmoteCatalogEntry>,
    ffz_room_badges: FfzRoomBadges,
}

#[derive(Debug, Clone, Default)]
struct RegistryInner {
    preferences: EmotePreferences,
    global_twitch: Vec<EmoteCatalogEntry>,
    global_seventv: Vec<EmoteCatalogEntry>,
    global_bttv: Vec<EmoteCatalogEntry>,
    global_ffz: Vec<EmoteCatalogEntry>,
    channels: HashMap<(Platform, String), ChannelCatalogState>,
    /// Author-scoped personal 7TV emote sets keyed by `(platform, user_id)`.
    personal_emotes: HashMap<(Platform, String), Vec<EmoteCatalogEntry>>,
    /// Cached 7TV user cosmetics (active badge, paint, inventory badges).
    user_cosmetics: HashMap<(Platform, String), SevenTvUserCosmetics>,
    /// Cached non-7TV provider & community badges keyed by `(platform, user_id)`.
    user_provider_badges: HashMap<(Platform, String), Vec<ChatBadge>>,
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
        }
    }

    pub fn set_global_emotes(&self, provider: EmoteProvider, emotes: Vec<EmoteCatalogEntry>) {
        if let Ok(mut g) = self.inner.write() {
            match provider {
                EmoteProvider::Twitch => g.global_twitch = emotes,
                EmoteProvider::SevenTv => g.global_seventv = emotes,
                EmoteProvider::Bttv => g.global_bttv = emotes,
                EmoteProvider::Ffz => g.global_ffz = emotes,
            }
        }
    }

    pub fn set_channel_emotes(
        &self,
        platform: Platform,
        channel_id: &str,
        provider: EmoteProvider,
        emotes: Vec<EmoteCatalogEntry>,
    ) {
        let key = (platform, platform.normalize_channel_id(channel_id));
        if let Ok(mut g) = self.inner.write() {
            let entry = g.channels.entry(key).or_default();
            match provider {
                EmoteProvider::Twitch => entry.twitch_channel = emotes,
                EmoteProvider::SevenTv => entry.seventv_channel = emotes,
                EmoteProvider::Bttv => entry.bttv_channel = emotes,
                EmoteProvider::Ffz => entry.ffz_channel = emotes,
            }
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
            } else {
                let normalized = emotes
                    .into_iter()
                    .map(|mut e| {
                        e.provider = Some(EmoteProvider::SevenTv);
                        e.source = Some(EmoteSource::Personal);
                        e
                    })
                    .collect();
                g.personal_emotes.insert(key, normalized);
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

    /// Enriches a `NormalizedChatMessage` with:
    /// - Provider emotes respecting precedence (`['twitch', 'seventv', 'bttv', 'ffz']`),
    ///   channel > global priority, author-scoped personal 7TV emotes, and zero-width flags.
    /// - Badges: platform badges (with FFZ room Mod/VIP artwork overrides if present) +
    ///   7TV active badge + BTTV/FFZ user badges + enabled community badges.
    pub fn enrich_message(&self, message: &NormalizedChatMessage) -> NormalizedChatMessage {
        let Ok(guard) = self.inner.read() else {
            return message.clone();
        };
        let prefs = &guard.preferences;
        let author_id = (!message.author.id.is_empty()).then_some(message.author.id.as_str());
        let catalog =
            merged_catalog_inner(&guard, message.platform, &message.channel_id, author_id);
        let alias_map: HashMap<&str, &EmoteCatalogEntry> =
            catalog.iter().map(|e| (e.name.as_str(), e)).collect();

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

        let precedence_rank = |provider: EmoteProvider| -> usize {
            prefs
                .precedence
                .iter()
                .position(|&p| p == provider)
                .unwrap_or(usize::MAX)
        };

        // 1. Filter/re-validate existing (typically native Twitch/Kick) emotes against precedence.
        let mut retained: Vec<EmoteOccurrence> = Vec::with_capacity(message.emotes.len());
        let mut occupied: Vec<EmoteSpan> = Vec::new();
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
                    match alias_map.get(word) {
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

        // 2. Scan whitespace-delimited tokens for third-party / personal emotes.
        let mut added_by_key: HashMap<String, usize> = HashMap::new();
        let mut additions: Vec<EmoteOccurrence> = Vec::new();

        let mut char_idx = 0usize;
        let chars: Vec<char> = message.text.chars().collect();
        while char_idx < chars.len() {
            if chars[char_idx].is_whitespace() {
                char_idx += 1;
                continue;
            }
            let start = char_idx;
            while char_idx < chars.len() && !chars[char_idx].is_whitespace() {
                char_idx += 1;
            }
            let end = char_idx - 1;
            let Some(word) = slice_chars(start, end) else {
                continue;
            };
            let Some(entry) = alias_map.get(word) else {
                continue;
            };
            if occupied.iter().any(|p| start <= p.end && end >= p.start) {
                continue;
            }
            let provider = infer_emote_provider(entry.provider, entry.source, &entry.image_url);
            let span = EmoteSpan { start, end };
            occupied.push(span);
            let key = format!("{provider:?}:{}:{}", entry.id, entry.name);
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

        retained.extend(additions);

        // 3. Enrich badges: platform badges + FFZ custom room Mod/VIP + 7TV + BTTV/FFZ + community.
        let mut badges = message.author.badges.clone();
        if prefs.badges {
            let chan_key = (
                message.platform,
                message.platform.normalize_channel_id(&message.channel_id),
            );
            if let Some(chan_state) = guard.channels.get(&chan_key) {
                // Override moderator / VIP artwork with FFZ custom channel badges when available.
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

            let user_key = (message.platform, message.author.id.clone());
            if let Some(cosmetics) = guard.user_cosmetics.get(&user_key) {
                append_unique_badges(&mut badges, &cosmetics.badges);
            }
            if let Some(extra) = guard.user_provider_badges.get(&user_key) {
                let filtered: Vec<ChatBadge> = extra
                    .iter()
                    .filter(|b| is_badge_allowed_by_prefs(b, prefs))
                    .cloned()
                    .collect();
                append_unique_badges(&mut badges, &filtered);
            }
        }

        let mut enriched = message.clone();
        enriched.emotes = retained;
        enriched.author.badges = badges;
        enriched
    }

    /// Builds grouped `EmotePicker` sections (`Favorites`, `Channel`, `Global`, `7TV`, `BTTV`, `FFZ`)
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

        // Favorites
        let favorites = filter_and_sort(prefs.favorites.clone());
        if !favorites.is_empty() {
            sections.push(EmotePickerSection {
                kind: EmotePickerSectionKind::Favorites,
                title: "Favorites".to_string(),
                emotes: favorites,
            });
        }

        // Channel (native Twitch/platform channel emotes)
        if prefs
            .enabled
            .get(&EmoteProvider::Twitch)
            .copied()
            .unwrap_or(true)
        {
            if let Some(c) = chan {
                let ch_emotes = filter_and_sort(c.twitch_channel.clone());
                if !ch_emotes.is_empty() {
                    sections.push(EmotePickerSection {
                        kind: EmotePickerSectionKind::Channel,
                        title: "Channel".to_string(),
                        emotes: ch_emotes,
                    });
                }
            }
            let global_twitch = filter_and_sort(guard.global_twitch.clone());
            if !global_twitch.is_empty() {
                sections.push(EmotePickerSection {
                    kind: EmotePickerSectionKind::Global,
                    title: "Global".to_string(),
                    emotes: global_twitch,
                });
            }
        }

        // 7TV (personal + channel + global)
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
                items.extend(personal.iter().cloned());
            }
            if let Some(c) = chan {
                items.extend(c.seventv_channel.iter().cloned());
            }
            items.extend(guard.global_seventv.iter().cloned());
            let filtered = filter_and_sort(items);
            if !filtered.is_empty() {
                sections.push(EmotePickerSection {
                    kind: EmotePickerSectionKind::SevenTv,
                    title: "7TV".to_string(),
                    emotes: filtered,
                });
            }
        }

        // BTTV (channel + global)
        if prefs
            .enabled
            .get(&EmoteProvider::Bttv)
            .copied()
            .unwrap_or(true)
        {
            let mut items = Vec::new();
            if let Some(c) = chan {
                items.extend(c.bttv_channel.iter().cloned());
            }
            items.extend(guard.global_bttv.iter().cloned());
            let filtered = filter_and_sort(items);
            if !filtered.is_empty() {
                sections.push(EmotePickerSection {
                    kind: EmotePickerSectionKind::Bttv,
                    title: "BTTV".to_string(),
                    emotes: filtered,
                });
            }
        }

        // FFZ (channel + global)
        if prefs
            .enabled
            .get(&EmoteProvider::Ffz)
            .copied()
            .unwrap_or(true)
        {
            let mut items = Vec::new();
            if let Some(c) = chan {
                items.extend(c.ffz_channel.iter().cloned());
            }
            items.extend(guard.global_ffz.iter().cloned());
            let filtered = filter_and_sort(items);
            if !filtered.is_empty() {
                sections.push(EmotePickerSection {
                    kind: EmotePickerSectionKind::Ffz,
                    title: "FFZ".to_string(),
                    emotes: filtered,
                });
            }
        }

        sections
    }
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
        let mut provider_entries: Vec<EmoteCatalogEntry> = Vec::new();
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

        for mut entry in provider_entries {
            if entry.source == Some(EmoteSource::Personal) && !prefs.personal {
                continue;
            }
            if by_alias.contains_key(&entry.name) {
                continue;
            }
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
