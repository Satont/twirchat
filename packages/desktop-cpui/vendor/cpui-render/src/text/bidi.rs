//! The directions of paragraphs: the embedding level of each of their bytes, resolved once for
//! all their rows.
//!
//! A row of a paragraph takes the directions the rest of it gives its letters, so a wrapped
//! paragraph has to be resolved as a whole before any of its rows is shaped. The levels are kept
//! of the paragraphs read last, so that a settled frame neither resolves nor allocates them again.

use std::ops::Range;

use unicode_bidi::{BidiInfo, Level};

use crate::Direction;

/// Paragraphs whose levels are kept, the least recently read replaced first: those of a screen
/// of wrapped text, so that a settled frame resolves none of them again.
const PARAGRAPHS: usize = 256;

/// The embedding levels of the paragraphs read last.
#[derive(Default)]
pub(crate) struct Bidi {
    entries: Vec<Entry>,
    /// The frame being drawn, for replacing the entry read longest ago.
    frame: u64,
    /// The entry read last, checked first so rows of one paragraph avoid scanning `entries`.
    last: Option<usize>,
}

struct Entry {
    text: Box<str>,
    dir: Direction,
    /// The embedding level of each byte.
    levels: Vec<Level>,
    /// The frame it was last read in.
    read: u64,
}

impl Entry {
    /// Whether this entry holds the levels of `text` in `dir`.
    fn matches(&self, text: &str, dir: Direction) -> bool {
        self.dir == dir && self.text.as_ref() == text
    }
}

impl Bidi {
    /// Advances the frame counter used to choose which entry to evict when the cache is full.
    pub(crate) fn new_frame(&mut self) {
        self.frame += 1;
    }

    /// Fills `out` with the embedding level of each byte of `range` of the paragraph `text`.
    ///
    /// Whitespace ending the row takes the paragraph's level, as rule L1 of UAX#9 asks of a line.
    pub(crate) fn row(
        &mut self,
        text: &str,
        dir: Direction,
        range: Range<usize>,
        out: &mut Vec<Level>,
    ) {
        let entry = self.entry(text, dir);
        out.clear();
        out.extend_from_slice(&self.entries[entry].levels[range.clone()]);
        let ink = text[range.clone()].trim_end_matches(char::is_whitespace).len();
        out[ink..].fill(Self::level(dir));
    }

    /// The entry of the paragraph `text`, resolved if it was not kept. Paragraphs are matched by
    /// content, as a buffer can hold another at the same address.
    fn entry(&mut self, text: &str, dir: Direction) -> usize {
        let frame = self.frame;
        if let Some(entry) = self.last
            && let Some(kept) = self.entries.get_mut(entry)
            && kept.matches(text, dir)
        {
            kept.read = frame;
            return entry;
        }
        let entry = match self.entries.iter().position(|entry| entry.matches(text, dir)) {
            Some(entry) => entry,
            None => {
                let levels = BidiInfo::new(text, Some(Self::level(dir))).levels;
                self.insert(text, dir, levels)
            }
        };
        self.entries[entry].read = frame;
        self.last = Some(entry);
        entry
    }

    /// Keeps the levels of a paragraph, replacing the one read longest ago.
    fn insert(&mut self, text: &str, dir: Direction, levels: Vec<Level>) -> usize {
        let entry = Entry {
            text: text.into(),
            dir,
            levels,
            read: self.frame,
        };
        if self.entries.len() < PARAGRAPHS {
            self.entries.push(entry);
            return self.entries.len() - 1;
        }
        let oldest = self
            .entries
            .iter()
            .enumerate()
            .min_by_key(|&(_, entry)| entry.read)
            .map_or(0, |(at, _)| at);
        self.entries[oldest] = entry;
        oldest
    }

    fn level(dir: Direction) -> Level {
        match dir {
            Direction::Ltr => Level::ltr(),
            Direction::Rtl => Level::rtl(),
        }
    }
}
