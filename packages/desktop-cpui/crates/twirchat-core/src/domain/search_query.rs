use regex::{Regex, RegexBuilder};

use super::filter_dsl::compile_linear_regex;
use crate::model::{MessageKind, NormalizedChatMessage};

#[derive(Debug, Clone, Default)]
pub struct SearchDetails {
    pub alias: Option<String>,
    pub similar: Option<bool>,
    pub highlighted: Option<bool>,
    pub deleted: Option<bool>,
    pub channel_name: Option<String>,
}

enum PredicateKind {
    AlwaysFalse,
    Regex(Regex),
    SubTier(Vec<String>),
    Client(Vec<String>),
    From(Vec<String>),
    In(Vec<String>),
    Platform(Vec<String>),
    Badge(Vec<String>),
    Has(Vec<String>),
    Is(Vec<String>),
    Text(String),
}

struct SearchTerm {
    negate: bool,
    kind: PredicateKind,
}

pub struct CompiledSearchQuery {
    terms: Vec<SearchTerm>,
    url_regex: Regex,
    pub error: Option<String>,
}

impl CompiledSearchQuery {
    /// Compiles a TwirChat/Chatterino search query supporting quoted phrases,
    /// `!`/`-` negation, `from:`, `in:`, `platform:`, `badge:`, `has:`, `is:`,
    /// `subtier:`, `client:`, `regex:`, and plain substring matching.
    pub fn compile(query: &str) -> Self {
        let bounded: String = query.chars().take(2000).collect();
        let mut raw_tokens = Vec::new();
        let mut current = String::new();
        let mut quoted = false;
        let mut escaped = false;

        for ch in bounded.chars() {
            if escaped {
                if ch == '"' {
                    current.push('"');
                } else {
                    current.push('\\');
                    current.push(ch);
                }
                escaped = false;
            } else if ch == '\\' && quoted {
                escaped = true;
            } else if ch == '"' {
                quoted = !quoted;
            } else if ch.is_whitespace() && !quoted {
                if !current.is_empty() {
                    raw_tokens.push(std::mem::take(&mut current));
                }
            } else {
                current.push(ch);
            }
        }
        if escaped {
            current.push('\\');
        }
        if !current.is_empty() {
            raw_tokens.push(current);
        }

        let mut error: Option<String> = None;
        let mut terms = Vec::with_capacity(raw_tokens.len());

        for raw in raw_tokens {
            let negate = raw.len() > 1 && (raw.starts_with('!') || raw.starts_with('-'));
            let original = if negate { &raw[1..] } else { &raw };
            let lowered = original.to_lowercase();
            let colon = lowered.find(':');
            let (key, value) = match colon {
                Some(idx) if idx > 0 => (&lowered[..idx], &lowered[idx + 1..]),
                _ => ("", lowered.as_str()),
            };
            let values: Vec<String> = value
                .split(',')
                .map(|part| {
                    part.strip_prefix('@')
                        .or_else(|| part.strip_prefix('#'))
                        .unwrap_or(part)
                        .to_string()
                })
                .collect();

            let kind = match key {
                "regex" => {
                    let raw_pat = colon
                        .map(|idx| original.get(idx + 1..).unwrap_or(""))
                        .unwrap_or("");
                    match compile_linear_regex(raw_pat, true) {
                        Ok(re) => PredicateKind::Regex(re),
                        Err(err) => {
                            error = Some(err.to_string());
                            terms.push(SearchTerm {
                                negate: false,
                                kind: PredicateKind::AlwaysFalse,
                            });
                            continue;
                        }
                    }
                }
                "subtier" => PredicateKind::SubTier(values),
                "client" => PredicateKind::Client(values),
                "from" => PredicateKind::From(values),
                "in" => PredicateKind::In(values),
                "platform" => PredicateKind::Platform(values),
                "badge" => PredicateKind::Badge(values),
                "has" => PredicateKind::Has(values),
                "is" => PredicateKind::Is(values),
                _ => PredicateKind::Text(lowered),
            };
            terms.push(SearchTerm { negate, kind });
        }

        if quoted {
            error = Some("Close the quotation mark in the search query.".to_string());
        }

        let url_regex = RegexBuilder::new(r"(?:https?://|www\.)\S+")
            .case_insensitive(true)
            .build()
            .expect("static URL regex must compile");

        Self {
            terms,
            url_regex,
            error,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    pub fn matches(&self, message: &NormalizedChatMessage, details: &SearchDetails) -> bool {
        self.terms.iter().all(|term| {
            let matched = eval_predicate(&term.kind, message, details, &self.url_regex);
            if term.negate { !matched } else { matched }
        })
    }
}

fn eval_predicate(
    kind: &PredicateKind,
    m: &NormalizedChatMessage,
    d: &SearchDetails,
    url_regex: &Regex,
) -> bool {
    match kind {
        PredicateKind::AlwaysFalse => false,
        PredicateKind::Regex(re) => re.is_match(&m.text),
        PredicateKind::SubTier(values) => m.author.badges.iter().any(|badge| {
            if badge.badge_type != "subscriber" {
                return false;
            }
            let version = badge
                .id
                .strip_prefix("subscriber/")
                .or_else(|| badge.id.strip_prefix("subscriber:"))
                .unwrap_or(&badge.id);
            let tier = if version.len() > 3 {
                &version[..1]
            } else {
                "1"
            };
            values.iter().any(|v| v == tier)
        }),
        PredicateKind::Client(values) => {
            let detected = m
                .metadata
                .as_ref()
                .and_then(|md| md.client_detection.as_deref())
                .map(str::to_lowercase)
                .unwrap_or_default();
            values.iter().any(|v| v == &detected)
        }
        PredicateKind::From(values) => values.iter().any(|v| {
            [
                m.author.username.as_deref(),
                Some(m.author.display_name.as_str()),
                Some(m.author.id.as_str()),
                d.alias.as_deref(),
            ]
            .into_iter()
            .flatten()
            .any(|name| name.to_lowercase() == *v)
        }),
        PredicateKind::In(values) => values.iter().any(|v| {
            [Some(m.channel_id.as_str()), d.channel_name.as_deref()]
                .into_iter()
                .flatten()
                .any(|name| name.trim_start_matches('#').to_lowercase() == *v)
        }),
        PredicateKind::Platform(values) => {
            let p = m.platform.as_str();
            values.iter().any(|v| v == p)
        }
        PredicateKind::Badge(values) => m.author.badges.iter().any(|badge| {
            values.iter().any(|v| {
                badge.id.to_lowercase() == *v
                    || badge.badge_type.to_lowercase() == *v
                    || badge.text.to_lowercase() == *v
            })
        }),
        PredicateKind::Has(values) => values.iter().any(|v| match v.as_str() {
            "link" => url_regex.is_match(&m.text),
            "emote" => !m.emotes.is_empty(),
            "reply" => m.reply.is_some(),
            _ => false,
        }),
        PredicateKind::Is(values) => eval_is_values(values, m, d),
        PredicateKind::Text(term) => [
            Some(m.text.as_str()),
            m.author.username.as_deref(),
            Some(m.author.display_name.as_str()),
            d.alias.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|text| text.to_lowercase().contains(term)),
    }
}

fn eval_is_values(values: &[String], m: &NormalizedChatMessage, d: &SearchDetails) -> bool {
    let flags = m.metadata.as_ref().and_then(|md| md.flags.as_ref());
    let flag_bool = |key: &str| flags.and_then(|f| f.get(key)).copied().unwrap_or(false);
    let is_timeout = flag_bool("timeout") || flag_bool("ban");

    if values.iter().any(|v| v == "system")
        && !values.iter().any(|v| v == "timeout" || v == "ban")
        && is_timeout
    {
        return false;
    }

    values.iter().any(|raw| {
        let flag = match raw.as_str() {
            "disabled" => "deleted",
            "sub" | "subscription" => "sub_message",
            "ban" => "timeout",
            "first-msg" => "first_message",
            "cheer-msg" => "cheer_message",
            "watch-streak" => "watch_streak",
            "repeated" | "repeated-message" | "repeated-messages" | "repeated_messages" => {
                "repeated_message"
            }
            other => other,
        };
        match flag {
            "similar" => d.similar.unwrap_or_else(|| flag_bool("similar")),
            "reply" => m.reply.is_some(),
            "highlighted" | "mention" => d
                .highlighted
                .or_else(|| m.metadata.as_ref().and_then(|md| md.highlighted))
                .unwrap_or_else(|| flag_bool("highlighted")),
            "deleted" => d.deleted.unwrap_or_else(|| flag_bool("deleted")),
            "action" => m.kind == MessageKind::Action,
            "system" => m.kind == MessageKind::System,
            "first_message" => m
                .metadata
                .as_ref()
                .and_then(|md| md.first_message)
                .unwrap_or_else(|| flag_bool("first_message")),
            "cheer_message" => {
                m.metadata.as_ref().and_then(|md| md.bits).unwrap_or(0) > 0
                    || flag_bool("cheer_message")
            }
            "redemption" => {
                m.metadata
                    .as_ref()
                    .and_then(|md| md.reward_id.as_ref())
                    .is_some()
                    || flag_bool("points_redeemed")
                    || flag_bool("redeemed_highlight")
            }
            "shared" => {
                m.metadata
                    .as_ref()
                    .and_then(|md| md.shared_chat.as_ref())
                    .is_some()
                    || flag_bool("shared")
            }
            "announcement" => {
                m.metadata
                    .as_ref()
                    .and_then(|md| md.announcement.as_ref())
                    .is_some()
                    || flag_bool("announcement")
            }
            "timeout" => is_timeout,
            "repeated_message" => flag_bool("repeated_message") || flag_bool("repeated_messages"),
            other => flag_bool(other),
        }
    })
}
