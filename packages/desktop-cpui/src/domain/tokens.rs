use std::borrow::Cow;
use std::sync::OnceLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::model::{EmoteOccurrence, EmoteProvider, EmoteSource, NormalizedChatMessage};

const MAX_WORD_GRAPHEMES: usize = 28;
const MAX_ZERO_WIDTH_OVERLAYS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmoteModifier {
    Wide,
    FlipHorizontal,
    FlipVertical,
    ZeroSpace,
    Cursed,
    RotateLeft,
    RotateRight,
    Party,
    Shake,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RenderToken {
    Text(String),
    Mention {
        text: String,
        username: String,
        joined_to_prev: bool,
    },
    Link {
        text: String,
        url: String,
        joined_to_prev: bool,
    },
    Emote {
        emote: EmoteOccurrence,
        alias: Option<String>,
        overlays: Vec<EmoteOccurrence>,
        modifiers: Vec<EmoteModifier>,
    },
}

impl RenderToken {
    /// Returns the plain text copied when this token is part of a chat text selection.
    ///
    /// For `Emote` tokens, returns the alias (falling back to `emote.name`) followed by
    /// space-separated zero-width overlay names.
    pub fn copy_text(&self) -> Cow<'_, str> {
        match self {
            RenderToken::Text(s) => Cow::Borrowed(s.as_str()),
            RenderToken::Mention { text, .. } => Cow::Borrowed(text.as_str()),
            RenderToken::Link { text, .. } => Cow::Borrowed(text.as_str()),
            RenderToken::Emote {
                emote,
                alias,
                overlays,
                ..
            } => {
                let base = alias.as_deref().unwrap_or(emote.name.as_str()).trim();
                if overlays.is_empty() {
                    Cow::Borrowed(base)
                } else {
                    let mut out = String::from(base);
                    for ov in overlays {
                        let ov_name = ov.name.trim();
                        if !ov_name.is_empty() {
                            if !out.is_empty() {
                                out.push(' ');
                            }
                            out.push_str(ov_name);
                        }
                    }
                    Cow::Owned(out)
                }
            }
        }
    }

    pub fn is_zero_space_emote(&self) -> bool {
        matches!(
            self,
            RenderToken::Emote { modifiers, .. }
                if modifiers.contains(&EmoteModifier::ZeroSpace)
        )
    }

    pub fn joined_to_prev(&self) -> bool {
        match self {
            RenderToken::Mention { joined_to_prev, .. }
            | RenderToken::Link { joined_to_prev, .. } => *joined_to_prev,
            RenderToken::Text(_) | RenderToken::Emote { .. } => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenizeOptions {
    pub zero_width: bool,
    pub modifiers: bool,
}

impl Default for TokenizeOptions {
    fn default() -> Self {
        Self {
            zero_width: true,
            modifiers: true,
        }
    }
}

pub fn prefix_modifier(word: &str) -> Option<EmoteModifier> {
    match word {
        "w!" => Some(EmoteModifier::Wide),
        "h!" => Some(EmoteModifier::FlipHorizontal),
        "v!" => Some(EmoteModifier::FlipVertical),
        "z!" => Some(EmoteModifier::ZeroSpace),
        "c!" => Some(EmoteModifier::Cursed),
        "l!" => Some(EmoteModifier::RotateLeft),
        "r!" => Some(EmoteModifier::RotateRight),
        "p!" => Some(EmoteModifier::Party),
        "s!" => Some(EmoteModifier::Shake),
        _ => None,
    }
}

pub fn suffix_modifier(word: &str) -> Option<EmoteModifier> {
    match word {
        "ffzW" => Some(EmoteModifier::Wide),
        "ffzX" => Some(EmoteModifier::FlipHorizontal),
        "ffzY" => Some(EmoteModifier::FlipVertical),
        "ffzCursed" => Some(EmoteModifier::Cursed),
        _ => None,
    }
}

#[derive(Debug)]
enum RawPart<'a> {
    Text(String),
    Emote {
        emote: &'a EmoteOccurrence,
        alias: Option<String>,
    },
}

/// Pre-tokenizes a `NormalizedChatMessage` into word-level `RenderToken`s optimized for
/// `cpui`'s `ui.flow()` inline wrapping:
/// - Resolves emote spans safely across Unicode scalar indices
/// - Extracts clickable `http://`/`https://` URLs
/// - Extracts `@mention` tokens
/// - Splits words and chunks unbreakable runs at 28 graphemes
/// - Applies prefix/suffix emote modifiers and stacks up to 8 zero-width overlay emotes
pub fn build_message_tokens(
    message: &NormalizedChatMessage,
    options: TokenizeOptions,
) -> Vec<RenderToken> {
    let parts = split_message_parts(message);
    let mut raw_tokens: Vec<RenderToken> = Vec::new();

    for part in parts {
        match part {
            RawPart::Emote { emote, alias } => {
                raw_tokens.push(RenderToken::Emote {
                    emote: emote.clone(),
                    alias,
                    overlays: Vec::new(),
                    modifiers: Vec::new(),
                });
            }
            RawPart::Text(text) => {
                let sanitized = sanitize_display_text(&text);
                if sanitized.is_empty() {
                    continue;
                }
                push_links_and_mentions(&mut raw_tokens, &sanitized);
            }
        }
    }

    // Normalize whitespace at token boundaries: a text token following a non-text token
    // (link/mention/emote) donates its leading whitespace to link/mention (emotes use `mr(4)`),
    // so spacing survives line wrapping without a leading indent and punctuation stays attached.
    let mut normalized: Vec<RenderToken> = Vec::with_capacity(raw_tokens.len());
    for token in raw_tokens {
        if let RenderToken::Text(ref text) = token
            && let Some(prev) = normalized.last_mut()
            && !matches!(prev, RenderToken::Text(_))
        {
            let ws_len = text
                .char_indices()
                .take_while(|&(_, c)| c.is_whitespace())
                .last()
                .map(|(i, c)| i + c.len_utf8())
                .unwrap_or(0);
            if ws_len > 0 {
                let ws = &text[..ws_len];
                match prev {
                    RenderToken::Link { text: prev_t, .. }
                    | RenderToken::Mention { text: prev_t, .. } => {
                        prev_t.push_str(ws);
                    }
                    RenderToken::Emote { .. } | RenderToken::Text(_) => {}
                }
                let rest = &text[ws_len..];
                if !rest.is_empty() {
                    normalized.push(RenderToken::Text(rest.to_string()));
                }
                continue;
            }
        }
        normalized.push(token);
    }

    // Drop pure-whitespace text tokens directly following an emote (emote `mr` handles spacing).
    let mut filtered: Vec<RenderToken> = Vec::with_capacity(normalized.len());
    for token in normalized {
        if let RenderToken::Text(ref t) = token
            && t.trim().is_empty()
            && matches!(filtered.last(), Some(RenderToken::Emote { .. }))
        {
            continue;
        }
        filtered.push(token);
    }

    layer_emote_tokens(filtered, options)
}

pub fn layer_emote_tokens(tokens: Vec<RenderToken>, options: TokenizeOptions) -> Vec<RenderToken> {
    let mut result: Vec<RenderToken> = Vec::with_capacity(tokens.len());
    let mut pending_prefixes: Vec<(RenderToken, EmoteModifier)> = Vec::new();

    for token in tokens {
        if let RenderToken::Text(ref text) = token {
            let trimmed = text.trim();
            if options.modifiers
                && let Some(modifier) = prefix_modifier(trimmed)
            {
                pending_prefixes.push((token, modifier));
                continue;
            }
            if options.modifiers
                && let Some(modifier) = suffix_modifier(trimmed)
                && let Some(RenderToken::Emote { modifiers, .. }) = result.last_mut()
            {
                modifiers.push(modifier);
                continue;
            }
        }

        match token {
            RenderToken::Emote {
                emote,
                alias,
                overlays,
                mut modifiers,
            } => {
                if !pending_prefixes.is_empty() {
                    let mut pref_mods: Vec<EmoteModifier> =
                        pending_prefixes.drain(..).map(|(_, m)| m).collect();
                    pref_mods.append(&mut modifiers);
                    modifiers = pref_mods;
                }
                let is_zero_width = emote.zero_width.unwrap_or(false);
                if options.zero_width
                    && is_zero_width
                    && let Some(RenderToken::Emote {
                        overlays: prev_overlays,
                        ..
                    }) = result.last_mut()
                    && prev_overlays.len() < MAX_ZERO_WIDTH_OVERLAYS
                {
                    prev_overlays.push(emote);
                } else {
                    result.push(RenderToken::Emote {
                        emote,
                        alias,
                        overlays,
                        modifiers,
                    });
                }
            }
            other => {
                for (tok, _) in pending_prefixes.drain(..) {
                    result.push(tok);
                }
                result.push(other);
            }
        }
    }

    for (tok, _) in pending_prefixes {
        result.push(tok);
    }
    result
}

fn split_message_parts(message: &NormalizedChatMessage) -> Vec<RawPart<'_>> {
    if message.emotes.is_empty() {
        return vec![RawPart::Text(message.text.clone())];
    }

    let char_offsets: Vec<usize> = message.text.char_indices().map(|(b, _)| b).collect();
    let total_chars = char_offsets.len();
    let byte_of_char = |char_idx: usize| -> usize {
        if char_idx >= total_chars {
            message.text.len()
        } else {
            char_offsets[char_idx]
        }
    };

    let mut ranges: Vec<(usize, usize, &EmoteOccurrence)> = Vec::new();
    for emote in &message.emotes {
        for pos in &emote.positions {
            ranges.push((pos.start, pos.end, emote));
        }
    }
    ranges.sort_by_key(|&(start, _, _)| start);

    let is_seventv_notice = message
        .metadata
        .as_ref()
        .and_then(|m| m.seven_tv_action)
        .is_some();

    let mut parts = Vec::new();
    let mut cursor = 0usize;

    for (start, end, emote) in ranges {
        if start < cursor || start >= total_chars {
            continue;
        }
        if cursor < start {
            parts.push(RawPart::Text(
                message.text[byte_of_char(cursor)..byte_of_char(start)].to_string(),
            ));
        }
        let end_clamped = end.min(total_chars.saturating_sub(1));
        let alias = if !is_seventv_notice && end_clamped >= start {
            let is_third_party = matches!(
                emote.provider,
                Some(EmoteProvider::SevenTv | EmoteProvider::Bttv | EmoteProvider::Ffz)
            ) || matches!(
                emote.source,
                Some(
                    EmoteSource::SevenTv
                        | EmoteSource::Bttv
                        | EmoteSource::Ffz
                        | EmoteSource::Personal
                )
            );
            if is_third_party {
                let raw = &message.text[byte_of_char(start)..byte_of_char(end_clamped + 1)];
                if !raw.is_empty() && raw != emote.name {
                    Some(raw.to_string())
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        parts.push(RawPart::Emote { emote, alias });
        cursor = end_clamped + 1;
    }

    if cursor < total_chars {
        parts.push(RawPart::Text(
            message.text[byte_of_char(cursor)..].to_string(),
        ));
    }

    parts
}

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"https?://[^\s<>"']+[^\s<>"'.,;:!?)\]]"#).expect("URL regex compiles")
    })
}

fn mention_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"@([a-zA-Z0-9_]+)").expect("mention regex compiles"))
}

fn push_links_and_mentions(out: &mut Vec<RenderToken>, segment: &str) {
    let mut cursor = 0usize;
    for mat in url_regex().find_iter(segment) {
        if mat.start() > cursor {
            push_mentions(out, &segment[cursor..mat.start()]);
        }
        let url_str = mat.as_str();
        for (idx, chunk) in chunk_word_graphemes(url_str).into_iter().enumerate() {
            out.push(RenderToken::Link {
                text: chunk,
                url: url_str.to_string(),
                joined_to_prev: idx > 0,
            });
        }
        cursor = mat.end();
    }
    if cursor < segment.len() {
        push_mentions(out, &segment[cursor..]);
    }
}

fn push_mentions(out: &mut Vec<RenderToken>, segment: &str) {
    if segment.is_empty() {
        return;
    }
    let mut cursor = 0usize;
    for cap in mention_regex().captures_iter(segment) {
        let Some(full) = cap.get(0) else {
            continue;
        };
        let Some(user) = cap.get(1) else {
            continue;
        };
        if full.start() > cursor {
            push_text_words(out, &segment[cursor..full.start()]);
        }
        let username = user.as_str().to_string();
        for (idx, chunk) in chunk_word_graphemes(full.as_str()).into_iter().enumerate() {
            out.push(RenderToken::Mention {
                text: chunk,
                username: username.clone(),
                joined_to_prev: idx > 0,
            });
        }
        cursor = full.end();
    }
    if cursor < segment.len() {
        push_text_words(out, &segment[cursor..]);
    }
}

/// Splits text into `\S+\s*|\s+` runs, preserving real trailing spaces inside each token so
/// `ui.flow().gap_x(0)` uses exact font-metric space advances and keeps punctuation attached.
fn push_text_words(out: &mut Vec<RenderToken>, segment: &str) {
    let mut cursor = 0usize;
    while cursor < segment.len() {
        let rest = &segment[cursor..];
        let first = match rest.chars().next() {
            Some(c) => c,
            None => break,
        };
        if first.is_whitespace() {
            let ws_len = rest
                .char_indices()
                .take_while(|&(_, c)| c.is_whitespace())
                .last()
                .map(|(i, c)| i + c.len_utf8())
                .unwrap_or(0);
            let run = &rest[..ws_len];
            out.push(RenderToken::Text(run.to_string()));
            cursor += ws_len;
        } else {
            let word_len = rest
                .char_indices()
                .take_while(|&(_, c)| !c.is_whitespace())
                .last()
                .map(|(i, c)| i + c.len_utf8())
                .unwrap_or(0);
            let after_word = &rest[word_len..];
            let ws_len = after_word
                .char_indices()
                .take_while(|&(_, c)| c.is_whitespace())
                .last()
                .map(|(i, c)| i + c.len_utf8())
                .unwrap_or(0);
            let word = &rest[..word_len];
            let trailing_ws = &after_word[..ws_len];
            let mut chunks = chunk_word_graphemes(word);
            if !trailing_ws.is_empty()
                && let Some(last) = chunks.last_mut()
            {
                last.push_str(trailing_ws);
            }
            for chunk in chunks {
                out.push(RenderToken::Text(chunk));
            }
            cursor += word_len + ws_len;
        }
    }
}

pub fn chunk_word_graphemes(word: &str) -> Vec<String> {
    let graphemes: Vec<&str> = word.graphemes(true).collect();
    if graphemes.len() <= MAX_WORD_GRAPHEMES {
        return vec![word.to_string()];
    }
    graphemes
        .chunks(MAX_WORD_GRAPHEMES)
        .map(|chunk| chunk.concat())
        .collect()
}

pub fn sanitize_display_text(text: &str) -> String {
    text.chars()
        .filter(|&c| {
            !matches!(
                c,
                '\u{0000}'..='\u{0008}'
                    | '\u{000B}'..='\u{001F}'
                    | '\u{007F}'
                    | '\u{200E}'
                    | '\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ChatAuthor, EmoteSpan, MessageKind, Platform};

    fn test_message(text: &str) -> NormalizedChatMessage {
        NormalizedChatMessage {
            id: "m1".to_string(),
            local_twitch_echo_id: None,
            platform: Platform::Twitch,
            channel_id: "satont".to_string(),
            author: ChatAuthor {
                id: "u1".to_string(),
                username: Some("alice".to_string()),
                display_name: "Alice".to_string(),
                color: None,
                avatar_url: None,
                badges: Vec::new(),
            },
            text: text.to_string(),
            emotes: Vec::new(),
            timestamp_ms: 1_700_000_000_000,
            kind: MessageKind::Message,
            metadata: None,
            reply: None,
            delivery: None,
        }
    }

    #[test]
    fn preserves_trailing_spaces_and_attaches_punctuation() {
        let msg = test_message("@satont, привет мир! (https://x.com)");
        let tokens = build_message_tokens(&msg, TokenizeOptions::default());
        assert_eq!(
            tokens,
            vec![
                RenderToken::Mention {
                    text: "@satont".to_string(),
                    username: "satont".to_string(),
                    joined_to_prev: false,
                },
                RenderToken::Text(", ".to_string()),
                RenderToken::Text("привет ".to_string()),
                RenderToken::Text("мир! ".to_string()),
                RenderToken::Text("(".to_string()),
                RenderToken::Link {
                    text: "https://x.com".to_string(),
                    url: "https://x.com".to_string(),
                    joined_to_prev: false,
                },
                RenderToken::Text(")".to_string()),
            ]
        );
        let rejoined: String = tokens.iter().map(|t| t.copy_text()).collect();
        assert_eq!(rejoined, "@satont, привет мир! (https://x.com)");
    }

    #[test]
    fn donates_trailing_space_after_mention_and_link() {
        let msg = test_message("@satont https://twirchat.app hello");
        let tokens = build_message_tokens(&msg, TokenizeOptions::default());
        assert_eq!(
            tokens,
            vec![
                RenderToken::Mention {
                    text: "@satont ".to_string(),
                    username: "satont".to_string(),
                    joined_to_prev: false,
                },
                RenderToken::Link {
                    text: "https://twirchat.app ".to_string(),
                    url: "https://twirchat.app".to_string(),
                    joined_to_prev: false,
                },
                RenderToken::Text("hello".to_string()),
            ]
        );
    }

    #[test]
    fn marks_joined_to_prev_on_chunked_long_url_and_preserves_copy_text() {
        let long_url = "https://example.com/very/long/path/segment/exceeding/28/graphemes";
        let msg = test_message(&format!("{long_url} ok"));
        let tokens = build_message_tokens(&msg, TokenizeOptions::default());
        let link_tokens: Vec<&RenderToken> = tokens
            .iter()
            .filter(|t| matches!(t, RenderToken::Link { .. }))
            .collect();
        assert!(link_tokens.len() >= 2);
        assert!(!link_tokens[0].joined_to_prev());
        for tok in &link_tokens[1..] {
            assert!(tok.joined_to_prev());
        }
        let rejoined: String = tokens.iter().map(|t| t.copy_text()).collect();
        assert_eq!(rejoined, format!("{long_url} ok"));
    }

    #[test]
    fn emote_copy_text_includes_alias_overlays_and_zero_space_flag() {
        let mut msg = test_message("z! KappaAlias Hat");
        msg.emotes = vec![
            EmoteOccurrence {
                id: "e1".to_string(),
                name: "Kappa".to_string(),
                image_url: "https://cdn/kappa.webp".to_string(),
                scale_urls: None,
                positions: vec![EmoteSpan { start: 3, end: 12 }],
                aspect_ratio: Some(1.0),
                source: Some(EmoteSource::SevenTv),
                provider: Some(EmoteProvider::SevenTv),
                animated: Some(false),
                zero_width: Some(false),
                modifier: Some(false),
            },
            EmoteOccurrence {
                id: "e2".to_string(),
                name: "Hat".to_string(),
                image_url: "https://cdn/hat.webp".to_string(),
                scale_urls: None,
                positions: vec![EmoteSpan { start: 14, end: 16 }],
                aspect_ratio: Some(1.0),
                source: Some(EmoteSource::SevenTv),
                provider: Some(EmoteProvider::SevenTv),
                animated: Some(false),
                zero_width: Some(true),
                modifier: Some(false),
            },
        ];
        let tokens = build_message_tokens(&msg, TokenizeOptions::default());
        assert_eq!(tokens.len(), 1);
        assert!(tokens[0].is_zero_space_emote());
        assert_eq!(tokens[0].copy_text(), "KappaAlias Hat");
    }
}
