//! Font selection for punctuation with ambiguous East Asian width.

use std::ops::Range;

use crate::FontKind;
use crate::text::FontStyle;
use crate::text::font::Fonts;
use crate::text::unicode::{in_cjk_block, is_letter_or_digit, script};

/// Non-ASCII punctuation with East Asian Width A and Script Common in Unicode 17.
pub(super) fn contextual(c: char) -> bool {
    let code = c as u32;
    (0xA1..=0x203E).contains(&code)
        && matches!(
            code,
            0xA1 | 0xA7 | 0xB6..=0xB7 | 0xBF
                | 0x2010 | 0x2013..=0x2016 | 0x2018..=0x2019
                | 0x201C..=0x201D | 0x2020..=0x2022 | 0x2024..=0x2027
                | 0x2030 | 0x2032..=0x2033 | 0x2035 | 0x203B | 0x203E
        )
}

/// Han, kana, Hangul, Bopomofo, CJK symbols and full-width forms.
pub(super) fn is_cjk(c: char) -> bool {
    use harfrust::Script;
    let script = script(c);
    [
        Script::HAN,
        Script::HIRAGANA,
        Script::KATAKANA,
        Script::HANGUL,
        Script::BOPOMOFO,
    ]
    .contains(&script)
        || in_cjk_block(c)
        || matches!(c as u32, 0xFF01..=0xFF9F | 0xFFE0..=0xFFE6)
}

/// Maximum characters to look in either direction for a neighbour or matching quote.
const SCAN_LIMIT: usize = 256;

/// A slot, glyph and synthesized widening.
pub(crate) type Glyph = (u8, u16, u8);

fn line_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

fn cjk(c: char) -> bool {
    !c.is_ascii() && is_cjk(c)
}

fn letter_or_digit(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric();
    }
    is_letter_or_digit(c)
}

struct Neighbour {
    character: Option<char>,
    distance: usize,
    repeated: usize,
}

fn neighbour(chars: impl Iterator<Item = char>, mark: char) -> Neighbour {
    let mut distance = 0;
    let mut repeated = 0;
    for c in chars.take(SCAN_LIMIT) {
        distance += 1;
        if line_break(c) {
            return Neighbour {
                character: None,
                distance,
                repeated,
            };
        }
        if !contextual(c) && !c.is_whitespace() {
            return Neighbour {
                character: Some(c),
                distance,
                repeated,
            };
        }
        if c == mark && repeated == distance - 1 {
            repeated += 1;
        }
    }
    Neighbour {
        character: None,
        distance: distance + 1,
        repeated,
    }
}

/// Resolves contextual punctuation and shares decisions across repeated marks.
///
/// Both quotes of a pair find each other and decide from the same text, so they agree without
/// storing the decision.
pub(crate) struct PunctuationContext<'a> {
    text: &'a str,
    repeated: Range<usize>,
    repeated_glyph: Option<Glyph>,
}

impl<'a> PunctuationContext<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self {
            text,
            repeated: 0..0,
            repeated_glyph: None,
        }
    }

    fn apostrophe(&self, at: usize) -> bool {
        self.text[..at].chars().next_back().is_some_and(letter_or_digit)
            && self.text[at + '’'.len_utf8()..].chars().next().is_some_and(letter_or_digit)
    }

    fn mate(
        &self,
        chars: impl Iterator<Item = (usize, char)>,
        c: char,
        mate: char,
    ) -> Option<usize> {
        let mut depth = 0;
        for (at, near) in chars.take(SCAN_LIMIT) {
            if line_break(near) {
                break;
            }
            if near == '’' && (near == c || near == mate) && self.apostrophe(at) {
                continue;
            }
            if near == c {
                depth += 1;
            } else if near == mate {
                if depth == 0 {
                    return Some(at);
                }
                depth -= 1;
            }
        }
        None
    }

    /// Returns the font for punctuation `c` at byte `at`, or `None` for the first font with it.
    pub(super) fn glyph(
        &mut self,
        fonts: &mut Fonts,
        (kind, style): (FontKind, FontStyle),
        at: usize,
        c: char,
    ) -> Option<Glyph> {
        if self.repeated.contains(&at) {
            return self.repeated_glyph;
        }
        let end = at + c.len_utf8();
        let before = self.text[..at].chars().rev();
        let after = self.text[end..].chars();
        let mut from_font = |near, mark, other: Option<char>| {
            let (slot, id, widen) = if style.step == 0 {
                let (slot, id) = fonts.resolve(kind, style.italic, near);
                (slot, id, 0)
            } else {
                fonts.resolve_weighted(kind, style.step, style.italic, near)
            };
            if id == 0 {
                return None;
            }
            let face = fonts.face(slot)?;
            let glyph = face.glyph(mark);
            (glyph != 0 && other.is_none_or(|other| face.glyph(other) != 0))
                .then_some((slot, glyph, widen))
        };
        let quote = match c {
            '‘' => Some(('’', true)),
            '“' => Some(('”', true)),
            '’' if !self.apostrophe(at) => Some(('‘', false)),
            '”' => Some(('“', false)),
            _ => None,
        };
        if let Some((other, opening)) = quote {
            let mate = if opening {
                self.mate(
                    self.text[end..].char_indices().map(|(i, c)| (end + i, c)),
                    c,
                    other,
                )
            } else {
                self.mate(self.text[..at].char_indices().rev(), c, other)
            };
            if let Some(mate) = mate {
                let (left, inside, right) = if opening {
                    (at, end..mate, mate + other.len_utf8())
                } else {
                    (mate, mate + other.len_utf8()..at, end)
                };
                let outer = [
                    neighbour(self.text[..left].chars().rev(), c).character,
                    neighbour(self.text[right..].chars(), c).character,
                ];
                let mut select = |near| from_font(near, c, Some(other));
                return if outer == [None, None] {
                    self.text[inside].chars().filter(|&near| cjk(near)).find_map(&mut select)
                } else {
                    outer.into_iter().flatten().filter(|&near| cjk(near)).find_map(select)
                };
            }
            let neighbours = (
                neighbour(before, c).character,
                neighbour(after, c).character,
            );
            let near = if opening {
                neighbours.0.or(neighbours.1)
            } else {
                neighbours.1.or(neighbours.0)
            };
            return near.filter(|&near| cjk(near)).and_then(|near| from_font(near, c, None));
        }

        let before = neighbour(before, c);
        let after = neighbour(after, c);
        let repeated =
            matches!(c, '–' | '—' | '―' | '‥' | '…') && (before.repeated > 0 || after.repeated > 0);
        let any_cjk = repeated || matches!(c, '·' | '‧');
        let glyph = if !any_cjk
            && [before.character, after.character].into_iter().flatten().any(|c| !cjk(c))
        {
            None
        } else {
            [before.character, after.character]
                .into_iter()
                .flatten()
                .filter(|&near| cjk(near))
                .find_map(|near| from_font(near, c, None))
        };
        // A later copy can reuse the decision while both searches reach the same boundaries.
        if after.distance <= SCAN_LIMIT && after.repeated > 0 {
            let extra = after.repeated.min(SCAN_LIMIT.saturating_sub(before.distance));
            self.repeated = at..end + extra * c.len_utf8();
            self.repeated_glyph = glyph;
        }
        glyph
    }
}
