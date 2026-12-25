use std::collections::{HashMap, HashSet};

use regex::{Regex, RegexBuilder};

use super::filter_dsl::{CompiledFilter, FilterContext, FilterError, compile_linear_regex};
use crate::model::{
    Account, ChatRules, EmoteOccurrence, EmoteSpan, HighlightRule, HighlightTarget, IgnoreAction,
    IgnoreRule, IgnoreTarget, MessageKind, NormalizedChatMessage, Platform,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RulesError {
    #[error("rule '{id}' has an empty pattern")]
    EmptyPattern { id: String },
    #[error("duplicate rule or filter id '{0}'")]
    DuplicateId(String),
    #[error("filter error in '{id}': {source}")]
    Filter {
        id: String,
        #[source]
        source: FilterError,
    },
    #[error("invalid replace ignore rule '{id}': replace action is only valid for message target")]
    InvalidReplaceTarget { id: String },
}

#[derive(Debug, Clone)]
pub struct TextMatcher {
    regex: Regex,
    whole_word: bool,
}

impl TextMatcher {
    pub fn compile(
        pattern: &str,
        is_regex: bool,
        case_sensitive: bool,
        whole_word: bool,
    ) -> Result<Self, FilterError> {
        let raw = if is_regex {
            pattern.to_string()
        } else {
            regex::escape(pattern)
        };
        let regex = compile_linear_regex(&raw, !case_sensitive)?;
        Ok(Self { regex, whole_word })
    }

    pub fn is_match(&self, text: &str) -> bool {
        let bounded = truncate_chars(text, 8192);
        if !self.whole_word {
            return self.regex.is_match(bounded);
        }
        self.regex
            .find_iter(bounded)
            .any(|m| is_word_boundary(bounded, m.start(), m.end()))
    }

    pub fn find_all_ranges(&self, text: &str) -> Vec<(usize, usize)> {
        let bounded = truncate_chars(text, 8192);
        let mut ranges = Vec::new();
        for m in self.regex.find_iter(bounded).take(256) {
            if m.start() == m.end() {
                continue;
            }
            if self.whole_word && !is_word_boundary(bounded, m.start(), m.end()) {
                continue;
            }
            ranges.push((m.start(), m.end()));
        }
        ranges
    }
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_word_boundary(text: &str, start_byte: usize, end_byte: usize) -> bool {
    let prev_ok = text[..start_byte]
        .chars()
        .next_back()
        .is_none_or(|ch| !is_word_char(ch));
    let next_ok = text[end_byte..]
        .chars()
        .next()
        .is_none_or(|ch| !is_word_char(ch));
    prev_ok && next_ok
}

fn truncate_chars(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => &s[..idx],
        None => s,
    }
}

/// Replaces matching ranges in `message.text`, shifting surviving `EmoteSpan`s
/// (measured in Unicode scalar / char indices matching Twitch/Kick emotes) and
/// removing emotes overlapping any replaced range.
pub fn replace_message_text(
    message: &NormalizedChatMessage,
    matcher: &TextMatcher,
    replacement: &str,
) -> NormalizedChatMessage {
    let byte_ranges = matcher.find_all_ranges(&message.text);
    if byte_ranges.is_empty() {
        return message.clone();
    }

    // Build byte-offset -> char-index mapping so EmoteSpan adjustments are exact for UTF-8.
    let mut byte_to_char: Vec<(usize, usize)> = message
        .text
        .char_indices()
        .enumerate()
        .map(|(char_idx, (byte_idx, _))| (byte_idx, char_idx))
        .collect();
    let total_chars = byte_to_char.len();
    byte_to_char.push((message.text.len(), total_chars));

    let char_index_of = |byte_pos: usize| -> usize {
        byte_to_char
            .binary_search_by_key(&byte_pos, |&(b, _)| b)
            .map(|i| byte_to_char[i].1)
            .unwrap_or(total_chars)
    };

    let char_ranges: Vec<(usize, usize)> = byte_ranges
        .iter()
        .map(|&(s, e)| (char_index_of(s), char_index_of(e)))
        .collect();

    let mut new_text = String::with_capacity(message.text.len());
    let mut cursor = 0usize;
    for &(start, end) in &byte_ranges {
        new_text.push_str(&message.text[cursor..start]);
        new_text.push_str(replacement);
        cursor = end;
    }
    new_text.push_str(&message.text[cursor..]);

    let replacement_chars = replacement.chars().count() as isize;

    let new_emotes: Vec<EmoteOccurrence> = message
        .emotes
        .iter()
        .filter_map(|emote| {
            let mut shifted_positions = Vec::new();
            for pos in &emote.positions {
                // EmoteSpan end is inclusive!
                let overlaps = char_ranges
                    .iter()
                    .any(|&(r_start, r_end)| pos.start < r_end && pos.end >= r_start);
                if overlaps {
                    continue;
                }
                let shift: isize = char_ranges
                    .iter()
                    .filter(|&&(_, r_end)| r_end <= pos.start)
                    .map(|&(r_start, r_end)| replacement_chars - (r_end - r_start) as isize)
                    .sum();
                let new_start = (pos.start as isize + shift).max(0) as usize;
                let new_end = (pos.end as isize + shift).max(0) as usize;
                shifted_positions.push(EmoteSpan {
                    start: new_start,
                    end: new_end,
                });
            }
            if shifted_positions.is_empty() {
                None
            } else {
                let mut cloned = emote.clone();
                cloned.positions = shifted_positions;
                Some(cloned)
            }
        })
        .collect();

    let mut out = message.clone();
    out.text = new_text;
    out.emotes = new_emotes;
    out
}

#[derive(Debug, Clone)]
struct AccountMentionMatcher {
    platform: Platform,
    platform_user_id: String,
    username_lower: String,
    regex: Option<Regex>,
}

#[derive(Debug, Clone)]
pub struct SelfPingMatcher {
    matchers: Vec<AccountMentionMatcher>,
    url_strip: Regex,
}

impl SelfPingMatcher {
    pub fn new(accounts: &[Account]) -> Self {
        let matchers = accounts
            .iter()
            .map(|account| {
                let mut names = Vec::new();
                for candidate in [&account.username, &account.display_name] {
                    let trimmed = candidate.trim();
                    if !trimmed.is_empty()
                        && !names
                            .iter()
                            .any(|existing: &String| existing.eq_ignore_ascii_case(trimmed))
                    {
                        names.push(trimmed.to_string());
                    }
                }
                let regex = if names.is_empty() {
                    None
                } else {
                    let escaped: Vec<String> = names.iter().map(|n| regex::escape(n)).collect();
                    let pat = format!("@?(?:{})", escaped.join("|"));
                    RegexBuilder::new(&pat).case_insensitive(true).build().ok()
                };
                AccountMentionMatcher {
                    platform: account.platform,
                    platform_user_id: account.platform_user_id.clone(),
                    username_lower: account.username.to_lowercase(),
                    regex,
                }
            })
            .collect();

        let url_strip = RegexBuilder::new(r"(?:https?://|www\.)\S+")
            .case_insensitive(true)
            .build()
            .expect("static URL regex must compile");

        Self {
            matchers,
            url_strip,
        }
    }

    pub fn is_mention(&self, message: &NormalizedChatMessage, include_replies: bool) -> bool {
        if message.kind == MessageKind::System || self.matchers.is_empty() {
            return false;
        }
        let author_username_lower = message.author.username.as_deref().map(str::to_lowercase);
        let stripped = self.url_strip.replace_all(&message.text, " ");

        self.matchers.iter().any(|m| {
            if m.platform != message.platform {
                return false;
            }
            if message.author.id == m.platform_user_id
                || author_username_lower.as_deref() == Some(m.username_lower.as_str())
            {
                return false;
            }
            if include_replies
                && let Some(reply) = &message.reply
                && (reply.parent_author.id == m.platform_user_id
                    || reply
                        .parent_author
                        .username
                        .eq_ignore_ascii_case(&m.username_lower))
            {
                return true;
            }
            let Some(regex) = &m.regex else {
                return false;
            };
            regex
                .find_iter(&stripped)
                .any(|mat| is_word_boundary(&stripped, mat.start(), mat.end()))
        })
    }
}

/// Lean classification metadata stored alongside `NormalizedChatMessage` in `EnrichedChatRow`
/// without retaining a second duplicate clone of `NormalizedChatMessage`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RowClassification {
    pub hidden: bool,
    pub placeholder: bool,
    pub highlighted: bool,
    pub mention: bool,
    pub color: Option<String>,
    pub sound: bool,
    pub flash: bool,
    pub matched_rules: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MessageClassification {
    pub message: NormalizedChatMessage,
    pub hidden: bool,
    pub placeholder: bool,
    pub highlighted: bool,
    pub mention: bool,
    pub color: Option<String>,
    pub sound: bool,
    pub flash: bool,
    pub matched_rules: Vec<String>,
}

impl MessageClassification {
    pub fn into_parts(self) -> (NormalizedChatMessage, RowClassification) {
        (
            self.message,
            RowClassification {
                hidden: self.hidden,
                placeholder: self.placeholder,
                highlighted: self.highlighted,
                mention: self.mention,
                color: self.color,
                sound: self.sound,
                flash: self.flash,
                matched_rules: self.matched_rules,
            },
        )
    }
}

struct CompiledHighlight {
    rule: HighlightRule,
    pattern: Option<TextMatcher>,
    filter: Option<CompiledFilter>,
}

struct CompiledIgnore {
    rule: IgnoreRule,
    pattern: TextMatcher,
}

pub struct CompiledRulesEngine {
    rules: ChatRules,
    own_accounts: Vec<(Platform, String)>,
    self_ping: SelfPingMatcher,
    highlights: Vec<CompiledHighlight>,
    ignores: Vec<CompiledIgnore>,
    filters: HashMap<String, CompiledFilter>,
}

impl CompiledRulesEngine {
    pub fn compile(rules: &ChatRules, accounts: &[Account]) -> Result<Self, RulesError> {
        let mut seen_ids = HashSet::new();
        let mut highlights = Vec::new();
        for rule in &rules.highlights {
            if !seen_ids.insert(rule.id.clone()) {
                return Err(RulesError::DuplicateId(rule.id.clone()));
            }
            if !rule.enabled {
                continue;
            }
            if rule.pattern.is_empty() {
                return Err(RulesError::EmptyPattern {
                    id: rule.id.clone(),
                });
            }
            if rule.target == HighlightTarget::Filter {
                let compiled = CompiledFilter::compile(&rule.pattern).map_err(|source| {
                    RulesError::Filter {
                        id: rule.id.clone(),
                        source,
                    }
                })?;
                highlights.push(CompiledHighlight {
                    rule: rule.clone(),
                    pattern: None,
                    filter: Some(compiled),
                });
            } else {
                let matcher = TextMatcher::compile(
                    &rule.pattern,
                    rule.regex,
                    rule.case_sensitive,
                    rule.whole_word,
                )
                .map_err(|source| RulesError::Filter {
                    id: rule.id.clone(),
                    source,
                })?;
                highlights.push(CompiledHighlight {
                    rule: rule.clone(),
                    pattern: Some(matcher),
                    filter: None,
                });
            }
        }

        let mut ignores = Vec::new();
        for rule in &rules.ignores {
            if !seen_ids.insert(rule.id.clone()) {
                return Err(RulesError::DuplicateId(rule.id.clone()));
            }
            if rule.action == Some(IgnoreAction::Replace) && rule.target != IgnoreTarget::Message {
                return Err(RulesError::InvalidReplaceTarget {
                    id: rule.id.clone(),
                });
            }
            if !rule.enabled {
                continue;
            }
            if rule.pattern.is_empty() && rule.user_id.is_none() {
                return Err(RulesError::EmptyPattern {
                    id: rule.id.clone(),
                });
            }
            let pattern_str = if rule.pattern.is_empty() {
                ".*"
            } else {
                &rule.pattern
            };
            let matcher = TextMatcher::compile(
                pattern_str,
                rule.regex || rule.pattern.is_empty(),
                rule.case_sensitive,
                rule.whole_word,
            )
            .map_err(|source| RulesError::Filter {
                id: rule.id.clone(),
                source,
            })?;
            ignores.push(CompiledIgnore {
                rule: rule.clone(),
                pattern: matcher,
            });
        }

        let mut filters = HashMap::new();
        for filter in &rules.filters {
            if !seen_ids.insert(filter.id.clone()) {
                return Err(RulesError::DuplicateId(filter.id.clone()));
            }
            let compiled = CompiledFilter::compile(&filter.expression).map_err(|source| {
                RulesError::Filter {
                    id: filter.id.clone(),
                    source,
                }
            })?;
            filters.insert(filter.id.clone(), compiled);
        }

        let own_accounts = accounts
            .iter()
            .map(|a| (a.platform, a.platform_user_id.clone()))
            .collect();

        Ok(Self {
            rules: rules.clone(),
            own_accounts,
            self_ping: SelfPingMatcher::new(accounts),
            highlights,
            ignores,
            filters,
        })
    }

    fn is_own_message(&self, message: &NormalizedChatMessage) -> bool {
        self.own_accounts
            .iter()
            .any(|(p, uid)| *p == message.platform && uid == &message.author.id)
    }

    pub fn classify(
        &self,
        original: &NormalizedChatMessage,
        context: &FilterContext,
    ) -> MessageClassification {
        let own = self.is_own_message(original);
        let mention = self
            .self_ping
            .is_mention(original, self.rules.highlight_replies);
        let provider_hl = self.rules.provider_highlights
            && original
                .metadata
                .as_ref()
                .and_then(|m| m.highlighted)
                .unwrap_or(false);

        let mut result = MessageClassification {
            message: original.clone(),
            hidden: false,
            placeholder: false,
            highlighted: mention || provider_hl,
            mention,
            color: None,
            sound: false,
            flash: false,
            matched_rules: Vec::new(),
        };

        let mut suppress_highlights = false;
        for compiled in &self.ignores {
            let rule = &compiled.rule;
            if let Some(p) = rule.platform
                && p != original.platform
            {
                continue;
            }
            let matched = if let Some(uid) = &rule.user_id {
                uid == &original.author.id
            } else {
                let subject = match rule.target {
                    IgnoreTarget::User => original
                        .author
                        .username
                        .as_deref()
                        .unwrap_or(&original.author.display_name),
                    IgnoreTarget::Message => &result.message.text,
                };
                compiled.pattern.is_match(subject)
            };
            if !matched {
                continue;
            }
            let action = rule.action.unwrap_or_else(|| {
                if rule.replacement.is_some() {
                    IgnoreAction::Replace
                } else {
                    IgnoreAction::Hide
                }
            });
            match action {
                IgnoreAction::SuppressHighlights => suppress_highlights = true,
                IgnoreAction::Replace if rule.target == IgnoreTarget::Message => {
                    let repl = rule.replacement.as_deref().unwrap_or("");
                    result.message = replace_message_text(&result.message, &compiled.pattern, repl);
                }
                IgnoreAction::Hide | IgnoreAction::Replace => {
                    result.hidden = true;
                    result.placeholder |= rule.placeholder;
                }
            }
        }

        if !own || self.rules.highlight_own_messages {
            for compiled in &self.highlights {
                let rule = &compiled.rule;
                let matched = if let Some(filter) = &compiled.filter {
                    let mut ctx = context.clone();
                    ctx.highlighted = Some(result.highlighted);
                    filter.matches(&result.message, &ctx)
                } else if let Some(matcher) = &compiled.pattern {
                    match rule.target {
                        HighlightTarget::User => {
                            let subject = original
                                .author
                                .username
                                .as_deref()
                                .unwrap_or(&original.author.display_name);
                            matcher.is_match(subject)
                        }
                        HighlightTarget::Badge => original.author.badges.iter().any(|b| {
                            matcher.is_match(&b.badge_type)
                                || matcher.is_match(&b.id)
                                || matcher.is_match(&b.text)
                        }),
                        HighlightTarget::Message | HighlightTarget::Filter => {
                            matcher.is_match(&result.message.text)
                        }
                    }
                } else {
                    false
                };

                if matched {
                    result.highlighted = true;
                    result.mention |= rule.mentions;
                    result.color = Some(rule.color.clone());
                    result.sound |= rule.sound;
                    result.flash |= rule.flash;
                    result.matched_rules.push(rule.id.clone());
                }
            }
        }

        if suppress_highlights {
            result.highlighted = false;
            result.mention = false;
            result.color = None;
            result.sound = false;
            result.flash = false;
            result.matched_rules.clear();
        }

        result
    }

    pub fn matches_pane_filters(
        &self,
        message: &NormalizedChatMessage,
        pane_id: &str,
        context: &FilterContext,
    ) -> bool {
        if !self.rules.filter_own_messages && self.is_own_message(message) {
            return true;
        }
        let Some(filter_ids) = self.rules.pane_filters.get(pane_id) else {
            return true;
        };
        if filter_ids.is_empty() {
            return true;
        }
        let classification = self.classify(message, context);
        let mut ctx = context.clone();
        ctx.highlighted = Some(classification.highlighted);
        filter_ids.iter().all(|id| {
            self.filters
                .get(id)
                .is_none_or(|compiled| compiled.matches(&classification.message, &ctx))
        })
    }
}
