//! Punctuation squeezing: removes surplus blank between adjacent full-width punctuation marks.
//!
//! The blank half is judged from the glyph outline, as it varies by font: periods and commas are
//! centered in Traditional Chinese fonts, colons in Japanese ones, and centered glyphs are not
//! squeezed. Only full-width glyphs qualify.
//!
//! If the first mark's blank is on the right and the second has any blank half, the first loses
//! its right half (`。」`, `）（`). If both are on the left, the second loses its left half
//! (`（「`). Squeezing stays within a line and skips right-to-left runs.

use crate::FontKind;
use crate::text::FontStyle;
use crate::text::glyphs::{ADVANCE_CACHE_ENTRIES, GlyphCache};
use crate::text::punctuation::PunctuationContext;

/// Which half of a full-width mark is blank.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Blank {
    /// As in Simplified Chinese opening brackets.
    Left,
    /// As in Simplified Chinese periods and closing brackets.
    Right,
    /// Centered or filled.
    Neither,
}

/// Squeeze between two adjacent marks; see [`GlyphCache::trim`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Trim {
    /// How far the second character moves back, in logical pixels.
    pub(crate) width: f32,
    /// Whether the first character's right blank is removed, which moves the caret boundary back;
    /// otherwise the second's left blank goes and the boundary stays.
    pub(crate) first: bool,
}

/// Prefilters characters that may be squeezed: CJK and full-width punctuation and curly quotes.
pub fn candidate(c: char) -> bool {
    matches!(c as u32,
        0x2018..=0x201F | 0x3001..=0x303F | 0xFF01..=0xFF0F | 0xFF1A..=0xFF1F
        | 0xFF3B..=0xFF3D | 0xFF5B..=0xFF65)
}

/// Classifies the blank half from the ink extent `ink` and `advance`, in the same unit.
///
/// A half is blank if ink stays within 6% of the advance past the midline.
pub(crate) fn blank_of(ink: (f32, f32), advance: f32) -> Blank {
    let (mid, slack) = (advance / 2.0, advance * 0.06);
    if ink.1 <= mid + slack {
        Blank::Right
    } else if ink.0 >= mid - slack {
        Blank::Left
    } else {
        Blank::Neither
    }
}

/// Minimum advance, relative to font size, of a full-width glyph.
const FULL_WIDTH: f32 = 0.9;

/// A punctuation glyph's slot, ID and advance in logical pixels.
pub(crate) type Mark = (u8, u16, f32);

impl GlyphCache {
    /// Returns the squeeze between adjacent marks using their drawn glyphs.
    #[inline]
    pub(crate) fn trim(
        &mut self,
        size: f32,
        first: Option<Mark>,
        second: Option<Mark>,
    ) -> Option<Trim> {
        let ((a_slot, a_glyph, a_width), (b_slot, b_glyph, b_width)) = first.zip(second)?;
        if a_width < size * FULL_WIDTH || b_width < size * FULL_WIDTH {
            return None;
        }
        let half = size / 2.0;
        match (
            self.blank(a_slot, a_glyph, size),
            self.blank(b_slot, b_glyph, size),
        ) {
            (Blank::Right, Blank::Left | Blank::Right) => Some(Trim {
                width: half,
                first: true,
            }),
            (Blank::Left, Blank::Left) => Some(Trim {
                width: half,
                first: false,
            }),
            _ => None,
        }
    }

    /// Returns the squeeze at a boundary in per-character text.
    pub(super) fn trim_at(
        &mut self,
        face: (FontKind, FontStyle, f32),
        context: &mut PunctuationContext<'_>,
        text: &str,
        index: usize,
    ) -> Option<Trim> {
        let a = text[..index].chars().next_back()?;
        let b = text[index..].chars().next()?;
        if !candidate(a) || !candidate(b) {
            return None;
        }
        let a = self.lookup_run(face, context, index - a.len_utf8(), a).mark(a);
        let b = self.lookup_run(face, context, index, b).mark(b);
        self.trim(face.2, a, b)
    }

    fn blank(&mut self, slot: u8, glyph: u16, size: f32) -> Blank {
        let optical = self.optical(slot, size);
        let Some(face) = self.fonts.face(slot) else {
            return Blank::Neither;
        };
        let key = (slot, glyph, optical);
        if let Some(&found) = self.blanks.get(&key) {
            return found;
        }
        if self.blanks.len() >= ADVANCE_CACHE_ENTRIES {
            self.blanks.clear();
        }
        let font = face.at(optical);
        let metrics = font.glyph_metrics();
        let units = face.units_per_em();
        let advance = metrics.h_advance(glyph.into()) / units;
        let ink = match &face.system {
            Some(system) => system.ink_x(glyph),
            None => metrics
                .extents(glyph.into())
                .filter(|ink| ink.width > 0.0)
                .map(|ink| (ink.x_bearing / units, (ink.x_bearing + ink.width) / units)),
        };
        let found = ink.map_or(Blank::Neither, |ink| blank_of(ink, advance));
        self.blanks.insert(key, found);
        found
    }
}

#[cfg(test)]
mod tests;
