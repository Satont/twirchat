//! Input editing by grapheme cluster, with word movement by Unicode word boundaries, and the undo
//! history of an input.

use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::time::Duration;

use unicode_segmentation::UnicodeSegmentation;

use crate::id::FxHasher;
use crate::platform::Instant;

/// Where a caret is drawn when its byte index has more than one place on screen: against the
/// character on one side where its two neighbors are drawn apart, as where right-to-left and
/// left-to-right text meet, and on either row where a soft wrap shares it between two. Two
/// indices can also share one place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Affinity {
    /// Against the character before it, as after typing.
    #[default]
    Before,
    /// Against the character after it.
    After,
    /// At the end of the row before, where a soft wrap shares the index with the next row and a
    /// caret is otherwise drawn at the start of that row.
    RowEnd,
}

/// A selection from `anchor` to `caret`, in byte indices; empty if equal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Cursor {
    /// Where movement and typing happen.
    pub(crate) caret: usize,
    /// The other end.
    pub(crate) anchor: usize,
    /// Where the caret is drawn; typing and deleting depend on `caret` alone.
    pub(crate) affinity: Affinity,
}

impl Cursor {
    pub(crate) fn at(pos: usize) -> Cursor {
        Cursor {
            caret: pos,
            anchor: pos,
            affinity: Affinity::Before,
        }
    }

    /// Selects from `anchor` to `caret`.
    pub(crate) fn span(anchor: usize, caret: usize) -> Cursor {
        Cursor {
            caret,
            anchor,
            affinity: Affinity::Before,
        }
    }

    /// Selects all of `text`, with the caret at its end.
    pub(crate) fn all(text: &str) -> Cursor {
        Cursor::span(0, text.len())
    }

    pub(crate) fn selection(self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    pub(crate) fn has_selection(self) -> bool {
        self.caret != self.anchor
    }

    /// `extend` keeps the anchor.
    pub(crate) fn move_to(&mut self, pos: usize, extend: bool) {
        self.move_to_side(pos, Affinity::Before, extend);
    }

    /// Same, drawing the caret against the character on the `affinity` side.
    pub(crate) fn move_to_side(&mut self, pos: usize, affinity: Affinity, extend: bool) {
        (self.caret, self.affinity) = (pos, affinity);
        if !extend {
            self.anchor = pos;
        }
    }

    /// Clamps both ends to `text` and char boundaries after outside changes.
    pub(crate) fn clamp(self, text: &str) -> Cursor {
        let fit = |mut pos: usize| {
            pos = pos.min(text.len());
            while !text.is_char_boundary(pos) {
                pos -= 1;
            }
            pos
        };
        Cursor {
            caret: fit(self.caret),
            anchor: fit(self.anchor),
            affinity: self.affinity,
        }
    }
}

/// What Backspace deletes: the selection, or the grapheme before the caret.
pub(crate) fn backward(text: &str, cursor: Cursor) -> Range<usize> {
    match cursor.has_selection() {
        true => cursor.selection(),
        false => prev_grapheme(text, cursor.caret)..cursor.caret,
    }
}

/// What Delete deletes: the selection, or the grapheme after the caret.
pub(crate) fn forward(text: &str, cursor: Cursor) -> Range<usize> {
    match cursor.has_selection() {
        true => cursor.selection(),
        false => cursor.caret..next_grapheme(text, cursor.caret),
    }
}

/// What WordBackspace deletes: the selection, or from the start of the previous word to the caret.
pub(crate) fn backward_word(text: &str, cursor: Cursor) -> Range<usize> {
    match cursor.has_selection() {
        true => cursor.selection(),
        false => prev_word(text, cursor.caret)..cursor.caret,
    }
}

/// What WordDelete deletes: the selection, or from the caret to the end of the next word.
pub(crate) fn forward_word(text: &str, cursor: Cursor) -> Range<usize> {
    match cursor.has_selection() {
        true => cursor.selection(),
        false => cursor.caret..next_word(text, cursor.caret),
    }
}

/// How an edit joins the undo step before it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Join {
    /// Typing, which joins typing that ended where it starts.
    Typing,
    /// Backspace and Delete, which join deleting that ended where they start.
    Deleting,
    /// A step of its own: a paste, a cut, or text replaced as a whole.
    Never,
}

/// Edits of one kind closer together than this undo as one step.
const JOIN: Duration = Duration::from_secs(1);

/// Undo steps kept; the oldest go first.
const STEPS: usize = 100;

/// An undoable change: `removed` replaced by `inserted` at byte `at`.
struct Step {
    at: usize,
    removed: String,
    inserted: String,
    join: Join,
    /// The selection before the change and after it.
    before: Cursor,
    after: Cursor,
}

/// The undo and redo steps of one text, holding only the text each step changed.
#[derive(Default)]
pub(crate) struct History {
    steps: VecDeque<Step>,
    /// The steps before this index are done; the rest were undone and can be redone.
    done: usize,
    /// When the last step was made or extended; none after undo and redo, which nothing joins.
    last: Option<Instant>,
    /// A hash of the text as the history last left it, to tell when it was replaced from outside.
    text: u64,
}

impl History {
    /// Replaces `range` of `text` with `insert`, puts the caret after it and records the change.
    pub(crate) fn replace(
        &mut self,
        text: &mut String,
        cursor: &mut Cursor,
        range: Range<usize>,
        insert: &str,
        join: Join,
        now: Instant,
    ) {
        self.sync(text);
        let after = Cursor::at(range.start + insert.len());
        let removed = &text[range.clone()];
        self.steps.truncate(self.done);
        let last = self.steps.back_mut().filter(|step| {
            join != Join::Never
                && step.join == join
                && step.after.selection() == cursor.selection()
                && self.last.is_some_and(|last| now.saturating_duration_since(last) < JOIN)
        });
        match last {
            // Typing continues where the step's text ends.
            Some(step) if join == Join::Typing => step.inserted.push_str(insert),
            // Backspace deletes before the step's start; Delete deletes from it.
            Some(step) if range.end == step.at => {
                step.removed.insert_str(0, removed);
                step.at = range.start;
            }
            Some(step) => step.removed.push_str(removed),
            None => {
                if self.steps.len() == STEPS {
                    self.steps.pop_front();
                }
                self.steps.push_back(Step {
                    at: range.start,
                    removed: removed.to_owned(),
                    inserted: insert.to_owned(),
                    join,
                    before: *cursor,
                    after,
                });
            }
        }
        if let Some(step) = self.steps.back_mut() {
            step.after = after;
        }
        self.done = self.steps.len();
        text.replace_range(range, insert);
        *cursor = after;
        self.last = Some(now);
        self.text = hash(text);
    }

    /// Undoes the last step done; false if there is none.
    pub(crate) fn undo(&mut self, text: &mut String, cursor: &mut Cursor) -> bool {
        self.sync(text);
        let Some(step) = self.done.checked_sub(1).map(|at| &self.steps[at]) else {
            return false;
        };
        text.replace_range(step.at..step.at + step.inserted.len(), &step.removed);
        *cursor = step.before;
        self.done -= 1;
        self.moved(text);
        true
    }

    /// Does the last step undone again; false if there is none.
    pub(crate) fn redo(&mut self, text: &mut String, cursor: &mut Cursor) -> bool {
        self.sync(text);
        let Some(step) = self.steps.get(self.done) else {
            return false;
        };
        text.replace_range(step.at..step.at + step.removed.len(), &step.inserted);
        *cursor = step.after;
        self.done += 1;
        self.moved(text);
        true
    }

    /// Forgets the steps if the text is no longer as they left it: replaced by the application.
    fn sync(&mut self, text: &str) {
        if !self.steps.is_empty() && hash(text) != self.text {
            *self = History::default();
        }
    }

    fn moved(&mut self, text: &str) {
        self.last = None;
        self.text = hash(text);
    }
}

/// Tells a text from another: run over the whole text at every edit, so the fast hash.
fn hash(text: &str) -> u64 {
    let mut hasher = FxHasher::default();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Returns 0 at the start.
pub(crate) fn prev_grapheme(text: &str, pos: usize) -> usize {
    text[..pos].grapheme_indices(true).next_back().map_or(0, |(at, _)| at)
}

/// Returns the length at the end.
pub(crate) fn next_grapheme(text: &str, pos: usize) -> usize {
    pos + text[pos..].graphemes(true).next().map_or(0, str::len)
}

/// Has letters or digits (including CJK).
fn is_word(segment: &str) -> bool {
    segment.chars().any(char::is_alphanumeric)
}

/// Start of the previous word, skipping spaces and punctuation.
pub(crate) fn prev_word(text: &str, pos: usize) -> usize {
    text[..pos]
        .split_word_bound_indices()
        .rev()
        .find(|(_, w)| is_word(w))
        .map_or(0, |(at, _)| at)
}

/// End of the next word.
pub(crate) fn next_word(text: &str, pos: usize) -> usize {
    text[pos..]
        .split_word_bound_indices()
        .find(|(_, w)| is_word(w))
        .map_or(text.len(), |(at, w)| pos + at + w.len())
}

/// The word at `pos` (double click); the last word at the end.
pub(crate) fn word_at(text: &str, pos: usize) -> Range<usize> {
    let mut last = 0..0;
    for (at, w) in text.split_word_bound_indices() {
        last = at..at + w.len();
        if pos < at + w.len() {
            break;
        }
    }
    last
}

#[cfg(test)]
mod tests;
