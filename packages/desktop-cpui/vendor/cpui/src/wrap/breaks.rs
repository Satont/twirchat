//! Where lines of a paragraph may break: the Unicode line breaking algorithm, with the strict rules
//! for Chinese and Japanese, which keep closing punctuation, small kana and the prolonged sound
//! mark off the start of a line.
//!
//! Thai, Lao, Khmer and Myanmar are written without spaces. Finding their words takes a dictionary
//! per language, about 1.1 MB in all, so it is behind the `word-break` feature; without it their
//! runs break only where a line is full.

use icu_segmenter::LineSegmenter;
use icu_segmenter::iterators::LineBreakIterator;
use icu_segmenter::options::LineBreakOptions;
use icu_segmenter::scaffold::Utf8;

/// The byte offsets in `paragraph` where a line may break, ascending, including its end and
/// possibly its start.
pub(super) fn breaks(paragraph: &str) -> Breaks<'_> {
    #[cfg(feature = "word-break")]
    if let Some(known) = dictionary::breaks(paragraph) {
        return Breaks::Known(known, 0);
    }
    Breaks::Rules(RULES.segment_str(paragraph))
}

/// The rules without dictionaries: they give no breaks within runs of the scripts above.
const RULES: icu_segmenter::LineSegmenterBorrowed<'static> =
    LineSegmenter::new_for_non_complex_scripts(LineBreakOptions::default());

pub(super) enum Breaks<'a> {
    Rules(LineBreakIterator<'static, 'a, Utf8>),
    /// Remembered offsets and the next one's index.
    #[cfg(feature = "word-break")]
    Known(std::rc::Rc<[u32]>, usize),
}

impl Iterator for Breaks<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        match self {
            Breaks::Rules(rules) => rules.next(),
            #[cfg(feature = "word-break")]
            Breaks::Known(known, at) => {
                let found = known.get(*at)?;
                *at += 1;
                Some(*found as usize)
            }
        }
    }
}

#[cfg(feature = "word-break")]
mod dictionary {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use icu_segmenter::LineSegmenter;
    use icu_segmenter::options::LineBreakOptions;

    /// Paragraphs remembered per thread, so that one shown every frame is segmented once.
    const REMEMBERED: usize = 256;

    /// Returns whether `c` belongs to a script written without spaces between words.
    fn spaceless(c: char) -> bool {
        matches!(c as u32,
            // Thai and Lao.
            0x0E00..0x0F00
            // Myanmar and its extensions.
            | 0x1000..0x10A0 | 0xA9E0..0xAA00 | 0xAA60..0xAA80
            // Khmer.
            | 0x1780..0x1800 | 0x19E0..0x1A00)
    }

    /// The breaks of a paragraph with such scripts, found with their dictionaries; `None` for
    /// other paragraphs, which the rules alone break.
    pub(super) fn breaks(paragraph: &str) -> Option<Rc<[u32]>> {
        // Every such character starts with one of these bytes in UTF-8: most text has neither.
        if !paragraph.bytes().any(|b| matches!(b, 0xE0 | 0xE1 | 0xEA))
            || !paragraph.chars().any(spaceless)
        {
            return None;
        }
        thread_local! {
            static SEGMENTER: icu_segmenter::LineSegmenterBorrowed<'static> =
                LineSegmenter::new_dictionary(LineBreakOptions::default());
            static KNOWN: RefCell<HashMap<Box<str>, Rc<[u32]>>> = RefCell::new(HashMap::new());
        }
        if let Some(known) = KNOWN.with_borrow(|known| known.get(paragraph).cloned()) {
            return Some(known);
        }
        let offsets: Rc<[u32]> = SEGMENTER
            .with(|segmenter| segmenter.segment_str(paragraph).map(|at| at as u32).collect());
        KNOWN.with_borrow_mut(|known| {
            if known.len() >= REMEMBERED {
                known.clear();
            }
            known.insert(paragraph.into(), Rc::clone(&offsets));
        });
        Some(offsets)
    }
}
