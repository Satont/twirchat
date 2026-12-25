//! Emoji sequence rules: which characters combine into one image and which show as emoji by
//! default. Text layout uses them for columns and wrapping, the renderer to compose sequences.

use unicode_properties::{EmojiStatus, UnicodeEmoji};

/// Variation selector 15: requests text presentation.
pub const VS15: char = '\u{fe0e}';
/// Variation selector 16: requests emoji presentation.
pub const VS16: char = '\u{fe0f}';
/// Zero-width joiner: joins the emoji before and after it into one image.
pub const ZWJ: char = '\u{200d}';
/// Keycap: combines with a preceding digit, `#` or `*` into a key image.
pub const KEYCAP: char = '\u{20e3}';

/// Returns whether `c` shows as emoji by default (not `☺` or `✔`): `Emoji_Presentation`.
pub fn presentation(c: char) -> bool {
    // The first such character is U+231A.
    c >= '\u{231a}'
        && matches!(
            c.emoji_status(),
            EmojiStatus::EmojiPresentation
                | EmojiStatus::EmojiPresentationAndModifierBase
                | EmojiStatus::EmojiPresentationAndEmojiComponent
                | EmojiStatus::EmojiPresentationAndModifierAndEmojiComponent
        )
}

/// Returns whether `c` is a skin tone modifier (U+1F3FB to U+1F3FF).
pub fn modifier(c: char) -> bool {
    matches!(c, '\u{1f3fb}'..='\u{1f3ff}')
}

/// Returns whether `c` is a regional indicator (U+1F1E6 to U+1F1FF); two form a flag.
pub fn regional(c: char) -> bool {
    matches!(c, '\u{1f1e6}'..='\u{1f1ff}')
}

/// Tag characters, which spell regional flags.
fn tag(c: char) -> bool {
    matches!(c, '\u{e0020}'..='\u{e007f}')
}

fn keycap_base(c: char) -> bool {
    matches!(c, '0'..='9' | '#' | '*')
}

/// Returns whether `c` is an emoji other than a digit, `#` or `*`: it may follow a joiner.
fn emoji(c: char) -> bool {
    !c.is_ascii() && c.is_emoji_char()
}

/// Returns whether a skin tone may follow `c`.
fn modifier_base(c: char) -> bool {
    matches!(
        c.emoji_status(),
        EmojiStatus::EmojiModifierBase | EmojiStatus::EmojiPresentationAndModifierBase
    )
}

/// Whether a zero-width joiner may follow `c`.
fn ends_emoji(c: char) -> bool {
    presentation(c) || c == VS16 || modifier(c) || c == '\u{e007f}'
}

/// Returns whether `c` continues the emoji sequence after the two characters `before` it (farther
/// first, `None` when absent).
///
/// - A variation selector follows any visible character.
/// - A skin tone follows an emoji that takes one, or VS16.
/// - A keycap follows a digit, `#` or `*`, optionally with VS16 between.
/// - A tag character follows U+1F3F4 or another tag character.
/// - A zero-width joiner follows an emoji, and joins an emoji after it. Joiners in Indic scripts do
///   not count.
///
/// For regional indicator pairs see [`sequence_len`].
pub fn joined(before: (Option<char>, Option<char>), c: char) -> bool {
    let (Some(previous), earlier) = (before.1, before.0) else {
        return false;
    };
    // Everything that continues a sequence is at least ZWJ.
    if c < ZWJ {
        return false;
    }
    match c {
        VS15 | VS16 => !(previous.is_whitespace() || previous.is_control() || previous == ZWJ),
        ZWJ => ends_emoji(previous),
        KEYCAP => keycap_base(previous) || (previous == VS16 && earlier.is_some_and(keycap_base)),
        c if modifier(c) => modifier_base(previous) || previous == VS16,
        c if tag(c) => tag(previous) || previous == '\u{1f3f4}',
        c => previous == ZWJ && emoji(c) && earlier.is_some_and(ends_emoji),
    }
}

/// Returns the length in characters of the emoji sequence at the start of `chars`: 1 without a
/// multi-character sequence, 0 when empty.
pub fn sequence_len(chars: impl IntoIterator<Item = char>) -> usize {
    let mut chars = chars.into_iter();
    let Some(base) = chars.next() else {
        return 0;
    };
    if regional(base) {
        return 1 + usize::from(chars.next().is_some_and(regional));
    }
    let mut before = (None, Some(base));
    let mut len = 1;
    for c in chars {
        if !joined(before, c) {
            break;
        }
        before = (before.1, Some(c));
        len += 1;
    }
    len
}

/// Returns whether `c` right after `previous` may belong to the same emoji sequence.
///
/// A cheap filter: confirm a true result with [`sequence_len`] or [`joined`].
#[inline]
pub fn may_join(previous: char, c: char) -> bool {
    c >= ZWJ
        && (previous == ZWJ
            || matches!(c, VS15 | VS16 | ZWJ | KEYCAP)
            || modifier(c)
            || tag(c)
            || (regional(previous) && regional(c)))
}

/// Returns whether the sequence `unit` shows as emoji.
///
/// Sequences with VS15 show as text. ASCII is emoji only in a keycap.
pub fn presents_as_emoji(unit: &str) -> bool {
    let base = unit.chars().next().unwrap_or(' ');
    !unit.contains(VS15) && (!base.is_ascii() || unit.contains(KEYCAP))
}

/// Returns whether `c` is not drawn on its own within a sequence.
pub fn ignorable(c: char) -> bool {
    matches!(c, VS15 | VS16 | ZWJ) || tag(c)
}

/// One drawing unit of a text: a single character or an emoji sequence.
pub enum Unit<'a> {
    /// A single character.
    Char(char),
    /// An emoji sequence of several characters.
    Sequence(&'a str),
}

/// Splits `text` into drawing units.
pub fn units(text: &str) -> impl Iterator<Item = Unit<'_>> {
    indexed_units(text).map(|(_, unit)| unit)
}

/// Splits text into drawing units with their starting byte offsets.
pub(crate) fn indexed_units(text: &str) -> impl Iterator<Item = (usize, Unit<'_>)> {
    let mut chars = text.char_indices().peekable();
    std::iter::from_fn(move || {
        let (start, c) = chars.next()?;
        if !chars.peek().is_some_and(|&(_, next)| may_join(c, next)) {
            return Some((start, Unit::Char(c)));
        }
        let len = sequence_len(text[start..].chars());
        let mut end = start + c.len_utf8();
        for _ in 1..len {
            end += chars.next().map_or(0, |(_, c)| c.len_utf8());
        }
        let unit = match len {
            1 => Unit::Char(c),
            _ => Unit::Sequence(&text[start..end]),
        };
        Some((start, unit))
    })
}

#[cfg(test)]
mod tests;
