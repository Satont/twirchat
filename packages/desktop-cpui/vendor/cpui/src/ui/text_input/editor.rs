//! Editing a text input: where characters are, and what the pointer, touch and keys do to the
//! text and its caret.

use std::borrow::Cow;
use std::cell::RefCell;
use std::ops::Range;

use cpui_render::{Color, Direction, Font, Rect, Renderer};
use unicode_bidi::BidiClass;
use unicode_segmentation::UnicodeSegmentation as _;

use crate::context::Context;
use crate::context::EditCommand;
use crate::context::touch::move_end;
use crate::edit::{self, Affinity, Cursor, History, Join};
use crate::element::Content;
use crate::id::Id;
use crate::input::Key;
use crate::ui::{Response, Ui};
use crate::wrap::Wrapped;

pub(super) const DOT: &str = "•";

/// The room the caret takes after its position.
pub(super) const CARET: f32 = 2.0;

/// Runs `f` on one dot per character of `value`. The dots are kept between calls, so a value
/// that stays allocates nothing, unless it is longer than any password.
// Clippy asks for the `const` that is there when it builds for Android.
#[allow(clippy::missing_const_for_thread_local)]
pub(super) fn masked<R>(value: &str, f: impl FnOnce(&str) -> R) -> R {
    const KEPT: usize = 4096;
    thread_local! {
        static DOTS: RefCell<String> = const { RefCell::new(String::new()) };
    }
    let len = value.chars().count() * DOT.len();
    if len > KEPT {
        return f(&DOT.repeat(len / DOT.len()));
    }
    DOTS.with_borrow_mut(|dots| {
        while dots.len() < len {
            dots.push_str(DOT);
        }
    });
    DOTS.with_borrow(|dots| f(&dots[..len]))
}

/// Whether `text[start..end]` is drawn in bidi order: in a right-to-left paragraph, or with
/// right-to-left letters. Elsewhere visual and logical order agree.
fn bidi(text: &str, (start, end): (usize, usize)) -> bool {
    let line = &text[start..end];
    crate::wrap::paragraph_dir(text, start).is_rtl()
        || (!line.is_ascii()
            && line.chars().any(|c| {
                matches!(
                    unicode_bidi::bidi_class(c),
                    BidiClass::R | BidiClass::AL | BidiClass::RLE | BidiClass::RLO | BidiClass::RLI
                )
            }))
}

pub(super) struct Layout<'r> {
    pub(super) renderer: &'r Renderer,
    pub(super) size: f32,
    pub(super) advance: f32,
    /// Width of the text area a line is placed in, in logical pixels.
    pub(super) area_width: f32,
    /// Measured as dots; positions remain byte positions in the real text.
    pub(super) password: bool,
    /// In the monospace font.
    pub(super) mono: bool,
}

impl Layout<'_> {
    pub(super) fn width(&self, s: &str) -> f32 {
        self.renderer.font_system().measure(self.face(), s)
    }

    /// The line `pos` is on: the last one starting at or before it.
    pub(super) fn line_of(lines: &[(usize, usize)], pos: usize) -> usize {
        lines.partition_point(|&(start, _)| start <= pos).saturating_sub(1)
    }

    /// The row a caret at `pos` is drawn on, where a soft wrap shares `pos` between two rows: the
    /// earlier one for an `affinity` of `RowEnd`, otherwise the later one as `line_of`.
    pub(super) fn row_of(lines: &[(usize, usize)], pos: usize, affinity: Affinity) -> usize {
        let row = Self::line_of(lines, pos);
        match affinity == Affinity::RowEnd && row > 0 && lines[row - 1].1 == pos {
            true => row - 1,
            false => row,
        }
    }

    pub(super) fn face(&self) -> Font {
        match self.mono {
            true => Font::mono(self.size),
            false => Font::ui(self.size),
        }
    }

    pub(super) fn shown_width(&self, text: &str) -> f32 {
        if self.password {
            masked(text, |dots| self.width(dots))
        } else {
            self.width(text)
        }
    }

    /// How far `line`, drawn in `dir`, is inset from the text area's left edge: nothing running
    /// left to right, and the room its line leaves when it runs right to left.
    fn align_left(&self, line: &str, dir: Direction) -> f32 {
        if !dir.is_rtl() {
            return 0.0;
        }
        let used = self.renderer.font_system().measure_line(self.face(), line, dir);
        crate::wrap::align_offset(
            crate::style::Align::Start,
            (self.area_width - used).max(0.0),
            dir,
        )
    }

    /// Moves to the next visual grapheme or word in the direction of the key, from `pos` drawn
    /// against its `affinity` side. Returns the new position and the side its caret is drawn
    /// against.
    fn horizontal(
        &self,
        text: &str,
        lines: &[(usize, usize)],
        (pos, affinity): (usize, Affinity),
        right: bool,
        word: bool,
    ) -> (usize, Affinity) {
        let mut row = Self::row_of(lines, pos, affinity);
        // A row drawn in logical order moves logically, as long as the caret stays on it or lands
        // on another such row; otherwise it must enter that row by its painted edge.
        let visual = |row: usize| bidi(text, lines[row]);
        if self.password || !visual(row) {
            let next = match (right, word) {
                (true, true) => edit::next_word(text, pos),
                (false, true) => edit::prev_word(text, pos),
                (true, false) => edit::next_grapheme(text, pos),
                (false, false) => edit::prev_grapheme(text, pos),
            };
            let landed = Self::line_of(lines, next);
            if self.password || landed == row || !visual(landed) {
                return (next, Affinity::Before);
            }
        }

        // Whether a line break, not a soft wrap, separates row `r` from the next.
        let broken = |r: usize| text[lines[r].1..lines[r + 1].0].contains(['\n', '\r']);
        // The first and last rows of the paragraph row `r` is in.
        let paragraph = |r: usize| {
            let (mut first, mut last) = (r, r);
            while first > 0 && !broken(first - 1) {
                first -= 1;
            }
            while last + 1 < lines.len() && !broken(last) {
                last += 1;
            }
            (first, last)
        };
        // Right moves down the text when the text starts left to right, and up otherwise.
        let ahead = right != crate::wrap::paragraph_dir(text, 0).is_rtl();
        // On the caret's row, start from where it is painted; on the next rows, from the edge
        // the caret enters by, so that the nearest stop is the one painted closest to that edge.
        let mut from = None;
        loop {
            let (start, end) = lines[row];
            let line = &text[start..end];
            let dir = crate::wrap::paragraph_dir(text, start);
            let at = pos.clamp(start, end) - start;
            let x = from.unwrap_or_else(|| self.caret_x(line, dir, at, affinity));
            // A soft wrap shares its offset between two rows, and the caret there is painted on
            // the following one, wherever that row's bidi order puts it: reach it only by entering
            // that row. Nor does entering a row land on the caret's own offset.
            let shared = lines.get(row + 1).is_some_and(|next| next.0 == end);
            let skip =
                |i: usize| (shared && i == line.len()) || (from.is_some() && start + i == pos);
            if let Some((next, side)) = self.visual_neighbor(line, dir, x, right, word, skip) {
                return (start + next, side);
            }
            // An empty line has no stops to compare but its start.
            if from.is_some() && line.is_empty() && start != pos {
                return (start, Affinity::Before);
            }
            // Within a paragraph the key goes on to the row its direction leads to.
            let down = right != dir.is_rtl();
            let within = if down {
                (row + 1 < lines.len() && !broken(row)).then(|| row + 1)
            } else {
                (row > 0 && !broken(row - 1)).then(|| row - 1)
            };
            row = match within {
                Some(next) => next,
                // At the paragraph's end it moves to the next paragraph in the text's direction,
                // whatever that paragraph's own direction, so paragraphs of both directions
                // cannot send the caret back and forth. It enters by the end from which the key
                // crosses that paragraph.
                None => {
                    let (first, last) = paragraph(row);
                    let next = if ahead {
                        Some(last + 1)
                    } else {
                        first.checked_sub(1)
                    };
                    let Some(next) = next.filter(|&next| next < lines.len()) else {
                        return (pos, affinity);
                    };
                    let (first, last) = paragraph(next);
                    let dir = crate::wrap::paragraph_dir(text, lines[next].0);
                    if right != dir.is_rtl() { first } else { last }
                }
            };
            from = Some(if right {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            });
        }
    }

    /// The stop nearest `from` in the direction of the key, and the side its caret is drawn
    /// against.
    ///
    /// Each boundary of `line` is a stop against the character before it and one against the
    /// character after it. They are drawn apart where those characters are, as where the
    /// direction changes, and there every place on screen is a stop. Where two stops share a
    /// place, the key stops against the character it just crossed, on that character's far side.
    fn visual_neighbor(
        &self,
        line: &str,
        dir: Direction,
        from: f32,
        right: bool,
        word: bool,
        skip: impl Fn(usize) -> bool,
    ) -> Option<(usize, Affinity)> {
        const SAME: f32 = 1.0 / 1024.0;
        let fonts = self.renderer.font_system();
        let mut stops = if word {
            let mut stops = vec![0];
            stops.extend(
                line.split_word_bound_indices()
                    .filter(|(_, part)| part.chars().any(char::is_alphanumeric))
                    .map(|(i, part)| {
                        if right != Direction::of(part).is_rtl() {
                            i + part.len()
                        } else {
                            i
                        }
                    }),
            );
            stops.sort_unstable();
            stops.dedup();
            stops
        } else {
            line.grapheme_indices(true).map(|(i, _)| i).collect()
        };
        stops.push(line.len());
        stops.retain(|&i| !skip(i));
        // The nearest stop: its x, whether it is on the far side of its character, and itself.
        let mut best: Option<(f32, bool, usize, Affinity)> = None;
        fonts.clusters(self.face(), line, dir, |cluster| {
            let (a, b) = (cluster.range.start, cluster.range.end);
            let first = stops.partition_point(|&i| i < a);
            let last = stops.partition_point(|&i| i <= b);
            let count = line[a..b].graphemes(true).count().max(1);
            for &i in &stops[first..last] {
                // A cluster's start is against it, its end and inner boundaries before them.
                let side = if i == a && a < b {
                    Affinity::After
                } else {
                    Affinity::Before
                };
                // Split it as the shaper does, by grapheme cluster, so a caret inside a
                // multi-codepoint cluster lands where the cluster's own edge puts it.
                let fraction = line[a..i].graphemes(true).count() as f32 / count as f32;
                let fraction = if cluster.rtl {
                    1.0 - fraction
                } else {
                    fraction
                };
                let x = cluster.x + cluster.width * fraction;
                if (if right { x - from } else { from - x }) <= SAME {
                    continue;
                }
                let far = if right {
                    x >= cluster.x + cluster.width - SAME
                } else {
                    x <= cluster.x + SAME
                };
                let better = best.is_none_or(|(best_x, best_far, ..)| {
                    let nearer = if right {
                        x < best_x - SAME
                    } else {
                        x > best_x + SAME
                    };
                    nearer || ((x - best_x).abs() <= SAME && far && !best_far)
                });
                if better {
                    best = Some((x, far, i, side));
                }
            }
        });
        best.map(|(.., i, side)| (i, side))
    }

    /// The caret x at byte `at` of `line`, drawn against its `affinity` side.
    fn caret_x(&self, line: &str, dir: Direction, at: usize, affinity: Affinity) -> f32 {
        let fonts = self.renderer.font_system();
        if affinity == Affinity::After && at < line.len() {
            let mut after = None;
            fonts.clusters(self.face(), line, dir, |cluster| {
                if cluster.range.start == at {
                    after = Some(match cluster.rtl {
                        true => cluster.x + cluster.width,
                        false => cluster.x,
                    });
                }
            });
            if let Some(x) = after {
                return x;
            }
        }
        fonts.caret_x(self.face(), line, dir, at)
    }

    /// The position of `pos`, drawn against its `affinity` side, from the text area's top left,
    /// before scrolling.
    pub(super) fn point(
        &self,
        text: &str,
        lines: &[(usize, usize)],
        (pos, affinity): (usize, Affinity),
    ) -> (f32, f32) {
        if self.password {
            let at = text[..pos.min(text.len())].chars().count() * DOT.len();
            let fonts = self.renderer.font_system();
            let x = masked(text, |dots| {
                fonts.caret_x(self.face(), dots, crate::wrap::paragraph_dir(dots, 0), at)
            });
            return (x, 0.0);
        }
        let i = Self::row_of(lines, pos, affinity);
        let (start, end) = lines[i];
        let dir = crate::wrap::paragraph_dir(text, start);
        let at = pos.clamp(start, end) - start;
        let line = &text[start..end];
        let left = self.align_left(line, dir);
        (
            left + self.caret_x(line, dir, at, affinity),
            i as f32 * self.advance,
        )
    }

    /// The byte position nearest `(x, y)`, from the text area's top left, before scrolling, and
    /// the side whose caret is drawn nearer.
    pub(super) fn offset(
        &self,
        text: &str,
        lines: &[(usize, usize)],
        (x, y): (f32, f32),
    ) -> (usize, Affinity) {
        if self.password {
            let fonts = self.renderer.font_system();
            let dot = masked(text, |dots| {
                fonts.index_at(self.face(), dots, crate::wrap::paragraph_dir(dots, 0), x)
            }) / DOT.len();
            let pos = text.char_indices().nth(dot).map_or(text.len(), |(i, _)| i);
            return (pos, Affinity::Before);
        }
        let i = ((y / self.advance).floor().max(0.0) as usize).min(lines.len() - 1);
        let (start, end) = lines[i];
        let (line, dir) = (&text[start..end], crate::wrap::paragraph_dir(text, start));
        // A right-to-left line is drawn inset from the left edge; measure from where it starts.
        let x = x - self.align_left(line, dir);
        let at = self.renderer.font_system().index_at(self.face(), line, dir, x);
        // Past the end of a row that a soft wrap continues, the caret stays on that row.
        let wrapped = at == line.len() && lines.get(i + 1).is_some_and(|next| next.0 == end);
        // Where the direction changes, the position nearest `x` may be drawn against the
        // character after it.
        let side = if wrapped {
            Affinity::RowEnd
        } else if bidi(text, (start, end)) {
            let before = self.caret_x(line, dir, at, Affinity::Before);
            let after = self.caret_x(line, dir, at, Affinity::After);
            if (x - after).abs() < (x - before).abs() {
                Affinity::After
            } else {
                Affinity::Before
            }
        } else {
            Affinity::Before
        };
        (start + at, side)
    }
}

/// Returns `text` as typed or pasted into the input: line breaks become spaces in a single line.
fn flatten(text: &str, multiline: bool) -> Cow<'_, str> {
    if multiline || !text.contains(['\n', '\r']) {
        text.into()
    } else {
        text.replace(['\n', '\r'], " ").into()
    }
}

/// The text of an input being edited this frame: its caret, its lines and its limits.
/// An input method's composition in the text laid out with it, in bytes of that text.
pub(super) struct Composition {
    pub(super) range: Range<usize>,
    /// The segment being converted, empty where there is none; the caret is at its end.
    pub(super) converting: Range<usize>,
}

pub(super) struct Editor<'v, 'r> {
    pub(super) id: Id,
    pub(super) value: &'v mut String,
    pub(super) cursor: Cursor,
    /// The column a run of Up and Down keys keeps, in logical pixels; `None` until one is pressed
    /// and after any other move or edit.
    pub(super) goal: Option<f32>,
    /// Byte ranges of the lines; one without wrapping.
    pub(super) lines: Vec<(usize, usize)>,
    /// What a multiline input's `lines` were wrapped from, kept between frames.
    pub(super) wrapped: Wrapped,
    pub(super) layout: Layout<'r>,
    /// The width lines wrap at, for a multiline input.
    pub(super) wrap: Option<f32>,
    pub(super) multiline: bool,
    /// Scrolls across: a single line, or lines that are not wrapped.
    pub(super) across: bool,
    pub(super) read_only: bool,
    pub(super) max_length: Option<usize>,
}

impl<'v> Editor<'v, '_> {
    /// Lays out the composition `preedit`, with the input method's cursor in it, in the text as
    /// committing it would leave it, so that it wraps and scrolls with the rest. That text goes
    /// in `shown`, which the editor shows from here on instead of its value.
    pub(super) fn compose(
        &mut self,
        shown: &'v mut String,
        (preedit, cursor): (&str, Option<(usize, usize)>),
        highlights: &mut [(Range<u32>, Color)],
    ) -> Composition {
        let replaced = self.cursor.selection();
        shown.clear();
        shown.push_str(&self.value[..replaced.start]);
        shown.push_str(preedit);
        shown.push_str(&self.value[replaced.end..]);
        // Without a valid cursor of its own, the caret follows the composition.
        let (from, to) = cursor
            .filter(|&(a, b)| a <= b && preedit.is_char_boundary(a) && preedit.is_char_boundary(b))
            .unwrap_or((preedit.len(), preedit.len()));
        let (start, end) = (replaced.start, replaced.end);
        // Highlights after the composition move with the text they mark.
        let moved = |pos: u32| match pos as usize {
            at if at <= start => pos,
            at if at >= end => (at - end + start + preedit.len()) as u32,
            _ => start as u32,
        };
        for (range, _) in highlights {
            *range = moved(range.start)..moved(range.end);
        }
        self.value = shown;
        self.cursor = Cursor::at(start + to);
        self.goal = None;
        self.relayout();
        Composition {
            range: start..start + preedit.len(),
            converting: start + from..start + to,
        }
    }

    /// Splits the text into lines again, after it changed. A multiline input wraps again only
    /// the paragraphs that changed since its last frame.
    pub(super) fn relayout(&mut self) {
        let Some(width) = self.wrap else {
            self.lines.clear();
            self.lines.push((0, self.value.len()));
            return;
        };
        let layout = &self.layout;
        // The size, which is positive, with the font in its sign.
        let face = layout.size.to_bits() | u32::from(layout.mono) << 31;
        let measure = (face, layout.renderer.font_system().revision());
        let width_of = |s: &str| layout.width(s);
        self.wrapped.measured = self.across;
        (self.wrapped).rewrap(self.value, width, measure, width_of, &mut self.lines);
    }

    /// The position of `pos` from the text area's top left, before scrolling.
    pub(super) fn point(&self, pos: usize) -> (f32, f32) {
        self.inside(self.layout.point(self.value, &self.lines, (pos, Affinity::Before)))
    }

    /// The position of the caret, drawn against its side, from the text area's top left.
    pub(super) fn caret_point(&self) -> (f32, f32) {
        let Cursor {
            caret, affinity, ..
        } = self.cursor;
        self.inside(self.layout.point(self.value, &self.lines, (caret, affinity)))
    }

    /// Keeps a position of a wrapped input at its right edge, which spaces at the end of a line
    /// hang past.
    fn inside(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let edge = self.wrap.map_or(f32::INFINITY, |width| (width - CARET).max(0.0));
        (x.min(edge), y)
    }

    /// The byte position nearest `at`, from the text area's top left, before scrolling, and the
    /// side its caret is drawn against.
    fn offset(&self, at: (f32, f32)) -> (usize, Affinity) {
        self.layout.offset(self.value, &self.lines, at)
    }

    /// Replaces `range` of the text with `insert`, puts the caret after it and records the change
    /// in the input's undo history.
    pub(super) fn replace(
        &mut self,
        ctx: &mut Context,
        range: Range<usize>,
        insert: &str,
        join: Join,
    ) {
        self.goal = None;
        let (now, frame) = (ctx.now(), ctx.frames);
        let (history, _) =
            (ctx.histories.entry(self.id)).or_insert_with(|| (History::default(), frame));
        history.replace(self.value, &mut self.cursor, range, insert, join, now);
    }

    /// Replaces the selection with what of `text` fits the length limit. Returns whether the
    /// text changed; pasting nothing keeps the selection.
    fn insert(&mut self, ctx: &mut Context, text: &str, join: Join) -> bool {
        if text.is_empty() {
            return false;
        }
        let selection = self.cursor.selection();
        let end = match self.max_length {
            Some(limit) => {
                let kept =
                    self.value.chars().count() - self.value[selection.clone()].chars().count();
                let room = limit.saturating_sub(kept);
                text.char_indices().nth(room).map_or(text.len(), |(i, _)| i)
            }
            None => text.len(),
        };
        let fits = end > 0 || !selection.is_empty();
        if fits {
            self.replace(ctx, selection, &text[..end], join);
        }
        fits
    }

    /// Deletes `range`. Returns whether it held any text.
    fn delete(&mut self, ctx: &mut Context, range: Range<usize>, join: Join) -> bool {
        let deletes = !range.is_empty();
        if deletes {
            self.replace(ctx, range, "", join);
        }
        deletes
    }

    /// Selects the word at `pos`. A password is one word, so word boundaries stay hidden.
    fn select_word(&mut self, pos: usize) {
        let word = match self.layout.password {
            true => 0..self.value.len(),
            false => edit::word_at(self.value, pos),
        };
        self.cursor = Cursor::span(word.start, word.end);
        self.goal = None;
    }

    /// Replaces the text with one set by assistive technology, within the limits of typing and
    /// pasting. Returns whether the text changed.
    pub(super) fn set(&mut self, ctx: &mut Context, mut text: String) -> bool {
        if text.contains('\r') {
            text = text.replace("\r\n", "\n").replace('\r', "\n");
        }
        if !self.multiline {
            text = text.replace('\n', " ");
        }
        if let Some((end, _)) = self.max_length.and_then(|limit| text.char_indices().nth(limit)) {
            text.truncate(end);
        }
        let changed = *self.value != text;
        if changed {
            self.replace(ctx, 0..self.value.len(), &text, Join::Never);
        }
        changed
    }

    /// A press places the caret, a double click selects a word, a triple click everything, and
    /// a drag extends the selection. `at` is the pointer in the text area.
    pub(super) fn pointer(&mut self, ctx: &mut Context, id: Id, at: (f32, f32)) {
        if ctx.input.pressed && ctx.hot == Some(id) {
            ctx.focus = Some(id);
            ctx.focus_claimed = true;
            ctx.focus_visible = false;
            self.goal = None;
            let (pos, side) = self.offset(at);
            match ctx.clicks {
                2 => self.select_word(pos),
                n if n >= 3 => self.cursor = Cursor::all(self.value),
                _ => self.cursor.move_to_side(pos, side, ctx.input.shift),
            }
        } else if ctx.active == Some(id) && ctx.dragged() {
            self.goal = None;
            let (pos, side) = self.offset(at);
            self.cursor.move_to_side(pos, side, true);
        }
    }

    /// A long press at `at` selects the word there and shows the touch handles.
    pub(super) fn long_press(&mut self, ctx: &mut Context, id: Id, at: (f32, f32)) {
        let (pos, _) = self.offset(at);
        self.select_word(pos);
        (ctx.focus, ctx.touch.owner) = (Some(id), Some(id));
    }

    /// A right click outside the selection selects the word there on Apple platforms, as their
    /// text fields do, and puts the caret there elsewhere, for the edit menu it opens.
    pub(super) fn secondary(&mut self, ctx: &mut Context, id: Id, at: (f32, f32)) {
        (ctx.focus, ctx.focus_claimed, ctx.focus_visible) = (Some(id), true, false);
        let (pos, side) = self.offset(at);
        let selection = self.cursor.selection();
        if self.cursor.has_selection() && (selection.start..=selection.end).contains(&pos) {
            return;
        }
        self.goal = None;
        match crate::platform::apple_keys() {
            true => self.select_word(pos),
            false => self.cursor.move_to_side(pos, side, false),
        }
    }

    /// Text dropped from another program goes in at `at`, as an undo step of its own, and the
    /// input takes focus. Returns whether the text changed.
    pub(super) fn drop_text(
        &mut self,
        ctx: &mut Context,
        id: Id,
        at: (f32, f32),
        text: &str,
    ) -> bool {
        (ctx.focus, ctx.focus_claimed, ctx.focus_visible) = (Some(id), true, false);
        let (pos, side) = self.offset(at);
        self.cursor.move_to_side(pos, side, false);
        self.goal = None;
        let inserted = self.insert(ctx, &flatten(text, self.multiline), Join::Never);
        if inserted {
            self.relayout();
        }
        inserted
    }

    /// Follows a dragged selection handle. `to_text` maps a window position into the text area.
    pub(super) fn touch(&mut self, ctx: &Context, to_text: impl Fn((f32, f32)) -> (f32, f32)) {
        if let Some((end, at)) = ctx.touch.drag {
            self.cursor = move_end(self.cursor, end, self.offset(to_text(at)).0);
            self.goal = None;
        }
    }

    /// Which commands of the edit menu apply, in its order: cut, copy, paste and select all.
    pub(super) fn commands(&self) -> [bool; 4] {
        let (password, read_only) = (self.layout.password, self.read_only);
        let selected = self.cursor.has_selection();
        let all = self.cursor.selection() == (0..self.value.len());
        [
            selected && !password && !read_only,
            selected && !password,
            !read_only,
            !all,
        ]
    }

    /// Runs a command of the edit menu, which only does what [`Self::commands`] allows.
    pub(super) fn command(
        &mut self,
        ctx: &mut Context,
        command: EditCommand,
        response: &mut Response,
    ) {
        if !self.commands()[command as usize] {
            return;
        }
        if matches!(command, EditCommand::Copy | EditCommand::Cut) {
            ctx.clipboard = Some(self.value[self.cursor.selection()].to_owned());
        }
        let edited = match command {
            EditCommand::Cut => self.delete(ctx, self.cursor.selection(), Join::Never),
            EditCommand::Paste => {
                let text = crate::platform::clipboard_text().unwrap_or_default();
                self.insert(ctx, &flatten(&text, self.multiline), Join::Never)
            }
            EditCommand::SelectAll => {
                self.cursor = Cursor::all(self.value);
                self.goal = None;
                false
            }
            EditCommand::Copy => false,
        };
        if command != EditCommand::SelectAll {
            ctx.touch.owner = None;
        }
        if edited {
            self.relayout();
        }
        response.changed |= edited;
        response.pasted |= command == EditCommand::Paste;
    }

    /// Applies what was typed and the keys pressed this frame, and records a change or a
    /// submission in `response`.
    pub(super) fn keys(&mut self, ctx: &mut Context, response: &mut Response) {
        let (multiline, read_only, password) =
            (self.multiline, self.read_only, self.layout.password);
        let mut changed = false;
        // Reported apart from the text, which an image on the clipboard leaves empty.
        let pasted = ctx.input.widget_pasted();
        response.pasted |= !read_only && pasted;
        if !read_only {
            // A paste is an undo step of its own; typed text joins the typing before it.
            let join = if pasted { Join::Never } else { Join::Typing };
            let text = std::mem::take(ctx.input.widget_text_mut());
            if self.insert(ctx, &flatten(&text, multiline), join) {
                changed = true;
                self.relayout();
            }
            *ctx.input.widget_text_mut() = text;
        }
        let shift = ctx.input.shift;
        for i in 0..ctx.input.widget_keys().len() {
            let key = ctx.input.widget_keys()[i];
            let edited = match key {
                Key::Backspace
                | Key::Delete
                | Key::WordBackspace
                | Key::WordDelete
                | Key::Cut
                | Key::Undo
                | Key::Redo
                    if read_only =>
                {
                    false
                }
                Key::Enter if multiline && read_only => false,
                Key::Backspace => {
                    let range = edit::backward(self.value, self.cursor);
                    self.delete(ctx, range, Join::Deleting)
                }
                Key::Delete => {
                    let range = edit::forward(self.value, self.cursor);
                    self.delete(ctx, range, Join::Deleting)
                }
                Key::WordBackspace => {
                    let range = match (password, self.cursor.has_selection()) {
                        (true, false) => 0..self.cursor.caret,
                        _ => edit::backward_word(self.value, self.cursor),
                    };
                    self.delete(ctx, range, Join::Never)
                }
                Key::WordDelete => {
                    let range = match (password, self.cursor.has_selection()) {
                        (true, false) => self.cursor.caret..self.value.len(),
                        _ => edit::forward_word(self.value, self.cursor),
                    };
                    self.delete(ctx, range, Join::Never)
                }
                Key::Cut if self.cursor.has_selection() && !password => {
                    ctx.clipboard = Some(self.value[self.cursor.selection()].to_owned());
                    self.delete(ctx, self.cursor.selection(), Join::Never)
                }
                Key::Enter if multiline => self.insert(ctx, "\n", Join::Typing),
                Key::Undo | Key::Redo => {
                    let (value, cursor) = (&mut *self.value, &mut self.cursor);
                    ctx.histories.get_mut(&self.id).is_some_and(|(history, _)| match key {
                        Key::Undo => history.undo(value, cursor),
                        _ => history.redo(value, cursor),
                    })
                }
                _ => false,
            };
            if edited {
                changed = true;
                self.goal = None;
                self.relayout();
                continue;
            }
            self.navigate(ctx, key, shift, response);
        }
        response.changed |= changed;
    }

    /// Moves the caret or the selection for `key`, or runs the key's command.
    fn navigate(&mut self, ctx: &mut Context, key: Key, shift: bool, response: &mut Response) {
        let (value, password) = (&*self.value, self.layout.password);
        let caret = self.cursor.caret;
        let row = Layout::row_of(&self.lines, caret, self.cursor.affinity);
        let line = self.lines[row];
        // Only a vertical move keeps the preferred column; any other move sets it aside.
        let vertical = self.multiline && matches!(key, Key::Up | Key::Down);
        let moving = matches!(
            key,
            Key::Left
                | Key::Right
                | Key::WordLeft
                | Key::WordRight
                | Key::Home
                | Key::End
                | Key::Up
                | Key::Down
                | Key::SelectAll
        );
        if moving && !vertical {
            self.goal = None;
        }
        match key {
            Key::Left | Key::Right if self.cursor.has_selection() && !shift => {
                // Each end is drawn against the selected text, at the edge of the selection.
                let range = self.cursor.selection();
                let (x0, y0) =
                    self.layout.point(value, &self.lines, (range.start, Affinity::After));
                let (x1, y1) = self.layout.point(value, &self.lines, (range.end, Affinity::Before));
                let left_is_start = if y0 == y1 {
                    x0 <= x1
                } else {
                    !crate::wrap::paragraph_dir(value, range.start).is_rtl()
                };
                let (pos, side) = match left_is_start == (key == Key::Left) {
                    true => (range.start, Affinity::After),
                    false => (range.end, Affinity::Before),
                };
                self.cursor.move_to_side(pos, side, false);
            }
            Key::WordLeft if password => self.cursor.move_to(0, shift),
            Key::WordRight if password => self.cursor.move_to(value.len(), shift),
            Key::Left | Key::Right | Key::WordLeft | Key::WordRight => {
                let right = matches!(key, Key::Right | Key::WordRight);
                let word = matches!(key, Key::WordLeft | Key::WordRight);
                let from = (caret, self.cursor.affinity);
                let (next, side) = self.layout.horizontal(value, &self.lines, from, right, word);
                self.cursor.move_to_side(next, side, shift);
            }
            Key::Home => self.cursor.move_to(line.0, shift),
            Key::End => {
                // A soft wrap shares its index between two rows: stay at the end of this one.
                let wrapped = self.lines.get(row + 1).is_some_and(|next| next.0 == line.1);
                let side = if wrapped {
                    Affinity::RowEnd
                } else {
                    Affinity::Before
                };
                self.cursor.move_to_side(line.1, side, shift);
            }
            Key::Up | Key::Down if self.multiline => {
                let (x, y) = self.caret_point();
                // A short row clamps the caret, not the column the next row is entered at.
                let x = *self.goal.get_or_insert(x);
                let dy = if key == Key::Up { -1.0 } else { 1.0 };
                let target = y + self.layout.advance * (dy + 0.5);
                let (pos, side) = if target < 0.0 {
                    (0, Affinity::Before)
                } else if target >= self.lines.len() as f32 * self.layout.advance {
                    (value.len(), Affinity::Before)
                } else {
                    self.offset((x, target))
                };
                self.cursor.move_to_side(pos, side, shift);
            }
            Key::Up => self.cursor.move_to(0, shift),
            Key::Down => self.cursor.move_to(value.len(), shift),
            Key::SelectAll => self.cursor = Cursor::all(value),
            Key::Copy if self.cursor.has_selection() && !password => {
                ctx.clipboard = Some(value[self.cursor.selection()].to_owned());
            }
            // A multiline Enter that could not insert a newline submits nothing.
            Key::Enter => response.submitted |= !self.multiline,
            // With something open to close, such as a list under the text, Escape is for that.
            Key::Escape if !ctx.has_closer() => ctx.focus = None,
            _ => {}
        }
    }

    /// How far the text scrolls, across and down, with room for the caret at the end of a line. A
    /// wrapped input scrolls only down, so a long text is not measured across.
    pub(super) fn extent(&self) -> (f32, f32) {
        match self.multiline {
            true => {
                let across = if self.across {
                    self.wrapped.widest() + CARET
                } else {
                    0.0
                };
                (across, self.lines.len() as f32 * self.layout.advance)
            }
            false => (
                self.layout.shown_width(self.value) + CARET,
                self.layout.advance,
            ),
        }
    }

    /// Scrolls so that the caret at `caret` stays inside a `view` of this size; `line` is the
    /// caret's height.
    pub(super) fn scroll_to(
        &self,
        caret: (f32, f32),
        scroll: (f32, f32),
        view: (f32, f32),
        line: f32,
    ) -> (f32, f32) {
        if view.0 <= 0.0 || view.1 <= 0.0 {
            return scroll;
        }
        let fit = |pos: f32, len: f32, scroll: f32, extent: f32, view: f32| {
            let scroll = scroll.min(pos).max(pos + len - view);
            scroll.min((extent - view).max(0.0)).max(0.0)
        };
        let extent = self.extent();
        let x = match self.across {
            // Moved to the left out of view, among lines, to where the start of the line shows
            // it: from the start, rather than with the line scrolled away before it.
            true if self.multiline && caret.0 < scroll.0 && caret.0 + CARET <= view.0 => 0.0,
            true => fit(caret.0, CARET, scroll.0, extent.0, view.0),
            false => 0.0,
        };
        let y = match self.multiline {
            true => fit(caret.1, line, scroll.1, extent.1, view.1),
            false => 0.0,
        };
        (x, y)
    }

    /// Returns what the input draws: its text or `placeholder`, the composition of an input
    /// method, the lines, the caret and the selection. Also returns the text shown, whether it is
    /// the placeholder, and the caret in the text area. The lines go back to the context for the
    /// next input.
    pub(super) fn element(
        &mut self,
        ui: &mut Ui<'_>,
        (placeholder, highlights): (Range<u32>, Range<u32>),
        (focused, caret, composition): (bool, bool, Option<&Composition>),
        caret_point: (f32, f32),
        scroll: (f32, f32),
    ) -> (Content, Range<u32>, bool, Rect) {
        let (value, password) = (self.value.as_str(), self.layout.password);
        let lines = std::mem::take(&mut self.lines);
        let placeholder_shown = value.is_empty();
        // A password shows a dot per character: positions count dots.
        let shown = |pos: usize| match password {
            true => value[..pos].chars().count() * DOT.len(),
            false => pos,
        };
        let text = if placeholder_shown {
            placeholder
        } else if password {
            masked(value, |dots| ui.push_text(dots))
        } else {
            ui.push_text(value)
        };
        let within = |r: &Range<usize>| shown(r.start) as u32..shown(r.end) as u32;
        let (preedit, converting) =
            composition.map_or((0..0, 0..0), |c| (within(&c.range), within(&c.converting)));
        let ctx = &mut *ui.ctx;
        let first = ctx.input_lines.len() as u32;
        if placeholder_shown {
            ctx.input_lines.push((text.start, text.end));
        } else {
            let base = text.start;
            let absolute =
                lines.iter().map(|&(a, b)| (base + shown(a) as u32, base + shown(b) as u32));
            ctx.input_lines.extend(absolute);
        }
        let line_range = first..ctx.input_lines.len() as u32;
        match self.wrap {
            Some(_) => {
                let wrapped = std::mem::take(&mut self.wrapped);
                ctx.wraps.insert(self.id, (wrapped, lines, ctx.frames));
            }
            None => ctx.scratch_lines = lines,
        }
        let selection = if placeholder_shown {
            0..0
        } else {
            within(&self.cursor.selection())
        };
        let caret_at = if placeholder_shown {
            (0.0, 0.0)
        } else {
            (caret_point.0 - scroll.0, caret_point.1 - scroll.1)
        };
        let caret_rect = Rect::new(caret_at.0, caret_at.1, 1.0, self.layout.advance);
        let element = Content::Input {
            text: text.clone(),
            preedit,
            converting,
            selection,
            lines: line_range,
            // Over a password's dots, they would tell where its characters are.
            highlights: match placeholder_shown || password {
                true => 0..0,
                false => highlights,
            },
            caret_at,
            scroll,
            advance: self.layout.advance,
            placeholder: placeholder_shown,
            focused,
            caret,
            size: self.layout.size,
            mono: self.layout.mono,
        };
        (element, text, placeholder_shown, caret_rect)
    }
}
