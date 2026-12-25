//! Drawing in monospaced cells: single characters, shaped clusters, emoji sequences and
//! ligature runs, each kept on its cells so that columns stay aligned.

use super::{Frame, full_width};
use crate::geometry::{pixel, pixel_round};
use crate::text::antialias::Raster;
use crate::text::glyphs::{GlyphKey, MAX_SQUEEZE, squeeze_for};
use crate::{Color, Direction, Font, Rect, TextCluster};

/// How many cells a glyph owns and how many empty cells to its right it may borrow when wider
/// than its own cells.
///
/// A glyph that fits in `cells` ignores `spare` and stays centered in its own cells, so narrow
/// icons never shift right when adjacent to a space. A wider glyph extends into up to
/// `cells + spare` cells at full size, anchored to its first cell, and only narrows or scales down
/// when its ink still exceeds `cells + spare`.
///
/// # Examples
///
/// ```
/// use cpui_render::CellSpan;
///
/// let span = CellSpan::new(1).with_spare(1);
/// assert_eq!((span.cells, span.spare), (1, 1));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellSpan {
    /// Logical cells the glyph owns (used for centering when it fits).
    pub cells: usize,
    /// Extra empty cells to the right that an oversized glyph may borrow before shrinking.
    pub spare: usize,
}

impl CellSpan {
    /// A span of `cells` cells with no spare cells to borrow.
    pub const fn new(cells: usize) -> Self {
        Self { cells, spare: 0 }
    }

    /// Allows an oversized glyph to extend into up to `spare` empty cells to its right.
    #[must_use]
    pub const fn with_spare(self, spare: usize) -> Self {
        Self { spare, ..self }
    }
}

impl From<usize> for CellSpan {
    fn from(cells: usize) -> Self {
        Self::new(cells)
    }
}

impl Frame<'_> {
    /// Draws `c` in `cells` cells of `cell` logical pixels from `x`.
    ///
    /// A narrower glyph is centered in its cells. One whose advance exceeds them is kept inside
    /// them, shifting its ink to the center when it fits and shrinking it otherwise. A letter or
    /// digit is first narrowed, by up to a third, so that it keeps its height; one that still does
    /// not fit, and any symbol, is scaled down. Shrunk letters and digits keep the baseline, while
    /// shrunk symbols keep the vertical center of their ink. Box drawing and block elements keep
    /// their full size so lines join; when one is as wide as its cell it is also stretched to the
    /// whole pixels of the cell, so that neighbors meet with no seam.
    ///
    /// A character looks the same in every cell, wherever the cell falls. At a fractional scale
    /// the cells of a row are not all the same distance apart; pass a `cell` from
    /// [`Metrics::on_pixel_grid`](crate::Metrics::on_pixel_grid) to space them evenly.
    ///
    /// Cells suit monospaced fonts: a proportional font's widest letters are narrowed to fit, and
    /// its narrow ones float in their cells.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let cell = frame.metrics(Font::mono(14.0)).cell;
    /// for (column, c) in "ls -a".chars().enumerate() {
    ///     let x = 10.0 + column as f32 * cell;
    ///     frame.cell_char(Font::mono(14.0), (x, 30.0), cell, 1, c, ink, clip);
    /// }
    /// // A wide character takes two cells.
    /// frame.cell_char(Font::mono(14.0), (10.0, 60.0), cell, 2, '中', ink, clip);
    /// # });
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub fn cell_char(
        &mut self,
        font: Font,
        (x, baseline): (f32, f32),
        cell: f32,
        cells: usize,
        c: char,
        color: Color,
        clip: Rect,
    ) {
        self.cell_char_in(
            font,
            (x, baseline),
            cell,
            CellSpan::new(cells),
            c,
            color,
            clip,
        );
    }

    /// Draws `c` in `span`, allowing an oversized glyph to borrow up to `span.spare` empty cells
    /// to its right before narrowing or scaling down.
    ///
    /// A glyph whose advance fits in `span.cells` ignores `span.spare` and is drawn identically to
    /// [`Self::cell_char`]. Box drawing and block elements also keep their own `span.cells` width.
    ///
    /// When `span.spare > 0`, the caller's `clip` and partial-redraw damage must cover all
    /// `span.cells + span.spare` cells, and repainting a changed trailing cell should also repaint
    /// this cell.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{CellSpan, Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let font = Font::mono(14.0);
    /// let cell = frame.metrics(font).cell;
    /// // Borrow one trailing empty cell when a symbol is wider than a single cell.
    /// frame.cell_char_in(font, (10.0, 30.0), cell, CellSpan::new(1).with_spare(1), '★', ink, clip);
    /// # });
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub fn cell_char_in(
        &mut self,
        font: Font,
        (x, baseline): (f32, f32),
        cell: f32,
        span: CellSpan,
        c: char,
        color: Color,
        clip: Rect,
    ) {
        let (kind, style, size) = font.parts();
        let width = cell * span.cells as f32;
        let max_width = cell * span.cells.saturating_add(span.spare) as f32;
        let resolved = self.glyphs.lookup_styled(kind, style, size, c);
        let synthesized = (self.slanted(style, resolved.slot), resolved.widen);
        let found = (resolved.slot, resolved.glyph);
        // A line or block as wide as its cell is stretched to the pixels of the cell, so that
        // neighbors meet with no seam; one wider, such as a two-cell block in one cell, keeps its
        // size and reaches into the next cell.
        if joins_neighbors(c) && (resolved.font_advance - width).abs() <= width / 10.0 {
            let fit = (width * self.scale).round().clamp(1.0, f32::from(u16::MAX)) as u16;
            let (oblique, widen) = synthesized;
            self.draw_glyph_at_size(
                (oblique, widen, 0, fit),
                (size, size),
                (x, baseline),
                c,
                found,
                color,
                clip,
            );
            return;
        }
        // Synthesized bold widens the advance, so a glyph filling its cell is judged without it.
        if resolved.font_advance <= width {
            let offset = ((width - resolved.advance) / 2.0).max(0.0);
            self.draw_glyph(
                synthesized,
                size,
                (x + offset, baseline),
                c,
                found,
                color,
                clip,
            );
        } else if joins_neighbors(c) {
            self.draw_glyph(synthesized, size, (x, baseline), c, found, color, clip);
        } else {
            self.draw_wide_cell_char(
                synthesized,
                size,
                (x, baseline),
                max_width,
                span.spare > 0,
                c,
                found,
                color,
                clip,
            );
        }
    }

    /// Draws `run` one character per cell of `cell` logical pixels from `x`.
    ///
    /// `(x, baseline)` is the left end of the first cell on the baseline. Each character,
    /// including spaces and controls, takes one cell and is drawn as [`Self::cell_char`] draws
    /// it in one cell. The font, color, clip, size and baseline are set up once for the run
    /// instead of once per character. Characters outside ASCII are drawn with [`Self::cell_char`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let font = Font::mono(14.0);
    /// let cell = frame.metrics(font).cell;
    /// frame.cell_ascii_run(font, (10.0, 30.0), cell, "let x = 1;", ink, clip);
    /// # });
    /// ```
    pub fn cell_ascii_run(
        &mut self,
        font: Font,
        (x, baseline): (f32, f32),
        cell: f32,
        run: &str,
        color: Color,
        clip: Rect,
    ) {
        if run.is_empty() {
            return;
        }
        let faded = self.faded(color);
        if faded.a <= 0.0 {
            return;
        }
        let (kind, style, size) = font.parts();
        let shared = self.glyph_run(size, baseline, faded, clip);
        // The slot-dependent values are reused while the slot stays the same, as it does for
        // almost every run.
        let mut cached: Option<(u8, bool, Raster, bool)> = None;
        for (column, c) in run.chars().enumerate() {
            let at = (x + column as f32 * cell, baseline);
            if !c.is_ascii() {
                self.cell_char(font, at, cell, 1, c, color, clip);
                continue;
            }
            if c.is_ascii_whitespace() || c.is_ascii_control() {
                continue;
            }
            let resolved = self.glyphs.lookup_styled(kind, style, size, c);
            let (slot, oblique, raster, hinted) = match cached {
                Some((slot, oblique, raster, hinted)) if slot == resolved.slot => {
                    (slot, oblique, raster, hinted)
                }
                _ => {
                    let oblique = self.slanted(style, resolved.slot);
                    let (raster, hinted) = self.glyphs.raster(
                        resolved.slot,
                        shared.size_quarters,
                        self.antialias,
                        self.opaque,
                    );
                    cached = Some((resolved.slot, oblique, raster, hinted));
                    (resolved.slot, oblique, raster, hinted)
                }
            };
            let synthesized = (oblique, resolved.widen);
            let found = (slot, resolved.glyph);
            if resolved.font_advance <= cell {
                let offset = ((cell - resolved.advance) / 2.0).max(0.0);
                let whole = self.glyphs.fonts.is_emoji_slot(slot);
                self.draw_run_glyph(
                    &shared,
                    synthesized,
                    (at.0 + offset, whole),
                    found,
                    (raster, hinted),
                );
            } else {
                self.draw_wide_cell_char(synthesized, size, at, cell, false, c, found, color, clip);
            }
        }
    }

    /// Fits a glyph whose advance exceeds its cells inside `x..x + width`, centering its ink when
    /// it fits, then narrowing a letter or digit, then scaling down. Shrunk letters and digits keep
    /// the baseline, while shrunk symbols keep the vertical center of their ink.
    #[cold]
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn draw_wide_cell_char(
        &mut self,
        (oblique, widen): (bool, u8),
        size: f32,
        (x, baseline): (f32, f32),
        width: f32,
        borrowed: bool,
        c: char,
        (slot, glyph): (u8, u16),
        color: Color,
        clip: Rect,
    ) {
        if self.faded(color).a <= 0.0 || c.is_whitespace() || c.is_control() {
            return;
        }
        let s = self.scale;
        let cell_x0 = pixel_round(x * s);
        // The width of the cells in whole pixels, the same wherever they fall: measured between
        // rounded edges it is a pixel apart from one cell to the next, and a repeated character
        // would be fitted to different sizes and wobble.
        let room = (width * s).round() as i32;
        if room <= 0 {
            return;
        }
        let (orig_q, logical) = crate::text::quantize(size);
        let (quarters, size_px) = crate::text::quantize(logical * s);
        let bin = super::brightness_bin(color);
        let gamma = &self.gamma.grayscale[usize::from(bin)];
        let mut key = GlyphKey {
            slot,
            glyph,
            size: quarters,
            subpixel: 0,
            oblique,
            widen,
            squeeze: 0,
            fit: 0,
            brightness_bin: bin,
            // Ink is measured the same however text is antialiased.
            raster: Raster::Grayscale,
            hinted: self.hinted(slot, quarters),
        };
        let Some(measured) = self.glyphs.get(key, size_px, size, gamma) else {
            return;
        };
        let (mut left, mut width_px, mut draw_size) =
            (i32::from(measured.left), i32::from(measured.width), size);
        let orig_center = f32::from(measured.top) - f32::from(measured.height) / 2.0;
        let ink_x0 = pixel((x * s).floor()) + left;
        let ink_x1 = pixel((x * s).ceil()) + left + width_px;
        let at = if ink_x0 >= cell_x0 && ink_x1 <= cell_x0 + room {
            (x, baseline)
        } else {
            let mut draw_baseline = baseline;
            if width_px > room && narrowable(c) {
                // The width says how much to take off, but not what slant and soft edges add.
                key.squeeze = squeeze_for(room, width_px);
                loop {
                    let Some(narrowed) = self.glyphs.get(key, size_px, size, gamma) else {
                        return;
                    };
                    (left, width_px) = (i32::from(narrowed.left), i32::from(narrowed.width));
                    if width_px <= room || key.squeeze == MAX_SQUEEZE {
                        break;
                    }
                    key.squeeze += 1;
                }
            }
            if width_px > room {
                let mut scaled_center = orig_center;
                let (q, _) = crate::text::quantize(logical * room as f32 / width_px as f32);
                let mut q = q.min(orig_q.saturating_sub(1)).max(1);
                for step in 0..3 {
                    draw_size = q as f32 / 4.0;
                    let (quarters, size_px) = crate::text::quantize(draw_size * s);
                    (key.size, key.hinted) = (quarters, self.hinted(slot, quarters));
                    let Some(scaled) = self.glyphs.get(key, size_px, size, gamma) else {
                        return;
                    };
                    (left, width_px) = (i32::from(scaled.left), i32::from(scaled.width));
                    scaled_center = f32::from(scaled.top) - f32::from(scaled.height) / 2.0;
                    if width_px <= room || q == 1 || step == 2 {
                        break;
                    }
                    q -= 1;
                }
                if !c.is_alphanumeric() {
                    // Keep scaled symbols vertically centered on their original ink, while letters
                    // and digits stay on the baseline.
                    let shift = pixel_round(scaled_center - orig_center);
                    draw_baseline = (pixel_round(baseline * s) + shift) as f32 / s;
                }
            }
            let target = if borrowed && width_px <= room && key.squeeze == 0 && draw_size == size {
                // Keep a borrowed full-size glyph anchored to its first cell instead of centering
                // it across the borrowed trailing cells.
                ink_x0.clamp(cell_x0, cell_x0 + room - width_px)
            } else {
                cell_x0 + (room - width_px) / 2
            };
            // Whole physical pixel pen position snaps to subpixel 0 in `draw_glyph`, which reuses
            // the measured cache entry for grayscale text.
            ((target - left) as f32 / s, draw_baseline)
        };
        self.draw_glyph_at_size(
            (oblique, widen, key.squeeze, 0),
            (draw_size, size),
            at,
            c,
            (slot, glyph),
            color,
            clip,
        );
    }

    /// Draws `text`, shaped, in `cells` cells of `cell` logical pixels from `x`, centered when
    /// narrower.
    ///
    /// For what one character cannot say: a letter with its marks, an Indic conjunct, or any
    /// cluster [`Self::clusters`] gives. The cells it needs come from its width, which its
    /// characters' widths do not tell.
    ///
    /// Scripts whose letters join, such as Devanagari, Khmer and Myanmar, read best when a
    /// whole word is drawn at once in the cells its width needs: cluster by cluster, each is
    /// centered in its own cells and gaps open inside the word.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let font = Font::mono(14.0);
    /// let cell = frame.metrics(font).cell;
    /// let line = "ที่นี่ क्ष";
    /// let mut clusters = Vec::new();
    /// frame.clusters(font, line, Direction::of(line), |cluster| clusters.push(cluster));
    /// let mut column = 0;
    /// for cluster in clusters {
    ///     let cells = (cluster.width / cell).ceil().max(1.0) as usize;
    ///     let at = (10.0 + column as f32 * cell, 30.0);
    ///     frame.cell_text(font, at, cell, cells, &line[cluster.range], ink, clip);
    ///     column += cells;
    /// }
    /// # });
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub fn cell_text(
        &mut self,
        font: Font,
        (x, baseline): (f32, f32),
        cell: f32,
        cells: usize,
        text: &str,
        color: Color,
        clip: Rect,
    ) {
        let (kind, style, size) = font.letter_spacing(0.0).parts();
        let dir = Some(Direction::of(text));
        let line = self.glyphs.line(kind, style, size, text, dir);
        let offset = ((cell * cells as f32 - line.width) / 2.0).max(0.0);
        self.draw_line(style, size, (x + offset, baseline), &line, color, clip);
    }

    /// Passes the clusters of `text` to `each`, as
    /// [`FontSystem::clusters`](crate::FontSystem::clusters) does.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let mut count = 0;
    /// frame.clusters(Font::mono(14.0), "abc", Direction::Ltr, |_| count += 1);
    /// assert_eq!(count, 3);
    /// # });
    /// ```
    pub fn clusters(
        &mut self,
        font: Font,
        text: &str,
        dir: Direction,
        each: impl FnMut(TextCluster),
    ) {
        self.glyphs.clusters(font.parts(), text, dir, each);
    }

    /// Draws the emoji sequence `unit` in `cells` cells of `cell` logical pixels from `x`, and
    /// returns whether it was drawn.
    ///
    /// The emoji font composes it. A narrower picture is centered in the cells it needs, a wider
    /// one scaled down to fit. Returns `false`, to draw per character, for sequences with text
    /// presentation or without an emoji font.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let cell = frame.metrics(Font::mono(14.0)).cell;
    /// let family = "👨\u{200d}👩\u{200d}👧";
    /// if !frame.cell_sequence(14.0, (10.0, 30.0), cell, 2, family, ink, clip) {
    ///     // Draw each character with `cell_char` instead.
    /// }
    /// # });
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub fn cell_sequence(
        &mut self,
        size: f32,
        (x, baseline): (f32, f32),
        cell: f32,
        cells: usize,
        unit: &str,
        color: Color,
        clip: Rect,
    ) -> bool {
        let Some(shaped) = self.glyphs.shaped(size, unit) else {
            return false;
        };
        let room = cell * cells.max(1) as f32;
        let advance = shaped.advance() * size;
        let draw_size = if advance > room {
            size * room / advance
        } else {
            size
        };
        let advance = advance.min(room);
        // A joined sequence may take more cells than its picture: center it in those it needs.
        let used = (advance / cell).ceil().max(1.0) * cell;
        let at = (x + (used.min(room) - advance) / 2.0, baseline);
        let base = unit.chars().next().unwrap_or(' ');
        self.draw_shaped((draw_size, size), at, (&shaped, base), color, clip);
        true
    }

    /// Draws the symbol run `run` in the style `style` with the font's ligatures, one character
    /// per cell of `cell` logical pixels, and returns whether it was drawn.
    ///
    /// `(x, baseline)` is the left end of the first cell on the baseline. Ligature glyphs sit on
    /// their characters' cells, so columns stay put. Returns `false`, to draw per character, when
    /// the font has no ligature for the run or a character needs a fallback font.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let cell = frame.metrics(Font::mono(14.0)).cell;
    /// let run = "=>";
    /// let at = (10.0, 30.0);
    /// if !frame.cell_ligatures(Font::mono(14.0), at, cell, run, ink, clip) {
    ///     for (column, c) in run.chars().enumerate() {
    ///         let x = 10.0 + column as f32 * cell;
    ///         frame.cell_char(Font::mono(14.0), (x, 30.0), cell, 1, c, ink, clip);
    ///     }
    /// }
    /// # });
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub fn cell_ligatures(
        &mut self,
        font: Font,
        (x, baseline): (f32, f32),
        cell: f32,
        run: &str,
        color: Color,
        clip: Rect,
    ) -> bool {
        let (kind, style, size) = font.parts();
        let Some(ligated) = self.glyphs.ligatures(kind, style.italic, size, run) else {
            return false;
        };
        for &(at, glyph, dx, dy) in &ligated.glyphs {
            let pen = (x + at as f32 * cell + dx * size, baseline - dy * size);
            // A run is a few symbols long.
            let base = run.chars().nth(at).unwrap_or(' ');
            let synthesized = (self.slanted(style, ligated.slot), 0);
            self.draw_glyph(
                synthesized,
                size,
                pen,
                base,
                (ligated.slot, glyph),
                color,
                clip,
            );
        }
        true
    }
}

/// Whether `c` is a letter or digit that stays itself when narrowed. East Asian wide characters
/// and enclosed ones, whose circles would turn into ovals, are scaled down instead.
fn narrowable(c: char) -> bool {
    c.is_alphanumeric()
        && !full_width(c)
        && !matches!(
            c,
            '\u{2460}'..='\u{24ff}' | '\u{2776}'..='\u{2793}' | '\u{1f100}'..='\u{1f1ff}'
        )
}

fn joins_neighbors(c: char) -> bool {
    matches!(
        c,
        '\u{2500}'..='\u{257f}'
            | '\u{2580}'..='\u{259f}'
            | '\u{e0a0}'..='\u{e0d7}'
            | '\u{1fb00}'..='\u{1fbff}'
    )
}

#[cfg(test)]
mod tests;
