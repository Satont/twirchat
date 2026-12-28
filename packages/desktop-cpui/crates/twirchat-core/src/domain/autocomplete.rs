use std::collections::{HashMap, HashSet};

use crate::assets::emoji_shortcodes_sorted;
use crate::model::{CustomCommand, EmoteCatalogEntry, EmoteProvider, EmoteScaleUrls, Platform};

pub const LOCAL_COMMAND_DEFS: &[(&str, &str)] = &[
    (
        "/clearmessages",
        "Clear visible messages in the active pane",
    ),
    ("/copy", "Copy the latest chat message to clipboard"),
    ("/pause", "Pause chat auto-scrolling"),
    ("/resume", "Resume chat auto-scrolling"),
    ("/mentions", "Toggle mentions-only view"),
    ("/search", "Open in-pane chat search"),
    ("/user", "Open user card dialog for a username"),
    ("/translate", "Translate a message"),
    ("/translateto", "Translate text into a target language"),
    ("/saytranslate", "Translate and send text to chat"),
    ("/tl", "Translate and send text to chat"),
    ("/autotranslate", "Toggle auto-translation for this channel"),
    ("/twirreload", "Reload Twir channel bot commands"),
    ("/jeetbotreload", "Reload Jeetbot channel commands"),
    ("/r", "Reply to the last received whisper"),
];

pub const PLATFORM_COMMAND_DEFS: &[(&str, &str)] = &[
    ("/me", "Send an action message"),
    ("/ban", "Permanently ban a user"),
    ("/unban", "Remove a user's ban"),
    ("/timeout", "Temporarily time out a user"),
    ("/untimeout", "Remove a user's timeout"),
    ("/delete", "Delete a chat message by ID"),
    ("/clear", "Clear chat history for all viewers"),
    ("/slow", "Enable slow mode (seconds)"),
    ("/slowoff", "Disable slow mode"),
    ("/followers", "Enable followers-only chat"),
    ("/followersoff", "Disable followers-only chat"),
    ("/subscribers", "Enable subscribers-only chat"),
    ("/subscribersoff", "Disable subscribers-only chat"),
    ("/emoteonly", "Enable emote-only chat"),
    ("/emoteonlyoff", "Disable emote-only chat"),
    ("/uniquechat", "Enable unique (R9K) chat mode"),
    ("/uniquechatoff", "Disable unique (R9K) chat mode"),
    ("/announce", "Send a chat announcement"),
    ("/announceblue", "Send a blue chat announcement"),
    ("/announcegreen", "Send a green chat announcement"),
    ("/announceorange", "Send an orange chat announcement"),
    ("/announcepurple", "Send a purple chat announcement"),
    ("/warn", "Issue a formal moderation warning"),
    ("/shield", "Enable Shield Mode"),
    ("/shieldoff", "Disable Shield Mode"),
    ("/blockedterms", "List blocked terms"),
    ("/blockterm", "Add a blocked term"),
    ("/unblockterm", "Remove a blocked term"),
    ("/automodallow", "Approve a held AutoMod message"),
    ("/automoddeny", "Deny a held AutoMod message"),
    ("/restrict", "Restrict a suspicious user"),
    ("/unrestrict", "Remove restriction from a user"),
    ("/monitor", "Monitor a suspicious user"),
    ("/unmonitor", "Stop monitoring a user"),
    ("/mod", "Grant moderator status"),
    ("/unmod", "Revoke moderator status"),
    ("/mods", "List channel moderators"),
    ("/vip", "Grant VIP status"),
    ("/unvip", "Revoke VIP status"),
    ("/vips", "List channel VIPs"),
    ("/raid", "Start a raid to another channel"),
    ("/unraid", "Cancel an active raid"),
    ("/shoutout", "Send a channel shoutout"),
    ("/commercial", "Run a commercial break"),
    ("/clip", "Create a stream clip"),
    ("/marker", "Create a stream marker"),
    ("/title", "View or update the stream title"),
    ("/category", "View or update the stream category"),
    ("/uptime", "Show current stream uptime"),
    ("/color", "Change your chat username color"),
    ("/usercolor", "Inspect a user's chat color"),
    ("/block", "Block a user"),
    ("/unblock", "Unblock a user"),
    ("/w", "Send a whisper to a user"),
    ("/whisper", "Send a whisper to a user"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BotCommandSource {
    Twir,
    Jeetbot,
    Fossabot,
    Nightbot,
    Streamlabs,
    StreamElements,
    Potat,
    Supibot,
}

impl BotCommandSource {
    pub const fn label(self) -> &'static str {
        match self {
            BotCommandSource::Twir => "Twir",
            BotCommandSource::Jeetbot => "Jeetbot",
            BotCommandSource::Fossabot => "Fossabot",
            BotCommandSource::Nightbot => "Nightbot",
            BotCommandSource::Streamlabs => "Streamlabs",
            BotCommandSource::StreamElements => "StreamElements",
            BotCommandSource::Potat => "Potat",
            BotCommandSource::Supibot => "Supibot",
        }
    }

    pub const fn twitch_username(self) -> Option<&'static str> {
        match self {
            BotCommandSource::Twir => None,
            BotCommandSource::Jeetbot => Some("jeetbot"),
            BotCommandSource::Fossabot => Some("fossabot"),
            BotCommandSource::Nightbot => Some("nightbot"),
            BotCommandSource::Streamlabs => Some("streamlabs"),
            BotCommandSource::StreamElements => Some("streamelements"),
            BotCommandSource::Potat => Some("potatbotat"),
            BotCommandSource::Supibot => Some("supibot"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefixedBotCommand {
    pub source: BotCommandSource,
    pub prefix: String,
    pub name: String,
    pub description: Option<String>,
    pub alias_for: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutocompleteMode {
    Mention,
    Emote,
    Command,
    BotCommand,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedToken {
    pub mode: Option<AutocompleteMode>,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionCandidate {
    pub platform: Platform,
    pub platform_user_id: String,
    pub display_name: String,
    pub insert_label: String,
    pub username: Option<String>,
    pub color: Option<String>,
    pub avatar_url: Option<String>,
    pub current_alias: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutocompleteSuggestion {
    Mention {
        label: String,
        insert_label: String,
        color: Option<String>,
        description: Option<String>,
        platform: Platform,
        platform_user_id: String,
        avatar_url: Option<String>,
    },
    Emote {
        label: String,
        image_url: String,
        scale_urls: Option<Box<EmoteScaleUrls>>,
        provider: Option<EmoteProvider>,
        animated: bool,
        emoji: Option<String>,
    },
    Command {
        label: String,
        insert_text: String,
        description: String,
        source: Option<BotCommandSource>,
    },
    Argument {
        label: String,
        insert_text: String,
        description: String,
    },
}

pub fn parse_token(text: &str) -> ParsedToken {
    let trimmed_start = text.trim_start();
    if let Some(rest) = trimmed_start.strip_prefix('/')
        && !trimmed_start.contains(char::is_whitespace)
    {
        return ParsedToken {
            mode: Some(AutocompleteMode::Command),
            query: rest.to_string(),
        };
    }
    if let Some(rest) = trimmed_start
        .strip_prefix('!')
        .or_else(|| trimmed_start.strip_prefix('$'))
        .or_else(|| trimmed_start.strip_prefix('#'))
        && !trimmed_start.contains(char::is_whitespace)
    {
        return ParsedToken {
            mode: Some(AutocompleteMode::BotCommand),
            query: rest.to_lowercase(),
        };
    }

    let last_word = text
        .rsplit(|c: char| c.is_whitespace())
        .next()
        .unwrap_or("");
    if let Some(rest) = last_word.strip_prefix('@')
        && last_word.len() >= 2
    {
        return ParsedToken {
            mode: Some(AutocompleteMode::Mention),
            query: rest.to_string(),
        };
    }
    if let Some(rest) = last_word.strip_prefix(':')
        && last_word.len() >= 2
    {
        return ParsedToken {
            mode: Some(AutocompleteMode::Emote),
            query: rest.to_string(),
        };
    }

    ParsedToken {
        mode: None,
        query: String::new(),
    }
}

pub fn replace_token(text: &str, suggestion: &AutocompleteSuggestion) -> String {
    match suggestion {
        AutocompleteSuggestion::Command { insert_text, .. } => {
            let trimmed_start = text.trim_start();
            if !(trimmed_start.starts_with('/')
                || trimmed_start.starts_with('!')
                || trimmed_start.starts_with('$')
                || trimmed_start.starts_with('#'))
                || trimmed_start.contains(char::is_whitespace)
            {
                return text.to_string();
            }
            let leading_len = text.len() - trimmed_start.len();
            format!("{}{} ", &text[..leading_len], insert_text)
        }
        AutocompleteSuggestion::Argument { insert_text, .. } => {
            let split_at = text
                .rfind(char::is_whitespace)
                .map(|i| i + text[i..].chars().next().map_or(1, char::len_utf8))
                .unwrap_or(0);
            format!("{}{} ", &text[..split_at], insert_text)
        }
        AutocompleteSuggestion::Mention { insert_label, .. } => {
            let Some(pos) = text.rfind('@') else {
                return text.to_string();
            };
            if text[pos..].contains(char::is_whitespace) {
                return text.to_string();
            }
            format!("{}@{} ", &text[..pos], insert_label)
        }
        AutocompleteSuggestion::Emote { label, emoji, .. } => {
            let Some(pos) = text.rfind(':') else {
                return text.to_string();
            };
            if text[pos..].contains(char::is_whitespace) {
                return text.to_string();
            }
            let inserted = emoji.as_deref().unwrap_or(label.as_str());
            format!("{}{} ", &text[..pos], inserted)
        }
    }
}

pub fn suggest_commands(
    query: &str,
    custom_commands: &[CustomCommand],
    platform: Option<Platform>,
    limit: usize,
) -> Vec<AutocompleteSuggestion> {
    let q = query.trim_start_matches('/').to_lowercase();
    let mut out = Vec::new();
    let mut seen = HashSet::new();

    for cmd in custom_commands {
        if let Some(req_platform) = cmd.platform
            && platform.is_some_and(|p| p != req_platform)
        {
            continue;
        }
        let name = cmd.name.trim().trim_start_matches('/');
        if name.to_lowercase().starts_with(&q) && seen.insert(name.to_lowercase()) {
            let label = format!("/{name}");
            out.push(AutocompleteSuggestion::Command {
                label: label.clone(),
                insert_text: label,
                description: cmd.template.clone(),
                source: None,
            });
        }
    }

    for &(cmd, desc) in LOCAL_COMMAND_DEFS
        .iter()
        .chain(PLATFORM_COMMAND_DEFS.iter())
    {
        let bare = cmd.trim_start_matches('/');
        if bare.starts_with(&q) && seen.insert(bare.to_string()) {
            out.push(AutocompleteSuggestion::Command {
                label: cmd.to_string(),
                insert_text: cmd.to_string(),
                description: desc.to_string(),
                source: None,
            });
        }
    }

    out.truncate(limit);
    out
}

pub fn suggest_mentions(
    candidates: &[MentionCandidate],
    query: &str,
    limit: usize,
) -> Vec<AutocompleteSuggestion> {
    let q = query.to_lowercase();
    let mut exact = Vec::new();
    let mut prefix = Vec::new();
    let mut substr = Vec::new();

    for c in candidates {
        let disp_low = c.display_name.to_lowercase();
        let user_low = c
            .username
            .as_deref()
            .map(str::to_lowercase)
            .unwrap_or_default();
        let alias_low = c
            .current_alias
            .as_deref()
            .map(str::to_lowercase)
            .unwrap_or_default();

        let suggestion = AutocompleteSuggestion::Mention {
            label: c.display_name.clone(),
            insert_label: c.insert_label.clone(),
            color: c.color.clone(),
            description: c.current_alias.clone().or_else(|| c.username.clone()),
            platform: c.platform,
            platform_user_id: c.platform_user_id.clone(),
            avatar_url: c.avatar_url.clone(),
        };

        if disp_low == q
            || (!user_low.is_empty() && user_low == q)
            || (!alias_low.is_empty() && alias_low == q)
        {
            exact.push(suggestion);
        } else if disp_low.starts_with(&q)
            || (!user_low.is_empty() && user_low.starts_with(&q))
            || (!alias_low.is_empty() && alias_low.starts_with(&q))
        {
            prefix.push(suggestion);
        } else if disp_low.contains(&q)
            || (!user_low.is_empty() && user_low.contains(&q))
            || (!alias_low.is_empty() && alias_low.contains(&q))
        {
            substr.push(suggestion);
        }
    }

    let mut out = exact;
    out.extend(prefix);
    out.extend(substr);
    out.truncate(limit);
    out
}

pub fn suggest_emotes_and_emojis(
    emotes: &[EmoteCatalogEntry],
    query: &str,
    include_emojis: bool,
    limit: usize,
) -> Vec<AutocompleteSuggestion> {
    suggest_emotes_and_emojis_with_favorites(emotes, &[], query, include_emojis, limit)
}

pub fn suggest_emotes_and_emojis_with_favorites(
    emotes: &[EmoteCatalogEntry],
    favorites: &[EmoteCatalogEntry],
    query: &str,
    include_emojis: bool,
    limit: usize,
) -> Vec<AutocompleteSuggestion> {
    let unlocked: Vec<&EmoteCatalogEntry> = emotes.iter().filter(|e| !e.locked).collect();
    let ranked = rank_emote_matches_with_tier(&unlocked, query, |e| e.name.as_str());

    let fav_ids: HashSet<&str> = favorites.iter().map(|f| f.id.as_str()).collect();
    let fav_names: HashSet<String> = favorites.iter().map(|f| f.name.to_lowercase()).collect();
    let is_fav = |e: &EmoteCatalogEntry| -> bool {
        (!e.id.is_empty() && fav_ids.contains(e.id.as_str()))
            || fav_names.contains(&e.name.to_lowercase())
    };

    let mut fav_matches = Vec::new();
    let mut regular_matches = Vec::new();
    for m in ranked {
        if is_fav(m.item) {
            fav_matches.push(m.item);
        } else {
            regular_matches.push(m.item);
        }
    }

    let mut out: Vec<AutocompleteSuggestion> = fav_matches
        .into_iter()
        .chain(regular_matches)
        .take(limit)
        .map(|item| AutocompleteSuggestion::Emote {
            label: item.name.clone(),
            image_url: item.image_url.clone(),
            scale_urls: item.scale_urls.clone(),
            provider: item.effective_provider(),
            animated: item.animated,
            emoji: None,
        })
        .collect();

    if include_emojis && out.len() < limit && !query.is_empty() {
        let q = query.to_lowercase();
        let remaining = limit - out.len();
        for (shortcode, glyph) in emoji_shortcodes_sorted()
            .iter()
            .filter(|(k, _)| k.starts_with(&q))
            .take(remaining)
        {
            out.push(AutocompleteSuggestion::Emote {
                label: format!(":{shortcode}:"),
                image_url: String::new(),
                scale_urls: None,
                provider: None,
                animated: false,
                emoji: Some(glyph.to_string()),
            });
        }
    }

    out
}

pub fn match_prefixed_bot_commands(
    commands: &[PrefixedBotCommand],
    query: &str,
    source: BotCommandSource,
) -> Vec<AutocompleteSuggestion> {
    let trimmed = query.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains(char::is_whitespace) {
        return Vec::new();
    }
    let normalized = trimmed.to_lowercase();
    if normalized == ".w" {
        return Vec::new();
    }

    let mut by_prefix: HashMap<String, Vec<&PrefixedBotCommand>> = HashMap::new();
    for cmd in commands.iter().filter(|cmd| cmd.source == source) {
        by_prefix
            .entry(cmd.prefix.to_lowercase())
            .or_default()
            .push(cmd);
    }

    let mut longest_prefix = String::new();
    if source == BotCommandSource::Supibot {
        if !normalized.starts_with('$') {
            return Vec::new();
        }
        longest_prefix = if normalized.starts_with("$$") {
            "$$".to_string()
        } else {
            "$".to_string()
        };
    } else {
        for prefix in by_prefix.keys() {
            if prefix.len() > longest_prefix.len() && normalized.starts_with(prefix.as_str()) {
                longest_prefix = prefix.clone();
            }
        }
    }

    let starts_with_punct = normalized
        .chars()
        .next()
        .is_some_and(|c| !c.is_alphanumeric() && !c.is_whitespace());
    if longest_prefix.is_empty() && !starts_with_punct {
        return Vec::new();
    }

    let name_query = if longest_prefix.is_empty() {
        ""
    } else {
        &normalized[longest_prefix.len()..]
    };

    let mut matches = Vec::new();
    for (prefix, group) in &by_prefix {
        let prefix_ok = if !longest_prefix.is_empty() {
            prefix == &longest_prefix
        } else {
            prefix.starts_with(&normalized)
        };
        if !prefix_ok {
            continue;
        }
        for cmd in group {
            if !cmd.name.to_lowercase().starts_with(name_query) {
                continue;
            }
            let label = format!("{}{}", cmd.prefix, cmd.name);
            let description = match &cmd.alias_for {
                Some(alias) => format!("{}{alias}", cmd.prefix),
                None => cmd.description.clone().unwrap_or_default(),
            };
            matches.push(AutocompleteSuggestion::Command {
                label: label.clone(),
                insert_text: label,
                description,
                source: Some(source),
            });
        }
    }
    matches
}

// ============================================================
// Emote 4-tier ranking & Bare Tab / Shift+Tab completion
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EmoteMatchTier {
    Exact = 0,
    Prefix = 1,
    Substring = 2,
    Subsequence = 3,
}

#[derive(Debug, Clone)]
pub struct RankedMatch<'a, T> {
    pub item: &'a T,
    pub tier: EmoteMatchTier,
}

struct EmoteScore<'a, T> {
    item: &'a T,
    tier: EmoteMatchTier,
    span: usize,
    case_matches: usize,
    length: usize,
    start: usize,
}

pub fn rank_emote_matches_with_tier<'a, T, F>(
    items: &'a [T],
    query: &str,
    label_fn: F,
) -> Vec<RankedMatch<'a, T>>
where
    F: Fn(&'a T) -> &'a str,
{
    if query.is_empty() {
        return Vec::new();
    }
    let folded_query = query.to_lowercase();
    let mut scored: Vec<EmoteScore<'a, T>> = Vec::new();

    for item in items {
        let label = label_fn(item);
        let folded = label.to_lowercase();
        if let Some(pos) = folded.find(&folded_query) {
            let tier = if folded == folded_query {
                EmoteMatchTier::Exact
            } else if pos == 0 {
                EmoteMatchTier::Prefix
            } else {
                EmoteMatchTier::Substring
            };
            let case_matches = usize::from(if pos == 0 {
                label.starts_with(query)
            } else {
                label.contains(query)
            });
            scored.push(EmoteScore {
                item,
                tier,
                span: folded_query.len(),
                case_matches,
                length: label.len(),
                start: pos,
            });
            continue;
        }

        // Subsequence match
        let mut cursor = 0usize;
        let mut first_start: Option<usize> = None;
        let mut case_matches = 0usize;
        let mut matched = true;
        for ch in query.chars() {
            let ch_low = ch.to_lowercase().to_string();
            if let Some(rel) = folded[cursor..].find(&ch_low) {
                let next = cursor + rel;
                if first_start.is_none() {
                    first_start = Some(next);
                }
                if label.get(next..).is_some_and(|s| s.starts_with(ch)) {
                    case_matches += 1;
                }
                cursor = next + ch_low.len();
            } else {
                matched = false;
                break;
            }
        }
        if matched && let Some(start) = first_start {
            scored.push(EmoteScore {
                item,
                tier: EmoteMatchTier::Subsequence,
                span: cursor - start,
                case_matches,
                length: label.len(),
                start,
            });
        }
    }

    scored.sort_by(|a, b| {
        a.tier
            .cmp(&b.tier)
            .then_with(|| a.span.cmp(&b.span))
            .then_with(|| b.case_matches.cmp(&a.case_matches))
            .then_with(|| a.length.cmp(&b.length))
            .then_with(|| a.start.cmp(&b.start))
    });

    scored
        .into_iter()
        .map(|s| RankedMatch {
            item: s.item,
            tier: s.tier,
        })
        .collect()
}

pub fn bare_completion_query(text: &str) -> Option<&str> {
    let last_word = text.rsplit(char::is_whitespace).next()?;
    let first = last_word.chars().next()?;
    if !(first.is_alphanumeric() || first == '_') {
        return None;
    }
    if last_word
        .chars()
        .all(|c| c.is_alphanumeric() || c == '_' || c == '-')
    {
        Some(last_word)
    } else {
        None
    }
}

pub fn rank_bare_tab_completions(
    emote_labels: &[&str],
    mentions: &[MentionCandidate],
    query: &str,
) -> Vec<String> {
    if query.is_empty() {
        return Vec::new();
    }
    let ranked_emotes = rank_emote_matches_with_tier(emote_labels, query, |label| *label);
    let mut exact_emotes = Vec::new();
    let mut prefix_emotes = Vec::new();
    let mut weak_emotes = Vec::new();
    for m in ranked_emotes {
        match m.tier {
            EmoteMatchTier::Exact => exact_emotes.push((*m.item).to_string()),
            EmoteMatchTier::Prefix => prefix_emotes.push((*m.item).to_string()),
            EmoteMatchTier::Substring | EmoteMatchTier::Subsequence => {
                weak_emotes.push((*m.item).to_string())
            }
        }
    }

    let folded_query = query.to_lowercase();
    let mut exact_mentions: Vec<(bool, String)> = Vec::new();
    let mut prefix_mentions: Vec<String> = Vec::new();

    for c in mentions {
        let disp = c.display_name.trim();
        let insert_label = if c.insert_label.trim().is_empty() {
            disp
        } else {
            c.insert_label.trim()
        };
        let uname = c.username.as_deref().map(str::trim).unwrap_or("");
        let alias = c.current_alias.as_deref().map(str::trim).unwrap_or("");
        if insert_label.is_empty() && uname.is_empty() {
            continue;
        }
        let disp_low = disp.to_lowercase();
        let uname_low = uname.to_lowercase();
        let alias_low = alias.to_lowercase();
        let uname_insert = if !uname.is_empty() && uname_low != disp_low {
            uname
        } else if !insert_label.is_empty() {
            insert_label
        } else {
            uname
        };

        if !disp.is_empty() && disp_low == folded_query {
            exact_mentions.push((disp == query, insert_label.to_string()));
        } else if !uname.is_empty() && uname_low == folded_query {
            exact_mentions.push((uname == query, uname_insert.to_string()));
        } else if !alias.is_empty() && alias_low == folded_query && !insert_label.is_empty() {
            exact_mentions.push((alias == query, insert_label.to_string()));
        } else if !disp.is_empty() && disp_low.starts_with(&folded_query) {
            prefix_mentions.push(insert_label.to_string());
        } else if !uname.is_empty() && uname_low.starts_with(&folded_query) {
            prefix_mentions.push(uname_insert.to_string());
        } else if !alias.is_empty()
            && alias_low.starts_with(&folded_query)
            && !insert_label.is_empty()
        {
            prefix_mentions.push(insert_label.to_string());
        }
    }
    exact_mentions.sort_by_key(|b| std::cmp::Reverse(b.0));

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for label in exact_emotes
        .into_iter()
        .chain(exact_mentions.into_iter().map(|(_, s)| s))
        .chain(prefix_emotes)
        .chain(prefix_mentions)
        .chain(weak_emotes)
    {
        if !label.is_empty() && seen.insert(label.clone()) {
            out.push(label);
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BareTabCycleState {
    pub prefix: String,
    pub candidates: Vec<String>,
    pub index: usize,
    pub last_text: String,
    pub pending_from: Option<String>,
}

pub fn reconcile_bare_tab_cycle(
    cycle: Option<BareTabCycleState>,
    text: &str,
) -> Option<BareTabCycleState> {
    let mut state = cycle?;
    if text == state.last_text {
        state.pending_from = None;
        Some(state)
    } else {
        None
    }
}

/// Steps bare-word `Tab` (`direction = 1`) or `Shift+Tab` (`direction = -1`) completion.
pub fn step_bare_tab_completion<F>(
    text: &str,
    direction: i8,
    cycle: Option<&BareTabCycleState>,
    resolve_candidates: F,
) -> Option<(String, BareTabCycleState)>
where
    F: FnOnce(&str) -> Vec<String>,
{
    let step: isize = if direction < 0 { -1 } else { 1 };
    if let Some(existing) = cycle
        && (text == existing.last_text
            || existing
                .pending_from
                .as_deref()
                .is_some_and(|from| from == text))
    {
        let count = existing.candidates.len();
        if count == 0 {
            return None;
        }
        let next_index = (existing.index as isize + step).rem_euclid(count as isize) as usize;
        let candidate = &existing.candidates[next_index];
        let next_text = format!("{}{} ", existing.prefix, candidate);
        let next_cycle = BareTabCycleState {
            prefix: existing.prefix.clone(),
            candidates: existing.candidates.clone(),
            index: next_index,
            last_text: next_text.clone(),
            pending_from: Some(text.to_string()),
        };
        return Some((next_text, next_cycle));
    }

    if step < 0 {
        return None;
    }

    let query = bare_completion_query(text)?;
    let candidates = resolve_candidates(query);
    let first = candidates.first()?;
    let prefix = text[..text.len() - query.len()].to_string();
    let next_text = format!("{prefix}{first} ");
    let next_cycle = BareTabCycleState {
        prefix,
        candidates,
        index: 0,
        last_text: next_text.clone(),
        pending_from: Some(text.to_string()),
    };
    Some((next_text, next_cycle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emote(id: &str, name: &str, locked: bool) -> EmoteCatalogEntry {
        EmoteCatalogEntry {
            id: id.to_string(),
            name: name.to_string(),
            image_url: format!("https://cdn.example/{id}.png"),
            scale_urls: None,
            animated: false,
            zero_width: false,
            aspect_ratio: None,
            provider: None,
            source: None,
            original_name: None,
            locked,
            tier: None,
            twitch_emote_type: None,
            owner: None,
        }
    }

    #[test]
    fn excludes_locked_emotes_and_boosts_favorites_first() {
        let catalog = vec![
            emote("1", "KappaLocked", true),
            emote("2", "Kappa", false),
            emote("3", "KappaPride", false),
            emote("4", "KappaRoss", false),
        ];
        let favorites = vec![emote("4", "KappaRoss", false)];

        let suggestions =
            suggest_emotes_and_emojis_with_favorites(&catalog, &favorites, "kappa", false, 10);
        let labels: Vec<&str> = suggestions
            .iter()
            .filter_map(|s| match s {
                AutocompleteSuggestion::Emote { label, .. } => Some(label.as_str()),
                _ => None,
            })
            .collect();

        assert!(
            !labels.contains(&"KappaLocked"),
            "locked emote must be filtered out"
        );
        assert_eq!(
            labels.first().copied(),
            Some("KappaRoss"),
            "favorite emote must be boosted first"
        );
        assert_eq!(labels, vec!["KappaRoss", "Kappa", "KappaPride"]);
    }
}
