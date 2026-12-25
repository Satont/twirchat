//! Line wrapping without allocation.
//!
//! Lines break where the Unicode line breaking algorithm allows (see [`breaks`]) and at `\n`. An
//! unbreakable run wider than the line is split by grapheme. Trailing spaces take no width. Punctuation
//! squeezed across a seam is measured squeezed (see [`joint`]). Text in styled runs measures
//! each range by its runs and may keep a run on one line (see [`Measure`]).

use std::iter::Peekable;
use std::ops::Range;

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

mod breaks;

/// Baseline distance of wrapped lines: 1.5 × `size`, at least `line`.
pub(crate) fn line_advance(line: f32, size: f32) -> f32 {
    (size * 1.5).max(line).round()
}

/// The vertical layout of a text's lines, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LineBox {
    /// Height of a line.
    pub(crate) line: f32,
    /// Distance from one line's top to the next.
    pub(crate) advance: f32,
    /// Height of the glyphs, centered in a line.
    pub(crate) glyphs: f32,
}

impl LineBox {
    /// Lines as tall as the font, with room between wrapped ones; or `line_height` each.
    pub(crate) fn new(m: &cpui_render::Metrics, size: f32, line_height: Option<f32>) -> LineBox {
        let glyphs = (m.ascent + m.descent).ceil();
        let (line, advance) = match line_height {
            Some(height) => (height.max(0.0), height.max(0.0)),
            None => (glyphs, line_advance(glyphs, size)),
        };
        LineBox {
            line,
            advance,
            glyphs,
        }
    }

    /// Height of `lines` lines, at least one.
    pub(crate) fn height(&self, lines: usize) -> f32 {
        self.line + self.advance * lines.saturating_sub(1) as f32
    }

    /// Top of the glyphs in a line.
    pub(crate) fn glyph_top(&self) -> f32 {
        (self.line - self.glyphs) / 2.0
    }

    /// How far the glyphs reach past the first and last lines.
    pub(crate) fn overflow(&self) -> f32 {
        (-self.glyph_top()).max(0.0)
    }
}

impl std::hash::Hash for LineBox {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        [self.line, self.advance, self.glyphs].map(f32::to_bits).hash(h);
    }
}

pub(crate) const ELLIPSIS: &str = "…";

/// Direction of the paragraph containing byte `at`.
pub(crate) fn paragraph_dir(text: &str, at: usize) -> cpui_render::Direction {
    Paragraphs::new(text).dir(at)
}

/// Caches the last paragraph's direction to avoid rescanning.
pub(crate) struct Paragraphs<'a> {
    text: &'a str,
    last: Option<(Range<usize>, cpui_render::Direction)>,
}

impl<'a> Paragraphs<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Paragraphs { text, last: None }
    }

    /// The byte range of the paragraph containing byte `at`.
    pub(crate) fn range(&mut self, at: usize) -> Range<usize> {
        if let Some((range, _)) = &self.last
            && range.start <= at
            && at <= range.end
        {
            return range.clone();
        }
        let text = self.text;
        let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
        let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
        let dir = cpui_render::Direction::of(&text[start..end]);
        // The end position belongs to the paragraph too, even an empty one.
        self.last = Some((start..end, dir));
        start..end
    }

    pub(crate) fn dir(&mut self, at: usize) -> cpui_render::Direction {
        self.range(at);
        self.last.as_ref().map_or(cpui_render::Direction::Ltr, |&(_, dir)| dir)
    }
}

/// The longest paragraph whose rows are drawn in its context: shaped as one line, so that its
/// neighbours resolve their direction across the rows. A longer one draws each row on its own, so
/// that a huge paragraph is not shaped and cached as a single line.
pub(crate) const PARAGRAPH_LIMIT: usize = 4 * 1024;

/// Returns a line's offset within the `free` width. Right-to-left lines start on the right.
pub(crate) fn align_offset(
    align: crate::style::Align,
    free: f32,
    dir: cpui_render::Direction,
) -> f32 {
    use crate::style::Align;
    match (align, dir.is_rtl()) {
        (Align::Center, _) => free / 2.0,
        // Other alignments act as start.
        (Align::End, false) => free,
        (Align::End, true) => 0.0,
        (_, true) => free,
        _ => 0.0,
    }
}

/// Offsets of the whole label line and its source text; an RTL ellipsis comes before the text.
///
/// `used` measures the line as drawn, and `marker` is the width of the ellipsis ending it, if any.
/// `used` is not called when the line starts at the left edge.
pub(crate) fn label_offsets(
    align: crate::style::Align,
    width: f32,
    dir: cpui_render::Direction,
    used: impl FnOnce() -> f32,
    marker: f32,
) -> (f32, f32) {
    if align == crate::style::Align::Start && !dir.is_rtl() {
        return (0.0, 0.0);
    }
    let left = align_offset(align, (width - (used() + marker)).max(0.0), dir);
    (left, left + if dir.is_rtl() { marker } else { 0.0 })
}

/// Measures byte ranges of the text being wrapped, and says where a line must not break.
///
/// A plain `FnMut(&str) -> f32` measures the text of each range on its own.
pub(crate) trait Measure {
    /// Returns the width of `text[range]` on one line.
    fn width(&mut self, text: &str, range: Range<usize>) -> f32;

    /// Returns whether a line must not break before byte `at` of the text.
    fn glued(&self, _at: usize) -> bool {
        false
    }

    /// Whether adjacent ranges must be measured together rather than adding widths at a seam.
    fn whole_line(&self) -> bool {
        false
    }
}

impl<F: FnMut(&str) -> f32> Measure for F {
    fn width(&mut self, text: &str, range: Range<usize>) -> f32 {
        self(&text[range])
    }
}

/// Measures a display label with its font. Tracked text measures the actual candidate line,
/// including gaps across words and the paragraph direction used when drawing it.
pub(crate) struct LabelMeasure<'a> {
    fonts: &'a cpui_render::FontSystem,
    font: cpui_render::Font,
    paragraphs: Paragraphs<'a>,
}

impl<'a> LabelMeasure<'a> {
    pub(crate) fn new(
        fonts: &'a cpui_render::FontSystem,
        font: cpui_render::Font,
        text: &'a str,
    ) -> Self {
        Self {
            fonts,
            font,
            paragraphs: Paragraphs::new(text),
        }
    }
}

impl Measure for LabelMeasure<'_> {
    fn width(&mut self, text: &str, range: Range<usize>) -> f32 {
        let slice = &text[range.clone()];
        if self.whole_line() {
            self.fonts.measure_line(self.font, slice, self.paragraphs.dir(range.start))
        } else {
            self.fonts.measure(self.font, slice)
        }
    }

    fn whole_line(&self) -> bool {
        self.font.letter_spacing != 0.0
    }
}

/// Returns the end of the bytes of `text[range]` kept when truncating them to `width`, without
/// trailing spaces.
pub(crate) fn truncate(
    text: &str,
    range: Range<usize>,
    width: f32,
    width_of: &mut impl Measure,
) -> usize {
    if width_of.whole_line() {
        let start = range.start;
        let end = fit_graphemes(text, range, width, width_of);
        return trim_end(text, start..end).end;
    }
    let mut used = 0.0;
    let mut end = range.start;
    let mut prev = None;
    let tabbed = text[range.clone()].contains('\t');
    for (at, g) in text[range.clone()].grapheme_indices(true) {
        let here = range.start + at..range.start + at + g.len();
        used = if tabbed {
            width_of.width(text, range.start..here.end)
        } else {
            let seam = prev.map_or(0.0, |prev| joint(text, prev, here.clone(), width_of));
            used + width_of.width(text, here.clone()) + seam
        };
        if used > width {
            break;
        }
        end = here.end;
        prev = Some(here);
    }
    range.start + text[range.start..end].trim_end_matches(BLANK).len()
}

/// Finds a fitting prefix between ordered candidates. Probe outward first so a narrow line does
/// not shape most of a long paragraph. Only a candidate actually measured to fit is returned.
fn fit_boundary(limit: usize, mut fits: impl FnMut(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0, limit.min(1));
    while lo < hi && fits(hi) {
        lo = hi;
        hi = hi.saturating_mul(2).min(limit);
    }
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Finds a measured prefix ending at a grapheme boundary, without storing every byte offset.
fn fit_graphemes(text: &str, range: Range<usize>, width: f32, measure: &mut impl Measure) -> usize {
    let slice = &text[range.clone()];
    let mut cursor = GraphemeCursor::new(0, slice.len(), true);
    let mut boundary = |mut at: usize| {
        while !slice.is_char_boundary(at) {
            at -= 1;
        }
        cursor.set_cursor(at);
        if cursor.is_boundary(slice, 0) == Ok(true) {
            at
        } else {
            cursor.prev_boundary(slice, 0).ok().flatten().unwrap_or(0)
        }
    };
    let offset = fit_boundary(slice.len(), |at| {
        let end = range.start + boundary(at);
        measure.width(text, trim_end(text, range.start..end)) <= width
    });
    range.start + boundary(offset)
}

/// Returns how much wider (usually negative) `a` and `b` are joined than measured apart.
///
/// Full-width punctuation is squeezed across the seam (see `cpui-render`). Measured only when both
/// sides are punctuation it squeezes; otherwise 0.
fn joint(text: &str, a: Range<usize>, b: Range<usize>, width_of: &mut impl Measure) -> f32 {
    let punct = cpui_render::squeezable;
    let (Some(p), Some(n)) = (
        text[a.clone()].chars().next_back(),
        text[b.clone()].chars().next(),
    ) else {
        return 0.0;
    };
    if !punct(p) || !punct(n) {
        return 0.0;
    }
    let (from, to) = (a.end - p.len_utf8(), b.start + n.len_utf8());
    let whole = width_of.width(text, from..to);
    whole - width_of.width(text, from..a.end) - width_of.width(text, b.start..to)
}

/// Returns the single-line width (widest paragraph) and minimum width (widest unbreakable part).
/// Leading indent counts with the first word.
pub(crate) fn measure(text: &str, mut width_of: impl Measure) -> (f32, f32) {
    let (mut widest_line, mut widest_unit) = (0.0f32, 0.0f32);
    let whole = width_of.whole_line();
    let mut base = 0;
    for paragraph in text.split('\n') {
        let (mut line, mut indent) = (0.0, Some(0.0));
        let mut prev: Option<Range<usize>> = None;
        let mut units = units(paragraph, base).peekable();
        while let Some(unit) = units.next() {
            let unit = glue(unit, &mut units, &width_of);
            if !whole && let Some(prev) = prev.replace(unit.clone()) {
                line += joint(text, prev, unit.clone(), &mut width_of);
            }
            let trimmed = trim_end(text, unit.clone());
            let full = width_of.width(text, unit.clone());
            let visible = if trimmed == unit {
                full
            } else {
                width_of.width(text, trimmed.clone())
            };
            match indent {
                // Still in the leading spaces.
                Some(lead) if visible == 0.0 => indent = Some(lead + full),
                Some(lead) => {
                    let first = if whole && lead > 0.0 {
                        width_of.width(text, base..trimmed.end)
                    } else {
                        lead + visible
                    };
                    widest_unit = widest_unit.max(first);
                    indent = None;
                }
                None => widest_unit = widest_unit.max(visible),
            }
            line += full;
        }
        if whole || paragraph.contains('\t') {
            line = width_of.width(text, base..base + paragraph.len());
        }
        widest_line = widest_line.max(line);
        base += paragraph.len() + 1;
    }
    (widest_line, widest_unit)
}

/// What a line may end in without counting toward its width.
const BLANK: [char; 2] = [' ', '\t'];

/// `range` without its trailing spaces and tabs.
fn trim_end(text: &str, range: Range<usize>) -> Range<usize> {
    range.start..range.start + text[range].trim_end_matches(BLANK).len()
}

/// Characters that may not begin a line: closing brackets and quotes, the punctuation that follows
/// what it closes, small kana and marks that sit on the character before them.
fn no_break_before(c: char) -> bool {
    matches!(c,
        ')' | ']' | '}' | '\u{00BB}' | '\u{203A}' | '\u{2019}' | '\u{201D}'
        | '\u{3001}'..='\u{3002}' | '\u{3005}'                              // 、。々
        | '\u{3009}' | '\u{300B}' | '\u{300D}' | '\u{300F}' | '\u{3011}'    // 〉》」』】
        | '\u{3015}' | '\u{3017}' | '\u{3019}' | '\u{301B}'                 // 〕〗〙〛
        | '\u{301C}' | '\u{301E}'..='\u{301F}'                              // 〜〞〟
        | '\u{3041}' | '\u{3043}' | '\u{3045}' | '\u{3047}' | '\u{3049}'    // ぁぃぅぇぉ
        | '\u{3063}' | '\u{3083}' | '\u{3085}' | '\u{3087}' | '\u{308E}'    // っゃゅょゎ
        | '\u{3095}'..='\u{3096}' | '\u{309B}'..='\u{309E}'                 // ゕゖ゛゜ゝゞ
        | '\u{30A1}' | '\u{30A3}' | '\u{30A5}' | '\u{30A7}' | '\u{30A9}'    // ァィゥェォ
        | '\u{30C3}' | '\u{30E3}' | '\u{30E5}' | '\u{30E7}' | '\u{30EE}'    // ッャュョヮ
        | '\u{30F5}'..='\u{30F6}' | '\u{30FB}'..='\u{30FC}'                 // ヵヶ・ー
        | '\u{30FD}'..='\u{30FE}'                                           // ヽヾ
        | '\u{FF01}' | '\u{FF09}' | '\u{FF0C}'..='\u{FF0E}'                 // ！），．
        | '\u{FF1A}'..='\u{FF1B}' | '\u{FF1F}'                              // ：；？
        | '\u{FF3D}' | '\u{FF5D}'                                           // ］｝
        | '\u{FF61}' | '\u{FF63}'..='\u{FF65}'                              // ｡｣､･
    )
}

/// The end of the first grapheme of `range` that shows ink, if one does.
fn first_ink(text: &str, range: Range<usize>) -> Option<usize> {
    text[range.clone()]
        .grapheme_indices(true)
        .find(|(_, g)| !g.trim().is_empty())
        .map(|(at, g)| range.start + at + g.len())
}

/// Moves a break at `at` back over the marks that may not start a line, so that each stays with
/// the character it closes. It moves no further back than `least`, the end of the line's first
/// visible grapheme, which a line keeps.
fn break_before_marks(text: &str, least: usize, at: usize) -> usize {
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    let mut cut = at;
    while cut > least && text[cut..].chars().next().is_some_and(no_break_before) {
        match cursor.prev_boundary(text, 0) {
            Ok(Some(prev)) if prev >= least => cut = prev,
            _ => break,
        }
    }
    cut
}

/// Extends `unit` over the units after it that `measure` keeps on its line.
fn glue(
    mut unit: Range<usize>,
    rest: &mut Peekable<impl Iterator<Item = Range<usize>>>,
    measure: &impl Measure,
) -> Range<usize> {
    while let Some(next) = rest.next_if(|next| measure.glued(next.start)) {
        unit.end = next.end;
    }
    unit
}

/// Passes each line's byte range, without trailing spaces or `\n`, to `line`.
///
/// Returns the line count, at least 1. Leading indent stays with the first visible character.
pub(crate) fn break_lines(
    text: &str,
    width: f32,
    mut width_of: impl Measure,
    line: impl FnMut(Range<usize>),
) -> usize {
    wrap_lines(text, width, &mut width_of, true, usize::MAX, line)
}

/// As [`break_lines`], but passing at most `max` lines. When visible text follows the last one, it
/// is cut to leave `room` for an ellipsis, as [`truncate`] cuts, and this returns true.
pub(crate) fn clamp_lines(
    text: &str,
    width: f32,
    max: usize,
    room: f32,
    mut width_of: impl Measure,
    mut line: impl FnMut(Range<usize>),
) -> bool {
    let mut last = None;
    wrap_lines(text, width, &mut width_of, true, max, |r| {
        if let Some(before) = last.replace(r) {
            line(before);
        }
    });
    let last = last.unwrap_or(0..0);
    if text[last.end..].trim().is_empty() {
        line(last);
        return false;
    }
    // The rest of its paragraph, cut to fit with the ellipsis.
    let end = text[last.start..].find('\n').map_or(text.len(), |n| last.start + n);
    let cut = truncate(text, last.start..end, width - room, &mut width_of);
    line(last.start..cut);
    true
}

/// As [`break_lines`], but keeping each line's trailing spaces, which still do not count toward its
/// width, so that the caret, a selection and input method text can sit among or after them.
fn break_editable_lines(
    text: &str,
    width: f32,
    mut width_of: impl Measure,
    line: impl FnMut(Range<usize>),
) -> usize {
    wrap_lines(text, width, &mut width_of, false, usize::MAX, line)
}

/// Wraps one tracked paragraph by measuring candidates as they will be drawn.
fn wrap_tracked(
    text: &str,
    range: Range<usize>,
    width: f32,
    measure: &mut impl Measure,
    ends: &mut Vec<usize>,
    emit: &mut impl FnMut(Range<usize>) -> bool,
) -> bool {
    if measure.width(text, trim_end(text, range.clone())) <= width {
        return emit(range);
    }
    ends.clear();
    ends.extend(units(&text[range.clone()], range.start).map(|unit| unit.end));
    let mut start = range.start;
    while start < range.end {
        let next = ends.partition_point(|&end| end <= start);
        let candidates = &ends[next..];
        // Indent belongs to the first visible unit, never on a row of its own.
        let blanks = candidates.partition_point(|&end| trim_end(text, start..end).is_empty());
        let candidates = &candidates[blanks..];
        let count = fit_boundary(candidates.len(), |i| {
            measure.width(text, trim_end(text, start..candidates[i - 1])) <= width
        });
        let next = if count > 0 {
            candidates[count - 1]
        } else {
            let first = candidates.first().copied().unwrap_or(range.end);
            let fit = fit_graphemes(text, start..first, width, measure);
            let visible = text[start..first].trim_start_matches(BLANK);
            let ink = visible.graphemes(true).next().map_or(0, str::len);
            // A row keeps one visible grapheme, the first, and the indent before it.
            let least = first - visible.len() + ink;
            let keep = fit.max(least);
            let next = first - text[keep..first].trim_start_matches(BLANK).len();
            // A mark that may not start a row moves the row's end back with what it closes.
            break_before_marks(text, least, next)
        };
        if emit(start..next) {
            return true;
        }
        start = next;
    }
    false
}

/// Stops after `max` lines.
fn wrap_lines(
    text: &str,
    width: f32,
    width_of: &mut impl Measure,
    trim: bool,
    max: usize,
    mut line: impl FnMut(Range<usize>),
) -> usize {
    let mut lines = 0;
    // Returns whether `max` lines are out.
    let mut emit = |r: Range<usize>| {
        line(if trim { trim_end(text, r) } else { r });
        lines += 1;
        lines >= max
    };
    let whole = width_of.whole_line();
    let mut ends = Vec::new();
    let mut base = 0;
    for paragraph in text.split('\n') {
        let end = base + paragraph.len();
        if whole {
            if wrap_tracked(text, base..end, width, width_of, &mut ends, &mut emit) {
                return lines;
            }
            base = end + 1;
            continue;
        }
        // `ink`: the line has visible text. `prev`: its last unit.
        let (mut start, mut used, mut ink) = (base, 0.0f32, false);
        let mut prev: Option<Range<usize>> = None;
        // A tab reaches a stop from the start of its line, so with one, text is not measured unit
        // by unit but from `anchor`, `anchored` from that start: the line's own, or past a tab,
        // where a stop is.
        let tabbed = width.is_finite() && paragraph.contains('\t');
        let (mut anchor, mut anchored) = (base, 0.0f32);
        let mut units = units(paragraph, base).peekable();
        while let Some(unit) = units.next() {
            let unit = glue(unit, &mut units, &*width_of);
            let trimmed = trim_end(text, unit.clone());
            let alone = width_of.width(text, trimmed.clone());
            let mut visible = alone;
            let mut seam = prev
                .replace(unit.clone())
                .map_or(0.0, |prev| joint(text, prev, unit.clone(), width_of));
            if tabbed && !trimmed.is_empty() {
                let end = anchored + width_of.width(text, anchor..trimmed.end);
                (visible, seam) = (end - used, 0.0);
            }
            // Blanks alone, as a tab after another, hang at the end of the line.
            if ink && !trimmed.is_empty() && used + seam + visible > width {
                if emit(start..unit.start) {
                    return lines;
                }
                (start, used, ink, seam, visible) = (unit.start, 0.0, false, 0.0, alone);
                (anchor, anchored) = (start, 0.0);
            }
            if !ink && visible > 0.0 && used + visible > width {
                // Too wide alone: split by grapheme, keeping the indent with the first character.
                for (at, g) in text[unit.clone()].grapheme_indices(true) {
                    let at = unit.start + at;
                    let w = width_of.width(text, at..at + g.len());
                    let visible = !g.trim().is_empty();
                    if ink && visible && used + w > width {
                        // A mark that may not start a line moves the break back with what it
                        // closes, and comes down to the next line with it.
                        let least = first_ink(text, start..at).unwrap_or(at);
                        let cut = break_before_marks(text, least, at);
                        if emit(start..cut) {
                            return lines;
                        }
                        let moved = cut..at;
                        (start, used) = (cut, width_of.width(text, moved.clone()));
                        ink = first_ink(text, moved).is_some();
                    }
                    used += w;
                    ink |= visible;
                }
                (anchor, anchored) = (start, 0.0);
                continue;
            }
            let full = if tabbed {
                anchored + width_of.width(text, anchor..unit.end) - used
            } else if trimmed == unit {
                visible
            } else {
                width_of.width(text, unit.clone())
            };
            used += full + seam;
            ink |= visible > 0.0;
            if tabbed && text[..unit.end].ends_with('\t') {
                (anchor, anchored) = (unit.end, used);
            }
        }
        if emit(start..end) {
            return lines;
        }
        base = end + 1;
    }
    lines
}

/// The text and width a list of lines was wrapped from, so that wrapping a changed text again
/// redoes only the paragraphs the change touches.
#[derive(Default)]
pub(crate) struct Wrapped {
    text: String,
    /// The width, font size and font revision; `None` before the first wrap.
    key: Option<(u32, u32, u64)>,
    /// Lines of the paragraphs wrapped again, kept to reuse its memory.
    redone: Vec<(usize, usize)>,
    /// Whether lines are measured too, as text that scrolls across needs.
    pub(crate) measured: bool,
    /// The width of each line, where measured.
    widths: Vec<f32>,
}

impl Wrapped {
    /// Updates `lines`, last wrapped from the text this saw, to `text` at `width`, keeping
    /// trailing spaces for editable inputs. `measure`, the font size's bits and the fonts'
    /// revision, changes whenever `width_of` measures differently.
    pub(crate) fn rewrap(
        &mut self,
        text: &str,
        width: f32,
        measure: (u32, u64),
        mut width_of: impl FnMut(&str) -> f32,
        lines: &mut Vec<(usize, usize)>,
    ) {
        let key = Some((width.to_bits(), measure.0, measure.1));
        if self.key != key || lines.is_empty() || self.measured == self.widths.is_empty() {
            lines.clear();
            break_editable_lines(text, width, &mut width_of, |r| lines.push((r.start, r.end)));
            self.widths.clear();
            if self.measured {
                let widths = lines.iter().map(|&(a, b)| width_of(&text[a..b]));
                self.widths.extend(widths);
            }
        } else if self.text != text {
            let old = self.text.as_str();
            let mut prefix = common_prefix(old.as_bytes(), text.as_bytes());
            let room = old.len().min(text.len()) - prefix;
            let suffix = common_suffix(old.as_bytes(), text.as_bytes()).min(room);
            let mut tail = text.len() - suffix;
            // Widened to whole characters, then to the paragraphs the change starts and ends in.
            while !text.is_char_boundary(prefix) {
                prefix -= 1;
            }
            while !text.is_char_boundary(tail) {
                tail += 1;
            }
            let start = text[..prefix].rfind('\n').map_or(0, |i| i + 1);
            let end = text[tail..].find('\n').map_or(text.len(), |i| tail + i);
            let old_end = end + old.len() - text.len();
            let from = lines.partition_point(|&(a, _)| a < start);
            let to = lines.partition_point(|&(a, _)| a <= old_end);
            let redone = &mut self.redone;
            redone.clear();
            break_editable_lines(&text[start..end], width, &mut width_of, |r| {
                redone.push((start + r.start, start + r.end));
            });
            for line in &mut lines[to..] {
                line.0 = line.0 + text.len() - old.len();
                line.1 = line.1 + text.len() - old.len();
            }
            if self.measured {
                let widths = redone.iter().map(|&(a, b)| width_of(&text[a..b]));
                self.widths.splice(from..to, widths);
            }
            lines.splice(from..to, redone.drain(..));
        }
        self.key = key;
        if self.text != text {
            self.text.clear();
            self.text.push_str(text);
        }
    }

    /// The widest line, where measured.
    pub(crate) fn widest(&self) -> f32 {
        self.widths.iter().fold(0.0, |widest, &w| widest.max(w))
    }
}

/// The length of the bytes `a` and `b` start with in common.
fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    let words = a.as_chunks::<8>().0.iter().zip(b.as_chunks::<8>().0);
    let same = words.take_while(|(x, y)| x == y).count() * 8;
    same + (a[same..].iter().zip(&b[same..])).take_while(|(x, y)| x == y).count()
}

/// The length of the bytes `a` and `b` end with in common.
fn common_suffix(a: &[u8], b: &[u8]) -> usize {
    let words = a.as_rchunks::<8>().1.iter().rev().zip(b.as_rchunks::<8>().1.iter().rev());
    let same = words.take_while(|(x, y)| x == y).count() * 8;
    let (a, b) = (&a[..a.len() - same], &b[..b.len() - same]);
    same + (a.iter().rev().zip(b.iter().rev())).take_while(|(x, y)| x == y).count()
}

/// Byte ranges of the unbreakable units of the paragraph `text`, each with its trailing spaces,
/// offset by `base`.
fn units(text: &str, base: usize) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut start = 0;
    breaks::breaks(text).filter(|&at| at > 0).map(move |at| {
        let unit = base + start..base + at;
        start = at;
        unit
    })
}

#[cfg(test)]
mod tests;
