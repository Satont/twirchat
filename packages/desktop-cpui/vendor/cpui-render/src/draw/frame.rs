//! Drawing a frame: converts logical to physical pixels for [`Canvas`].

use crate::text::emoji as sequence;

use std::mem::take;
use std::ops::Range;
use std::sync::Arc;

use crate::cache::StrokeCache;
use crate::draw::canvas::{
    BLEND_COST, Canvas, Covered, IRect, Ink, Scratch, Shade, Stroke, Tinted, Wall, corner_tiles,
    stroke_area,
};
use crate::geometry::{Corners, pixel, pixel_round, round_half_up};
use crate::gradient::{self, ColorStop, Fine, GradientShape, Layout};
use crate::parallel;
use crate::renderer::GammaTables;
use crate::text::antialias::Raster;
use crate::text::glyphs::{GlyphCache, GlyphFormat, GlyphKey, RangeLine, Shaped};
use crate::text::line::{Direction, LineGlyph, ShapedLine, needs_line};
use crate::text::punctuation::PunctuationContext;
use crate::text::{FontStyle, Metrics};
use crate::vector::{Paint, push_rounded_rect, raster_bounds, rasterize_to_canvas, with_dots};
use crate::{Color, FillRule, Font, FontKind, Path, Rect, StrokeStyle, TextAntialias};

mod cells;
mod effects;

pub use cells::CellSpan;
pub use effects::Capture;

/// Pending glyphs are blended on reaching this count.
const PENDING_LIMIT: usize = 4096;

pub(crate) struct GlyphOp {
    data: Arc<[u8]>,
    /// Bitmap area in physical pixels.
    area: IRect,
    clip: IRect,
    /// `0xAARRGGBB`, or opacity (0–255) for color glyphs.
    color: u32,
    format: GlyphFormat,
}

/// Values shared by the glyphs of one run of cells, computed once for the run.
struct GlyphRun {
    color: Color,
    clip: IRect,
    scale: f32,
    baseline_px: i32,
    size: f32,
    size_px: f32,
    /// Physical pixel font size in quarter pixels.
    size_quarters: u32,
}

/// Glyphs queued for parallel blending; blend them before drawing anything that overlaps.
#[derive(Default)]
pub(crate) struct Pending {
    ops: Vec<GlyphOp>,
    /// Bounds of the visible parts.
    bounds: Option<IRect>,
    pixels: usize,
}

/// The drawing context of one frame: canvas, glyph cache, coverage tables and clip.
///
/// Draws in call order, within the clip of [`Frame::within`] and the opacity of
/// [`Frame::with_opacity`].
///
/// # Examples
///
/// ```
/// # use cpui_render::{Color, Rect};
/// # cpui_render::doctest::frame(|frame| {
/// let card = Rect::new(20.0, 20.0, 160.0, 80.0);
/// frame.rounded(card, 8.0, Color::hex(0xf4f4f5));
/// frame.rect(Rect::new(20.0, 60.0, 160.0, 1.0), Color::hex(0xe4e4e7));
/// # });
/// ```
pub struct Frame<'a> {
    pub(crate) canvas: Canvas<'a>,
    /// Caches, buffers and tables borrowed from [`Renderer`](crate::Renderer).
    pub(crate) glyphs: &'a mut GlyphCache,
    pub(crate) strokes: &'a mut StrokeCache,
    pub(crate) scratch: &'a mut Scratch,
    /// DirectWrite 16-bucket coverage tables for grayscale and subpixel text.
    pub(crate) gamma: &'a GammaTables,
    pub(crate) antialias: TextAntialias,
    /// Whether the canvas is opaque, as subpixel text needs.
    pub(crate) opaque: bool,
    /// Scale factor.
    pub(crate) scale: f32,
    /// In logical pixels.
    pub(crate) bounds: Rect,
    /// Nothing draws outside it, in physical pixels; see [`Frame::within`].
    pub(crate) limit: IRect,
    /// Whole physical pixels everything drawn moves by; see [`Frame::shifted`].
    pub(crate) shift: (i32, i32),
    /// 0–1; see [`Frame::with_opacity`].
    pub(crate) opacity: f32,
    /// `0xAARRGGBB`.
    pub(crate) background: u32,
    /// Base rectangles already filled with the background; see [`Frame::base`].
    pub(crate) based: &'a [(IRect, u32)],
    /// `Some` queues glyphs for parallel blending.
    pub(crate) pending: Option<&'a mut Pending>,
    /// Backdrop colors move toward and the share of the own color kept; see [`Frame::with_fade`].
    pub(crate) toward: Option<(Color, f32)>,
    /// The background image layer, if any.
    pub(crate) wall: Option<Wall<'a>>,
}

impl<'a> Frame<'a> {
    /// Returns what a surface of the faded `color` writes with the background image showing
    /// through it; `None` without an image, or when the color is not opaque and is blended.
    fn tinted(&self, color: Color) -> Option<Tinted<'a>> {
        let wall = self.wall?;
        (color.a >= 1.0).then(|| wall.tinted(color))
    }
}

impl Frame<'_> {
    pub(crate) fn flush(&mut self) {
        let Some(pending) = self.pending.as_deref_mut() else {
            return;
        };
        let Some(bounds) = pending.bounds.take() else {
            return;
        };
        let (shape, stride, threads) =
            (self.canvas.shape(), self.canvas.stride, self.canvas.threads);
        let subpixel_gammas = &self.gamma.subpixel;
        let (ops, work) = (&pending.ops, pending.pixels * BLEND_COST);
        let lines = self.canvas.lines(bounds.y0, bounds.y1);
        parallel::bands(lines, stride, threads, work, |first, band| {
            let mut band = Canvas::band(band, bounds.y0 as usize + first, shape);
            for op in ops {
                band.glyph(
                    op.format,
                    op.area,
                    &op.data,
                    op.color,
                    op.clip,
                    subpixel_gammas,
                );
            }
        });
        pending.ops.clear();
        pending.pixels = 0;
    }

    /// Blends queued glyphs that overlap `area`, preserving draw order.
    fn settle(&mut self, area: IRect) {
        let overlaps = (self.pending.as_deref())
            .and_then(|p| p.bounds)
            .is_some_and(|bounds| !bounds.intersect(area).is_empty());
        if overlaps {
            self.flush();
        }
    }

    /// Returns the canvas bounds in logical pixels, origin top left (the whole window on screen).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Color;
    /// # cpui_render::doctest::frame(|frame| {
    /// let all = frame.bounds();
    /// frame.rect(all, Color::hex(0xfafafa));
    /// # });
    /// ```
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// The physical pixels `rect` fills.
    pub(crate) fn area(&self, rect: Rect) -> IRect {
        rect.to_pixels(self.scale).translate(self.shift)
    }

    /// The physical pixels drawing is limited to with `clip`.
    pub(crate) fn clip(&self, clip: Rect) -> IRect {
        if clip.w <= 0.0 || clip.h <= 0.0 {
            return IRect::new(0, 0, 0, 0);
        }
        clip.to_pixels_outer(self.scale).translate(self.shift).intersect(self.limit)
    }

    /// Whether drawing `rect` could reach any pixel being redrawn: a partial redraw draws each
    /// changed part in turn, and what cannot reach it is skipped rather than drawn and clipped.
    /// Logical pixels, where they are drawn. For `cpui`.
    #[doc(hidden)]
    pub fn damaged(&self, rect: Rect) -> bool {
        let area = rect.to_pixels_outer(self.scale).translate(self.shift);
        !area.intersect(self.canvas.region).intersect(self.limit).is_empty()
    }

    /// [`Self::limit`] in logical pixels, where it is before the shift.
    pub(crate) fn limit_rect(&self) -> Rect {
        let (s, l) = (
            self.scale,
            self.limit.translate((-self.shift.0, -self.shift.1)),
        );
        Rect::new(
            l.x0 as f32 / s,
            l.y0 as f32 / s,
            (l.x1 - l.x0) as f32 / s,
            (l.y1 - l.y0) as f32 / s,
        )
    }

    /// Runs `paint` with drawing limited to `clip`, whatever clip each call passes, and returns its
    /// result.
    ///
    /// Calls nest, and an inner clip never exceeds the outer one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// // Draw only in the top half.
    /// frame.within(Rect::new(0.0, 0.0, 300.0, 100.0), |frame| {
    ///     frame.rounded(Rect::new(50.0, 50.0, 200.0, 100.0), 50.0, Color::hex(0x2563eb));
    /// });
    /// # });
    /// ```
    pub fn within<R>(&mut self, clip: Rect, paint: impl FnOnce(&mut Self) -> R) -> R {
        let outer = self.limit;
        self.limit = self.clip(clip);
        let result = paint(self);
        self.limit = outer;
        result
    }

    /// Runs `paint` with drawing limited to `clip`, only if that reaches what is being redrawn: a
    /// partial redraw draws each changed part in turn. For the custom areas of `cpui`.
    #[doc(hidden)]
    pub fn within_damage(&mut self, clip: Rect, paint: impl FnOnce(&mut Self)) {
        self.within(clip, |frame| {
            if !frame.limit.intersect(frame.canvas.region).is_empty() {
                paint(frame);
            }
        });
    }

    /// Runs `paint` with what it draws moved by `shift` whole physical pixels and limited to
    /// `clip`, physical pixels `(x0, y0, x1, y1)` of the frame, and returns its result.
    ///
    /// What is drawn at the same place then covers the same pixels, moved, at any scale: content
    /// scrolled so can be copied instead of drawn again. For the scroll areas of `cpui`.
    #[doc(hidden)]
    pub fn shifted<R>(
        &mut self,
        shift: (i32, i32),
        (x0, y0, x1, y1): (i32, i32, i32, i32),
        paint: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let outer = (self.limit, self.shift);
        self.limit = self.limit.intersect(IRect { x0, y0, x1, y1 });
        self.shift = (outer.1.0 + shift.0, outer.1.1 + shift.1);
        let result = paint(self);
        (self.limit, self.shift) = outer;
        result
    }

    /// Runs `paint` at `scale` physical pixels per local logical pixel, moved by `shift` whole
    /// physical pixels and limited to `clip`, physical pixels `(x0, y0, x1, y1)` of the frame,
    /// and returns its result. For transformed subtrees of `cpui`.
    #[doc(hidden)]
    pub fn transformed<R>(
        &mut self,
        scale: f32,
        shift: (i32, i32),
        (x0, y0, x1, y1): (i32, i32, i32, i32),
        paint: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let outer = (self.scale, self.bounds, self.limit, self.shift);
        self.limit = self.limit.intersect(IRect { x0, y0, x1, y1 });
        self.scale = scale;
        self.shift = (outer.3.0 + shift.0, outer.3.1 + shift.1);
        self.bounds = Rect::new(
            -self.shift.0 as f32 / scale,
            -self.shift.1 as f32 / scale,
            self.canvas.width as f32 / scale,
            self.canvas.height as f32 / scale,
        );
        let result = paint(self);
        (self.scale, self.bounds, self.limit, self.shift) = outer;
        result
    }

    /// Runs `paint` clipped to the rounded rectangle `rect` (moved by `shift` whole physical
    /// pixels) with corner `radius` (logical pixels), within `clip` (physical pixels), and returns
    /// its result.
    ///
    /// Saves only the four corner squares before `paint` and blends them back outside the corner
    /// arcs afterward, so nesting allocates nothing once its buffer has grown. For clipping
    /// containers of `cpui`.
    #[doc(hidden)]
    pub fn within_rounded<R>(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        shift: (i32, i32),
        (x0, y0, x1, y1): (i32, i32, i32, i32),
        paint: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let radii = self.physical(radius.into());
        let outer = self.limit;
        let area = rect
            .to_pixels(self.scale)
            .translate((self.shift.0 + shift.0, self.shift.1 + shift.1));
        let clip = outer.intersect(IRect { x0, y0, x1, y1 }).intersect(area);
        // The corners as they are before `paint`, to be put back outside the arcs after it.
        let corners = corner_tiles(area, radii).map(|(r, tiles)| {
            let none = IRect::new(0, 0, 0, 0);
            let tiles = tiles.map(|tile| self.canvas.visible(tile, clip).unwrap_or(none));
            let bounds = tiles.into_iter().fold(none, IRect::union);
            // Glyphs not yet drawn there go under the corners.
            self.settle(bounds);
            let base = self.scratch.corners.len();
            for tile in tiles.into_iter().filter(|tile| !tile.is_empty()) {
                self.canvas.copy_append(tile, &mut self.scratch.corners);
            }
            (r, tiles, bounds, base)
        });
        self.limit = clip;
        let result = paint(self);
        self.limit = outer;
        if let Some((r, tiles, bounds, base)) = corners {
            // As do the glyphs drawn inside.
            self.settle(bounds);
            let saved = &self.scratch.corners[base..];
            self.canvas.restore_rounded_corners(area, r, tiles, saved);
            self.scratch.corners.truncate(base);
        }
        result
    }

    /// Runs `paint` at `opacity` (0–1, multiplied with the outer one).
    ///
    /// Each part fades separately, so overlaps look darker than a single faded layer.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// frame.with_opacity(0.5, |frame| {
    ///     frame.rect(Rect::new(0.0, 0.0, 100.0, 40.0), Color::hex(0x2563eb));
    /// });
    /// # });
    /// ```
    pub fn with_opacity<R>(&mut self, opacity: f32, paint: impl FnOnce(&mut Self) -> R) -> R {
        let outer = self.opacity;
        self.opacity = outer * opacity.clamp(0.0, 1.0);
        let result = paint(self);
        self.opacity = outer;
        result
    }

    /// Returns `color` with the opacity of [`Self::with_opacity`] and the fade of
    /// [`Self::with_fade`] applied.
    pub(crate) fn faded(&self, color: Color) -> Color {
        let color = match self.toward {
            Some((b, k)) => Color {
                r: b.r + (color.r - b.r) * k,
                g: b.g + (color.g - b.g) * k,
                b: b.b + (color.b - b.b) * k,
                a: color.a,
            },
            None => color,
        };
        color.alpha(color.a * self.opacity)
    }

    /// Returns the opacity (0–255) images are drawn with.
    pub(crate) fn pixel_opacity(&self) -> u32 {
        let fade = self.toward.map_or(1.0, |(_, k)| k);
        (self.opacity * fade * 255.0).round() as u32
    }

    /// Returns the scale factor: physical pixels per logical pixel.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui_render::doctest::frame(|frame| {
    /// // A line one physical pixel wide is 1 / scale factor logical pixels wide.
    /// let hairline = 1.0 / frame.scale();
    /// assert!(hairline > 0.0);
    /// # });
    /// ```
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Draws a non-premultiplied RGBA image unscaled, top left at `(x, y)` (logical, rounded to
    /// physical pixels).
    ///
    /// `width` and `height` are physical pixels. Nothing is drawn outside `clip`, or at all when
    /// `rgba` is shorter than `width * height * 4` bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui_render::doctest::frame(|frame| {
    /// // A 2 × 2 checkerboard drawn as is at (10, 10).
    /// let rgba = [0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255];
    /// let clip = frame.bounds();
    /// frame.pixels((10.0, 10.0), 2, 2, &rgba, clip);
    /// # });
    /// ```
    pub fn pixels(&mut self, (x, y): (f32, f32), width: u32, height: u32, rgba: &[u8], clip: Rect) {
        let opacity = self.pixel_opacity();
        if opacity == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
            return;
        }
        let area = IRect::new(
            pixel_round(x * self.scale) + self.shift.0,
            pixel_round(y * self.scale) + self.shift.1,
            width as i32,
            height as i32,
        );
        let clip = self.clip(clip);
        self.settle(area.intersect(clip));
        self.canvas.rgba(area, rgba, opacity, clip);
    }

    /// Draws a non-premultiplied RGBA image scaled to `rect` (logical pixels), unfiltered.
    ///
    /// Nothing is drawn outside `clip`, or at all when `rgba` is shorter than `width * height * 4`
    /// bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Rect;
    /// # cpui_render::doctest::frame(|frame| {
    /// // Scale a 2 × 2 image up to 40 × 40.
    /// let rgba = [255_u8; 16];
    /// let clip = frame.bounds();
    /// frame.pixels_scaled(Rect::new(10.0, 10.0, 40.0, 40.0), 2, 2, &rgba, clip);
    /// # });
    /// ```
    pub fn pixels_scaled(&mut self, rect: Rect, width: u32, height: u32, rgba: &[u8], clip: Rect) {
        let opacity = self.pixel_opacity();
        let size = (width as usize, height as usize);
        if opacity == 0 || rgba.len() < size.0 * size.1 * 4 {
            return;
        }
        let area = self.area(rect);
        let clip = self.clip(clip);
        self.settle(area.intersect(clip));
        self.canvas.rgba_scaled(area, size, rgba, opacity, clip);
    }

    /// Draws the base layer: the opaque rectangles `rects` that lie directly on the background,
    /// later ones on top, such as the panes of a window. Must be the frame's first drawing.
    ///
    /// Declared beforehand with [`Renderer::base_next_frame`](crate::Renderer::base_next_frame),
    /// they are filled together with the background in one pass, and this returns at once. A
    /// differing declaration refills the background first; the image is the same either way.
    /// They are surfaces ([`Self::surface`]).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui_render::{Color, Rect, Renderer};
    ///
    /// # fn main() -> Result<(), cpui_render::Error> {
    /// let mut renderer = Renderer::offscreen(300.0, 200.0, 1.0, Color::hex(0xffffff))?;
    /// let panes = [(Rect::new(0.0, 0.0, 80.0, 200.0), Color::hex(0xf4f4f5))];
    /// renderer.base_next_frame(&panes);
    /// renderer.draw(|frame| {
    ///     frame.base(&panes);
    ///     // The rest of the frame.
    /// });
    /// # Ok(())
    /// # }
    /// ```
    pub fn base(&mut self, rects: &[(Rect, Color)]) {
        let scale = self.scale;
        let painted = self.based.len() == rects.len()
            && (self.based.iter().zip(rects)).all(|(&(area, argb), &(rect, color))| {
                area == rect.to_pixels(scale) && argb == color.argb()
            });
        if painted {
            return;
        }
        self.flush();
        if !self.based.is_empty() {
            if self.canvas.alpha {
                // No background to fill: the canvas clears, and the opaque rects follow.
                let all = IRect::new(0, 0, self.canvas.width as i32, self.canvas.height as i32);
                self.canvas.clear(all);
            } else {
                let all = IRect::new(0, 0, self.canvas.width as i32, self.canvas.height as i32);
                let background = self.background | 0xff00_0000;
                let tint = self.wall.map(|wall| wall.tinted(Color::hex(background & 0x00ff_ffff)));
                self.canvas.rect(all, background, all, None, tint);
            }
        }
        for &(rect, color) in rects {
            self.surface(rect, color);
        }
    }

    /// Draws a rectangle with square corners, clipped to [`Self::bounds`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// frame.rect(Rect::new(0.0, 39.0, 300.0, 1.0), Color::hex(0xe4e4e7));
    /// # });
    /// ```
    pub fn rect(&mut self, rect: Rect, color: Color) {
        self.fill(rect, Corners::default(), color, None, false);
    }

    /// Draws a rounded rectangle with corner radius `radius` (logical pixels).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// frame.rounded(Rect::new(10.0, 10.0, 80.0, 32.0), 6.0, Color::hex(0x2563eb));
    /// # });
    /// ```
    pub fn rounded(&mut self, rect: Rect, radius: impl Into<Corners>, color: Color) {
        self.fill(rect, radius.into(), color, None, false);
    }

    /// Draws a rectangle inside `clip`, rounded where `radius`, one or per corner ([`Corners`]),
    /// is above 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let visible = Rect::new(0.0, 0.0, 300.0, 50.0);
    /// frame.rect_clipped(Rect::new(10.0, 30.0, 80.0, 40.0), 6.0, Color::hex(0x2563eb), visible);
    /// // A tab with only its top corners rounded.
    /// let tab = Rect::new(100.0, 10.0, 80.0, 30.0);
    /// frame.rect_clipped(tab, [6.0, 6.0, 0.0, 0.0], Color::hex(0xffffff), visible);
    /// # });
    /// ```
    pub fn rect_clipped(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        color: Color,
        clip: Rect,
    ) {
        self.fill(rect, radius.into(), color, Some(clip), false);
    }

    /// Use [`Self::rect_clipped`], which takes per-corner `radii` too.
    ///
    /// Draws a rectangle inside `clip` with per-corner `radii`: top left, top right, bottom right,
    /// bottom left.
    #[deprecated(
        since = "0.2.0",
        note = "use `rect_clipped` with `Corners` or `[f32; 4]`"
    )]
    pub fn rect_corners(&mut self, rect: Rect, radii: [f32; 4], color: Color, clip: Rect) {
        self.rect_clipped(rect, radii, color, clip);
    }

    /// Fills `rect` with `color` as a surface of the window: the background image
    /// ([`Renderer::set_wallpaper`](crate::Renderer::set_wallpaper)) shows through it, as through
    /// the window's background. Without an image it is [`Self::rect`].
    ///
    /// Draw the areas of the window itself with it, such as a sidebar or the page, and what
    /// floats above them (menus, dialogs, cards) with [`Self::rect`] and [`Self::rounded`]. A
    /// surface erases what is beneath it, so drawing one again restores the image there. Inside
    /// [`Self::with_opacity`] it blends as a plain color.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// // The sidebar shows the image; the menu over it does not.
    /// frame.surface(Rect::new(0.0, 0.0, 80.0, 200.0), Color::hex(0xf4f4f5));
    /// frame.rounded(Rect::new(40.0, 40.0, 120.0, 80.0), 8.0, Color::hex(0xffffff));
    /// # });
    /// ```
    pub fn surface(&mut self, rect: Rect, color: Color) {
        self.fill(rect, Corners::default(), color, None, true);
    }

    /// Like [`Self::surface`], inside `clip` and rounded when `radius` is above 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let visible = Rect::new(0.0, 0.0, 300.0, 50.0);
    /// let pane = Rect::new(10.0, 30.0, 80.0, 40.0);
    /// frame.surface_clipped(pane, 6.0, Color::hex(0xffffff), visible);
    /// # });
    /// ```
    pub fn surface_clipped(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        color: Color,
        clip: Rect,
    ) {
        self.fill(rect, radius.into(), color, Some(clip), true);
    }

    /// Fills a rectangle; as a surface, with the background image showing through.
    fn fill(
        &mut self,
        rect: Rect,
        radius: Corners,
        color: Color,
        clip: Option<Rect>,
        surface: bool,
    ) {
        let color = self.faded(color);
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 {
            return;
        }

        let area = self.area(rect);
        let clip = clip.map_or(self.limit, |c| self.clip(c));
        self.settle(area.intersect(clip));

        let tint = surface.then(|| self.tinted(color)).flatten();
        if radius.max() > 0.0 {
            let radii = self.physical(radius);
            self.canvas.rounded_rect(area, radii, color.argb(), clip, None, tint);
        } else {
            self.canvas.rect(area, color.argb(), clip, None, tint);
        }
    }

    /// Returns the pixels the opaque rounded rectangle `rect` surely covers, so drawing beneath it
    /// can skip them.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let card = Rect::new(20.0, 20.0, 160.0, 80.0);
    /// let covered = frame.covered(card, 8.0);
    /// frame.shadow(card, 8.0, 12.0, 2.0, Color::hex(0x000000).alpha(0.1), Some(covered));
    /// frame.rounded(card, 8.0, Color::hex(0xffffff));
    /// # });
    /// ```
    pub fn covered(&self, rect: Rect, radius: impl Into<Corners>) -> Covered {
        Covered::new(self.area(rect), self.physical(radius.into()))
    }

    /// `radius` in physical pixels, from the top left, clockwise.
    fn physical(&self, radius: Corners) -> [f32; 4] {
        radius.to_array().map(|r| r * self.scale)
    }

    /// Draws a rounded rectangle, skipping the pixels in `covered`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let card = Rect::new(20.0, 20.0, 160.0, 80.0);
    /// let covered = frame.covered(card, 8.0);
    /// // Draw a border one pixel larger than the card, skipping what the card covers.
    /// frame.rect_except(card.inset(-1.0, -1.0), 9.0, Color::hex(0xe4e4e7), covered);
    /// frame.rounded(card, 8.0, Color::hex(0xffffff));
    /// # });
    /// ```
    pub fn rect_except(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        color: Color,
        covered: Covered,
    ) {
        let color = self.faded(color);
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 {
            return;
        }
        let area = self.area(rect);
        let clip = self.limit;
        let radii = self.physical(radius.into());
        self.settle(area.intersect(clip));
        (self.canvas).rounded_rect(area, radii, color.argb(), clip, Some(covered), None);
    }

    /// Fills outside the corner arcs of `rect` with `color`, rounding content already drawn there.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let photo = Rect::new(10.0, 10.0, 120.0, 80.0);
    /// frame.rect(photo, Color::hex(0x2563eb));
    /// // Trim the corners with the background color.
    /// frame.round_corners(photo, 8.0, Color::hex(0xffffff));
    /// # });
    /// ```
    pub fn round_corners(&mut self, rect: Rect, radius: impl Into<Corners>, color: Color) {
        self.trim_corners(rect, radius.into(), color, false);
    }

    /// Like [`Self::round_corners`], filling with `color` as a surface ([`Self::surface`]): the
    /// background image shows outside the arcs.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let page = Color::hex(0xffffff);
    /// frame.surface(frame.bounds(), page);
    /// let photo = Rect::new(10.0, 10.0, 120.0, 80.0);
    /// frame.rect(photo, Color::hex(0x2563eb));
    /// frame.round_surface_corners(photo, 8.0, page);
    /// # });
    /// ```
    pub fn round_surface_corners(&mut self, rect: Rect, radius: impl Into<Corners>, color: Color) {
        self.trim_corners(rect, radius.into(), color, true);
    }

    fn trim_corners(&mut self, rect: Rect, radius: Corners, color: Color, surface: bool) {
        let color = self.faded(color);
        if rect.w <= 0.0 || rect.h <= 0.0 || color.a <= 0.0 {
            return;
        }
        let area = self.area(rect);
        let clip = self.limit;
        self.settle(area.intersect(clip));
        let tint = surface.then(|| self.tinted(color)).flatten();
        let radii = self.physical(radius);
        (self.canvas).round_corners(area, radii, color.argb(), clip, tint);
    }

    /// Draws lines, circles and arcs with a pen `width` logical pixels wide.
    ///
    /// Icon-sized sets are cached as coverage masks, with the same result as direct stroking.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Stroke};
    /// # cpui_render::doctest::frame(|frame| {
    /// use std::f32::consts::PI;
    ///
    /// let shapes = [
    ///     Stroke::Line(10.0, 10.0, 50.0, 10.0),
    ///     Stroke::Circle(30.0, 40.0, 12.0),
    ///     Stroke::Arc(80.0, 40.0, 12.0, -PI, 0.0),
    /// ];
    /// let clip = frame.bounds();
    /// frame.stroke(&shapes, 2.0, Color::hex(0x18181b), clip);
    /// # });
    /// ```
    pub fn stroke(&mut self, shapes: &[Stroke], width: f32, color: Color, clip: Rect) {
        let color = self.faded(color);
        if color.a <= 0.0 || width.is_nan() || width <= 0.0 {
            return;
        }

        let (clip, shift) = (self.clip(clip), self.shift);
        let bounds = stroke_area(shapes, width, self.scale)
            .map_or(clip, |area| area.translate(shift).intersect(clip));
        self.settle(bounds);
        match self.strokes.get(shapes, width, self.scale, &mut self.scratch.vector) {
            // Stroke coverage is linear: no text gamma.
            Some((area, mask)) => {
                (self.canvas).coverage(area.translate(shift), mask, color.argb(), clip);
            }
            None => {
                let vector = &mut self.scratch.vector;
                (self.canvas).stroke(shapes, width, self.scale, shift, color.argb(), clip, vector);
            }
        }
    }

    /// Fills `path` (logical pixels) with `color` inside `clip`, using `rule`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, FillRule, Path};
    /// # cpui_render::doctest::frame(|frame| {
    /// let mut path = Path::new();
    /// path.move_to(10.0, 50.0).quad_to(50.0, 10.0, 90.0, 50.0).close();
    /// let clip = frame.bounds();
    /// frame.fill_path(&path, FillRule::NonZero, Color::hex(0x2563eb), clip);
    /// # });
    /// ```
    pub fn fill_path(&mut self, path: &Path, rule: FillRule, color: Color, clip: Rect) {
        self.draw_path(path.data(), (0.0, 0.0), Paint::Fill(rule), color, clip);
    }

    /// Strokes `path` (logical pixels) with `style` and `color` inside `clip`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, LineCap, LineJoin, Path, StrokeStyle};
    /// # cpui_render::doctest::frame(|frame| {
    /// let mut path = Path::new();
    /// path.move_to(10.0, 30.0).cubic_to(30.0, 10.0, 70.0, 50.0, 90.0, 30.0);
    /// let style = StrokeStyle::new(2.0).cap(LineCap::Round).join(LineJoin::Round);
    /// let clip = frame.bounds();
    /// frame.stroke_path(&path, style, Color::hex(0x18181b), clip);
    /// # });
    /// ```
    pub fn stroke_path(&mut self, path: &Path, style: StrokeStyle<'_>, color: Color, clip: Rect) {
        self.draw_path(path.data(), (0.0, 0.0), Paint::Stroke(style), color, clip);
    }

    /// Strokes the outline of `rect` rounded by `radius` (one or per corner) with `style` and
    /// `color` inside `clip`, as one closed path: dashes run on around the corners.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect, StrokeStyle};
    /// # cpui_render::doctest::frame(|frame| {
    /// // A dashed drop zone.
    /// let zone = Rect::new(10.0, 10.0, 200.0, 80.0);
    /// let dashes = [6.0, 4.0];
    /// let style = StrokeStyle::new(1.5).dash(&dashes, 0.0);
    /// frame.stroke_rounded(zone, 8.0, style, Color::hex(0xa1a1aa), frame.bounds());
    /// # });
    /// ```
    pub fn stroke_rounded(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        style: StrokeStyle<'_>,
        color: Color,
        clip: Rect,
    ) {
        let color = self.faded(color);
        if color.a <= 0.0 || rect.w < 0.0 || rect.h < 0.0 {
            return;
        }
        let vector = &mut self.scratch.vector;
        let (mut verbs, mut points) = (take(&mut vector.verbs), take(&mut vector.points));
        verbs.clear();
        points.clear();
        push_rounded_rect(rect, radius.into(), &mut verbs, &mut points);
        let data = (points.as_slice(), verbs.as_slice());
        let ink = Ink::Color(color.argb());
        self.raster_path(data, (0.0, 0.0), Paint::Stroke(style), ink, clip);
        let vector = &mut self.scratch.vector;
        (vector.verbs, vector.points) = (verbs, points);
    }

    /// Fills `path` (logical pixels) inside `clip`, using `rule`, with a gradient of `stops` laid
    /// out over `area` as `shape`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, ColorStop, FillRule, GradientShape, Path, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// // The area under a curve, fading downward.
    /// let mut path = Path::new();
    /// path.move_to(0.0, 80.0).quad_to(50.0, 0.0, 100.0, 60.0).line_to(100.0, 80.0).close();
    /// let blue = Color::hex(0x2563eb);
    /// let fade = [ColorStop::new(blue.alpha(0.4), 0.0), ColorStop::new(blue.alpha(0.0), 1.0)];
    /// let (down, area) = (GradientShape::Linear(180.0), Rect::new(0.0, 0.0, 100.0, 80.0));
    /// frame.fill_path_gradient(&path, FillRule::NonZero, down, &fade, area, frame.bounds());
    /// # });
    /// ```
    pub fn fill_path_gradient(
        &mut self,
        path: &Path,
        rule: FillRule,
        shape: GradientShape,
        stops: &[ColorStop],
        area: Rect,
        clip: Rect,
    ) {
        let paint = Paint::Fill(rule);
        self.draw_path_gradient(path.data(), (0.0, 0.0), paint, (shape, stops, area), clip);
    }

    /// Fills `rect`, rounded by `radius` (one or per corner), with a gradient of `stops` laid out
    /// over it as `shape`, inside `clip`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, ColorStop, GradientShape, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let banner = Rect::new(10.0, 10.0, 200.0, 60.0);
    /// let sky = [
    ///     ColorStop::new(Color::hex(0x2563eb), 0.0),
    ///     ColorStop::new(Color::hex(0x7c3aed), 1.0),
    /// ];
    /// frame.fill_gradient(banner, 8.0, GradientShape::Linear(135.0), &sky, frame.bounds());
    /// # });
    /// ```
    pub fn fill_gradient(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        shape: GradientShape,
        stops: &[ColorStop],
        clip: Rect,
    ) {
        if rect.w <= 0.0 || rect.h <= 0.0 {
            return;
        }
        let ramp = self.ramp(stops);
        if !clear(&ramp) {
            let area = self.area(rect);
            let clip = self.clip(clip);
            self.settle(area.intersect(clip));
            let radii = self.physical(radius.into());
            let shade = self.shade(&ramp, shape, rect);
            self.canvas.shade_rect(area, radii, shade, clip);
        }
        self.scratch.ramp = ramp;
    }

    /// The color table of `stops` at the frame's opacity, in the reused buffer; put it back after.
    fn ramp(&mut self, stops: &[ColorStop]) -> Vec<Fine> {
        let mut ramp = take(&mut self.scratch.ramp);
        gradient::ramp(stops, |c| self.faded(c), &mut ramp);
        ramp
    }

    /// `ramp` laid out over `rect` (logical pixels) as `shape`.
    fn shade<'r>(&self, ramp: &'r [Fine], shape: GradientShape, rect: Rect) -> Shade<'r> {
        let area = self.area(rect);
        let s = self.scale;
        // Unshifted and unrounded.
        let exact = Rect::new(rect.x * s, rect.y * s, rect.w * s, rect.h * s);
        Shade {
            ramp,
            layout: Layout::new(shape, exact),
            shift: self.shift,
            origin: (area.x0, area.y0),
        }
    }

    /// Paints the path `data` moved by `offset` logical pixels.
    pub(crate) fn draw_path(
        &mut self,
        data: (&[zeno::Point], &[zeno::Verb]),
        offset: (f32, f32),
        paint: Paint<'_>,
        color: Color,
        clip: Rect,
    ) {
        let color = self.faded(color);
        if color.a > 0.0 {
            self.raster_path(data, offset, paint, Ink::Color(color.argb()), clip);
        }
    }

    /// Paints the path `data` moved by `offset` logical pixels with a gradient of `stops` laid out
    /// over `area`, moved too, as `shape`.
    pub(crate) fn draw_path_gradient(
        &mut self,
        data: (&[zeno::Point], &[zeno::Verb]),
        offset: (f32, f32),
        paint: Paint<'_>,
        (shape, stops, area): (GradientShape, &[ColorStop], Rect),
        clip: Rect,
    ) {
        let area = Rect::new(area.x + offset.0, area.y + offset.1, area.w, area.h);
        let ramp = self.ramp(stops);
        if !clear(&ramp) {
            let shade = self.shade(&ramp, shape, area);
            self.raster_path(data, offset, paint, Ink::Shade(shade), clip);
        }
        self.scratch.ramp = ramp;
    }

    fn raster_path(
        &mut self,
        data: (&[zeno::Point], &[zeno::Verb]),
        offset: (f32, f32),
        paint: Paint<'_>,
        ink: Ink<'_>,
        clip: Rect,
    ) {
        let thin = |s: StrokeStyle<'_>| s.width().is_nan() || s.width() <= 0.0;
        if matches!(paint, Paint::Stroke(s) if thin(s)) {
            return;
        }
        let s = self.scale;
        // Taken from the scratch buffers while a path with dots is drawn from them.
        let vector = &mut self.scratch.vector;
        let (mut verbs, mut points) = (take(&mut vector.verbs), take(&mut vector.points));
        let dotted =
            matches!(paint, Paint::Stroke(_)) && with_dots(data, s, &mut verbs, &mut points);
        let data = if dotted {
            (points.as_slice(), verbs.as_slice())
        } else {
            data
        };
        self.raster(data, offset, paint, ink, clip);
        let vector = &mut self.scratch.vector;
        (vector.verbs, vector.points) = (verbs, points);
    }

    fn raster(
        &mut self,
        data: (&[zeno::Point], &[zeno::Verb]),
        offset: (f32, f32),
        paint: Paint<'_>,
        ink: Ink<'_>,
        clip: Rect,
    ) {
        let s = self.scale;
        let (clip_px, shift) = (self.clip(clip), self.shift);
        let transform = zeno::Transform::new(s, 0.0, 0.0, s, offset.0 * s, offset.1 * s);
        let vector = &mut self.scratch.vector;
        let style = paint.to_zeno(s, &mut vector.dashes, data.0);
        let Some(bounds) = raster_bounds(data, style, transform, &mut vector.zeno) else {
            return;
        };
        let Some(visible) = self.canvas.visible(bounds.translate(shift), clip_px) else {
            return;
        };
        self.settle(visible);
        let vector = &mut self.scratch.vector;
        let style = paint.to_zeno(s, &mut vector.dashes, data.0);
        let (zeno, mask) = (&mut vector.zeno, &mut vector.mask);
        let canvas = &mut self.canvas;
        rasterize_to_canvas(
            canvas, data, style, transform, shift, ink, visible, zeno, mask,
        );
    }

    /// Fills the convex polygon `points` (logical pixels) with antialiased edges.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Color;
    /// # cpui_render::doctest::frame(|frame| {
    /// // A triangle pointing down.
    /// let clip = frame.bounds();
    /// frame.polygon(&[(10.0, 10.0), (30.0, 10.0), (20.0, 22.0)], Color::hex(0x71717a), clip);
    /// # });
    /// ```
    pub fn polygon(&mut self, points: &[(f32, f32)], color: Color, clip: Rect) {
        let color = self.faded(color);
        if color.a <= 0.0 {
            return;
        }
        let s = self.scale;
        let (clip, shift) = (self.clip(clip), self.shift);
        let scaled = &mut self.scratch.points;
        scaled.clear();
        scaled.extend(points.iter().map(|&(x, y)| (x * s, y * s)));
        // Only glyphs under the polygon, not under all of the clip, are drawn before it.
        let none = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let (x0, y0, x1, y1) = scaled.iter().fold(none, |(x0, y0, x1, y1), &(x, y)| {
            (x0.min(x), y0.min(y), x1.max(x), y1.max(y))
        });
        // Kept where moving it cannot overflow.
        let px = |v: f32| v.clamp(-1e9, 1e9) as i32;
        let area = IRect {
            x0: px(x0.floor()),
            y0: px(y0.floor()),
            x1: px(x1.ceil()),
            y1: px(y1.ceil()),
        };
        self.settle(area.translate(shift).intersect(clip));
        let Scratch {
            points: scaled,
            cover,
            ..
        } = &mut *self.scratch;
        self.canvas.polygon(scaled, shift, color.argb(), clip, cover);
    }

    /// Draws a soft shadow of a rounded rectangle, moved down by `offset` and spread by `blur`
    /// (logical pixels).
    ///
    /// Pixels in `covered` ([`Frame::covered`]), hidden by the card on top, are skipped.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let panel = Rect::new(40.0, 40.0, 200.0, 100.0);
    /// frame.shadow(panel, 10.0, 16.0, 4.0, Color::hex(0x000000).alpha(0.12), None);
    /// frame.rounded(panel, 10.0, Color::hex(0xffffff));
    /// # });
    /// ```
    pub fn shadow(
        &mut self,
        rect: Rect,
        radius: impl Into<Corners>,
        blur: f32,
        offset: f32,
        color: Color,
        covered: Option<Covered>,
    ) {
        let color = self.faded(color);
        if color.a <= 0.0 {
            return;
        }
        let area = self.area(Rect::new(rect.x, rect.y + offset, rect.w, rect.h));
        let clip = self.limit;
        let reach = pixel((blur * self.scale).ceil()) + 1;
        let spread = IRect {
            x0: area.x0 - reach,
            y0: area.y0 - reach,
            x1: area.x1 + reach,
            y1: area.y1 + reach,
        };
        self.settle(spread.intersect(clip));
        let radii = self.physical(radius.into());
        self.canvas.shadow(area, radii, blur * self.scale, color.argb(), clip, covered);
    }

    /// Draws text from `x` on the `baseline` and returns the x coordinate of its end.
    ///
    /// Coordinates and `size` are in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let ink = Color::hex(0x18181b);
    /// let end = frame.text(Font::ui(14.0), (10.0, 30.0), "Hello, CPUI", ink, clip);
    /// assert!(end > 10.0);
    /// # });
    /// ```
    pub fn text(
        &mut self,
        font: Font,
        at: (f32, f32),
        text: &str,
        color: Color,
        clip: Rect,
    ) -> f32 {
        self.text_in(font, at, text, 0..text.len(), color, clip)
    }

    /// Draws the byte range as part of all of `text`, as [`Self::text`] would draw it.
    ///
    /// Shaped text is cut from all of `text` shaped in `font`, so kerning, ligatures and squeezed
    /// punctuation across the range ends stay as in the whole, and ranges drawn one after another
    /// end where all of `text` would. A cluster, such as a ligature, belongs to the range holding
    /// its first character. Text with a right-to-left run is shaped range by range instead, with
    /// punctuation chosen from all of `text`. The parts of one text drawn one after another share
    /// its layout.
    ///
    /// # Panics
    ///
    /// Panics if the range is out of bounds, reversed, or splits a character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let text = "中文——text";
    /// let end = frame.text_in(
    ///     Font::ui(14.0), (0.0, 20.0), text, "中文".len()..text.len(),
    ///     Color::hex(0x18181b), frame.bounds(),
    /// );
    /// assert!(end > 0.0);
    /// # });
    /// ```
    pub fn text_in(
        &mut self,
        font: Font,
        (x, baseline): (f32, f32),
        text: &str,
        range: Range<usize>,
        color: Color,
        clip: Rect,
    ) -> f32 {
        let face @ (_, style, size) = font.parts();
        let (start, end) = (range.start, range.end);
        let slice = &text[range.clone()];
        // A line above or below what draws goes unshaped; glyphs can reach past the metrics by
        // about their size at worst.
        let metrics = self.metrics(font);
        let rows = self.limit_rect().intersect(clip);
        if rows.w <= 0.0
            || rows.h <= 0.0
            || baseline + metrics.descent + size < rows.y
            || baseline - metrics.ascent - size > rows.bottom()
        {
            return x;
        }
        let mut context = PunctuationContext::new(text);
        match self.glyphs.range_line(face, text, range.clone()) {
            Some(RangeLine::Cut(line)) => {
                let cut = line.cut(range);
                let at = (x - cut.start, baseline);
                self.draw_glyphs(style, size, at, &line.glyphs[cut.glyphs], color, clip);
                return x + cut.end - cut.start;
            }
            Some(RangeLine::Alone(line)) => {
                let pen = self.draw_line(style, size, (x, baseline), &line, color, clip);
                return pen - self.glyphs.trim_after(face, &mut context, text, end, line.last);
            }
            None => {}
        }
        let mut pen = x;
        let mut prev = None;
        let right = clip.right().min(self.limit_rect().right());
        for (at, unit) in sequence::indexed_units(slice) {
            let at = start + at;
            match unit {
                sequence::Unit::Char(c) => {
                    let resolved = self.glyphs.lookup_run(face, &mut context, at, c);
                    let mark = resolved.mark(c);
                    if let Some(trim) = self.glyphs.trim(size, prev, mark) {
                        pen -= trim.width;
                    }
                    prev = mark;
                    if pen <= right {
                        let at = (pen, baseline);
                        let synthesized = (self.slanted(style, resolved.slot), resolved.widen);
                        let found = (resolved.slot, resolved.glyph);
                        self.draw_glyph(synthesized, size, at, c, found, color, clip);
                    }
                    pen += resolved.advance;
                }
                sequence::Unit::Sequence(unit) if pen <= right => {
                    prev = None;
                    pen += self.draw_sequence(
                        face,
                        &mut context,
                        (pen, baseline),
                        (at, unit),
                        color,
                        clip,
                    );
                }
                sequence::Unit::Sequence(unit) => {
                    prev = None;
                    pen += self.glyphs.sequence_advance(face, &mut context, at, unit);
                }
            }
        }
        pen - self.glyphs.trim_after(face, &mut context, text, end, prev)
    }

    /// Draws one line of a paragraph with direction `dir` and returns the x of its right end.
    ///
    /// Complex scripts are shaped and reordered. `at` is the left end on the baseline. To draw
    /// part of a line, as styled runs of one line do, use [`Self::text_line_in`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let clip = frame.bounds();
    /// let text = "مرحبا world";
    /// let dir = Direction::of(text);
    /// let ink = Color::hex(0x18181b);
    /// let face = Font::ui(14.0);
    /// frame.text_line(face, (10.0, 30.0), text, dir, ink, clip);
    /// # });
    /// ```
    pub fn text_line(
        &mut self,
        font: Font,
        at: (f32, f32),
        text: &str,
        dir: Direction,
        color: Color,
        clip: Rect,
    ) -> f32 {
        let (kind, style, size) = font.parts();
        if needs_line(text, style, dir) {
            let line = self.glyphs.line(kind, style, size, text, Some(dir));
            self.draw_line(style, size, at, &line, color, clip)
        } else {
            self.text(font, at, text, color, clip)
        }
    }

    /// Draws `range`, a part of the line `text`, in direction `dir` and returns the x coordinate
    /// of its right end.
    ///
    /// All of `text` is shaped as one line, so kerning, joined letters and bidirectional order
    /// stay as in it: parts drawn one after another meet exactly where the whole places them, and
    /// a stretch drawn on its own is not reordered. A cluster, such as a ligature, belongs to the
    /// range holding its first character. To draw a row of a wrapped paragraph, whose order the
    /// rest of the paragraph gives it, use [`Self::text_row`].
    ///
    /// # Panics
    ///
    /// Panics if the range is out of bounds, reversed, or splits a character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let text = "مرحبا world";
    /// let dir = Direction::of(text);
    /// let face = Font::ui(14.0);
    /// let ink = Color::hex(0x18181b);
    /// let clip = frame.bounds();
    /// let part = (text, 0.."مرحبا".len());
    /// let end = frame.text_line_in(face, (10.0, 30.0), part, dir, ink, clip);
    /// assert!(end > 10.0 && end < 10.0 + frame.measure_line(face, text, dir));
    /// # });
    /// ```
    pub fn text_line_in(
        &mut self,
        font: Font,
        (x, baseline): (f32, f32),
        (text, range): (&str, Range<usize>),
        dir: Direction,
        color: Color,
        clip: Rect,
    ) -> f32 {
        let (kind, style, size) = font.parts();
        if !needs_line(text, style, dir) {
            // Laid out per character, a part sits where the whole puts it.
            return self.text_in(font, (x, baseline), text, range, color, clip);
        }
        let line = self.glyphs.line(kind, style, size, text, Some(dir));
        let cut = line.cut(range);
        let at = (x - cut.start, baseline);
        self.draw_glyphs(style, size, at, &line.glyphs[cut.glyphs], color, clip);
        x + cut.end - cut.start
    }

    /// Draws the row `range` of the paragraph `text` and returns the x of its right end.
    ///
    /// The row is shaped in direction `dir` with the directions the rest of the paragraph gives
    /// its letters, as a row of a wrapped paragraph keeps them: a row of an Arabic paragraph
    /// starting with a Latin word still runs right to left, and a bracket among the Latin words
    /// of a row stays with them even when the words around it lie on other rows. Unlike
    /// [`Self::text_line_in`], rows drawn one after another are lines of their own.
    ///
    /// # Panics
    ///
    /// Panics if the range is out of bounds, reversed, or splits a character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let text = "abc (def) שלום";
    /// let face = Font::ui(14.0);
    /// let ink = Color::hex(0x18181b);
    /// let clip = frame.bounds();
    /// let row = 0.."(def)".len() + 4;
    /// let end = frame.text_row(face, (10.0, 30.0), (text, row), Direction::Rtl, ink, clip);
    /// assert!(end > 10.0);
    /// # });
    /// ```
    pub fn text_row(
        &mut self,
        font: Font,
        at: (f32, f32),
        (text, range): (&str, Range<usize>),
        dir: Direction,
        color: Color,
        clip: Rect,
    ) -> f32 {
        let (kind, style, size) = font.parts();
        match self.glyphs.line_row((kind, style, size), text, range.clone(), dir) {
            Some(line) => self.draw_line(style, size, at, &line, color, clip),
            None => self.text_line(font, at, &text[range], dir, color, clip),
        }
    }

    /// Measures the row `range` of the paragraph `text` in direction `dir`, as [`Self::text_row`]
    /// draws it.
    ///
    /// # Panics
    ///
    /// Panics if the range is out of bounds, reversed, or splits a character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let text = "abc (def) שלום";
    /// let face = Font::ui(14.0);
    /// let row = frame.measure_row(face, (text, 4..9), Direction::Rtl);
    /// let all = frame.measure_line(face, text, Direction::Rtl);
    /// assert!(row > 0.0 && row < all);
    /// # });
    /// ```
    pub fn measure_row(
        &mut self,
        font: Font,
        (text, range): (&str, Range<usize>),
        dir: Direction,
    ) -> f32 {
        let (kind, style, size) = font.parts();
        match self.glyphs.line_row((kind, style, size), text, range.clone(), dir) {
            Some(line) => line.width,
            None => self.measure_line(font, &text[range], dir),
        }
    }

    /// Calls `span` with the horizontal extent of each visual piece of the selected bytes `range`
    /// of the paragraph `text`, left to right, from the left edge of its row `row`.
    ///
    /// The row keeps the order the rest of the paragraph gives it, as [`Self::text_row`] draws it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let face = Font::ui(14.0);
    /// let text = "abc (def) שלום";
    /// let mut width = 0.0;
    /// frame.selection_spans_row(face, (text, 4..9), Direction::Rtl, 4..9, |left, right| {
    ///     width += right - left;
    /// });
    /// assert!(width > 0.0);
    /// # });
    /// ```
    pub fn selection_spans_row(
        &mut self,
        font: Font,
        (text, row): (&str, Range<usize>),
        dir: Direction,
        range: Range<usize>,
        span: impl FnMut(f32, f32),
    ) {
        let (kind, style, size) = font.parts();
        let start = row.start;
        let selected = range.start.saturating_sub(start)..range.end.saturating_sub(start);
        match self.glyphs.line_row((kind, style, size), text, row.clone(), dir) {
            Some(line) => line.spans(&text[row], selected, span),
            None => self.selection_spans(font, &text[row], dir, selected, span),
        }
    }

    /// Measures one line in `dir`, as [`Self::text_line`] draws it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let width = frame.measure_line(Font::ui(14.0), "שלום 123", Direction::Rtl);
    /// assert!(width > 0.0);
    /// # });
    /// ```
    pub fn measure_line(&mut self, font: Font, text: &str, dir: Direction) -> f32 {
        self.glyphs.measure_line(font.parts(), text, dir)
    }

    /// Returns the caret x before byte `index`, relative to the left end of a line.
    ///
    /// Where directions meet, the caret sits beside the character before `index`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let face = Font::ui(14.0);
    /// let end = frame.caret_x(face, "OK", Direction::Ltr, 2);
    /// assert_eq!(end, frame.measure(Font::ui(14.0), "OK"));
    /// # });
    /// ```
    pub fn caret_x(&mut self, font: Font, text: &str, dir: Direction, index: usize) -> f32 {
        let (kind, style, size) = font.parts();
        self.glyphs.caret_x(kind, style, size, text, dir, index)
    }

    /// Returns the byte index of the caret nearest to `x`, relative to the left end of a line.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let face = Font::ui(14.0);
    /// assert_eq!(frame.index_at(face, "OK", Direction::Ltr, -5.0), 0);
    /// assert_eq!(frame.index_at(face, "OK", Direction::Ltr, 500.0), 2);
    /// # });
    /// ```
    pub fn index_at(&mut self, font: Font, text: &str, dir: Direction, x: f32) -> usize {
        let (kind, style, size) = font.parts();
        self.glyphs.index_at(kind, style, size, text, dir, x)
    }

    /// Calls `span` with the horizontal extent of each visual piece of the byte `range`, left to
    /// right, relative to the left end of the line.
    ///
    /// Mixed directions can yield several pieces. A range past the end of `text` is cut there.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Direction, Font};
    /// # cpui_render::doctest::frame(|frame| {
    /// let face = Font::ui(14.0);
    /// let mut pieces = 0;
    /// frame.selection_spans(face, "Hello", Direction::Ltr, 1..3, |_, _| pieces += 1);
    /// assert_eq!(pieces, 1);
    /// # });
    /// ```
    pub fn selection_spans(
        &mut self,
        font: Font,
        text: &str,
        dir: Direction,
        range: std::ops::Range<usize>,
        span: impl FnMut(f32, f32),
    ) {
        let (kind, style, size) = font.parts();
        self.glyphs.spans(kind, style, size, text, dir, range, span);
    }

    /// Draws a shaped line and returns its right end in logical pixels.
    fn draw_line(
        &mut self,
        style: FontStyle,
        size: f32,
        (x, baseline): (f32, f32),
        line: &ShapedLine,
        color: Color,
        clip: Rect,
    ) -> f32 {
        self.draw_glyphs(style, size, (x, baseline), &line.glyphs, color, clip);
        x + line.width
    }

    /// Draws glyphs of a shaped line whose start is at `x`.
    fn draw_glyphs(
        &mut self,
        style: FontStyle,
        size: f32,
        (x, baseline): (f32, f32),
        glyphs: &[LineGlyph],
        color: Color,
        clip: Rect,
    ) {
        let right = clip.right().min(self.limit_rect().right());
        for g in glyphs {
            let gx = x + g.x;
            if gx > right {
                break;
            }
            let fonts = &self.glyphs.fonts;
            let synthesized = if fonts.is_emoji_slot(g.slot) {
                (false, 0)
            } else if fonts.is_derived_slot(g.slot) {
                (self.slanted(style, g.slot), 0)
            } else {
                (self.slanted(style, g.slot), style.step.max(0) as u8)
            };
            self.draw_glyph(
                synthesized,
                size,
                (gx, baseline - g.y),
                g.base,
                (g.slot, g.id),
                color,
                clip,
            );
        }
    }

    /// Draws an emoji sequence and returns its advance, falling back to its visible characters.
    fn draw_sequence(
        &mut self,
        (kind, style, size): (FontKind, FontStyle, f32),
        context: &mut PunctuationContext<'_>,
        (x, baseline): (f32, f32),
        (at, unit): (usize, &str),
        color: Color,
        clip: Rect,
    ) -> f32 {
        if let Some(shaped) = self.glyphs.shaped(size, unit) {
            let base = unit.chars().next().unwrap_or(' ');
            self.draw_shaped((size, size), (x, baseline), (&shaped, base), color, clip);
            return shaped.advance() * size;
        }
        let mut pen = x;
        for (i, c) in unit.char_indices().filter(|&(_, c)| !sequence::ignorable(c)) {
            let resolved = self.glyphs.lookup_run((kind, style, size), context, at + i, c);
            let synthesized = (self.slanted(style, resolved.slot), resolved.widen);
            let found = (resolved.slot, resolved.glyph);
            self.draw_glyph(synthesized, size, (pen, baseline), c, found, color, clip);
            pen += resolved.advance;
        }
        pen - x
    }

    /// `base` is the first character of the sequence.
    pub(crate) fn draw_shaped(
        &mut self,
        (size, optical_size): (f32, f32),
        (x, baseline): (f32, f32),
        (shaped, base): (&Shaped, char),
        color: Color,
        clip: Rect,
    ) {
        let mut pen = x;
        for &(glyph, dx, dy, advance) in &shaped.glyphs {
            let at = (pen + dx * size, baseline - dy * size);
            let found = (shaped.slot, glyph);
            self.draw_glyph_at_size(
                (false, 0, 0, 0),
                (size, optical_size),
                at,
                base,
                found,
                color,
                clip,
            );
            pen += advance * size;
        }
    }

    /// Returns the width of a piece of text in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let width = frame.measure(Font::ui(14.0), "OK");
    /// assert!(width > 0.0);
    /// # });
    /// ```
    pub fn measure(&mut self, font: Font, text: &str) -> f32 {
        let (kind, style, size) = font.parts();
        self.glyphs.measure(kind, style, size, text)
    }

    /// Measures the byte range as [`Self::text_in`] draws it.
    ///
    /// # Panics
    ///
    /// Panics if the range is out of bounds, reversed, or splits a character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let text = "中文——text";
    /// let width = frame.measure_in(Font::ui(14.0), text, "中文".len()..text.len());
    /// assert!(width > 0.0);
    /// # });
    /// ```
    pub fn measure_in(&mut self, font: Font, text: &str, range: Range<usize>) -> f32 {
        self.glyphs.measure_in(font.parts(), text, range)
    }

    /// Returns the advance of `c` drawn with `style`, in logical pixels.
    ///
    /// A run may draw contextual punctuation with a different font, and [`Self::advances`]
    /// gives the widths of that run as drawn.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let digit = frame.advance(Font::mono(14.0), '0');
    /// let letter = frame.advance(Font::mono(14.0), 'm');
    /// assert_eq!(digit, letter);
    /// # });
    /// ```
    pub fn advance(&mut self, font: Font, c: char) -> f32 {
        let (kind, style, size) = font.parts();
        self.glyphs.lookup_styled(kind, style, size, c).advance
    }

    /// Returns the advance of each of `chars` drawn with `style` in one run, as
    /// [`Self::text`] places them, in logical pixels.
    ///
    /// Shaped text gives a cluster's advance (kerning and ligatures included) to its first
    /// character, as does an emoji sequence; the others get 0. The entries add up to
    /// [`Self::measure`] of the same text, and each running sum is where the next character
    /// is drawn.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let chars: Vec<char> = "Wave".chars().collect();
    /// let advances = frame.advances(Font::ui(14.0), &chars);
    /// let width = frame.measure(Font::ui(14.0), "Wave");
    /// assert!((advances.iter().sum::<f32>() - width).abs() < 0.01);
    /// # });
    /// ```
    pub fn advances(&mut self, font: Font, chars: &[char]) -> Vec<f32> {
        let (kind, style, size) = font.parts();
        let mut out = Vec::with_capacity(chars.len());
        self.glyphs.advances(kind, style, size, chars, &mut out);
        out
    }

    /// Returns one advance per character in the byte range as [`Self::text_in`] draws it, the
    /// entries of [`Self::advances`] for all of `text` that the range covers.
    ///
    /// # Panics
    ///
    /// Panics if the range is out of bounds, reversed, or splits a character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let text = "中文——text";
    /// let advances = frame.advances_in(Font::ui(14.0), text, "中文".len()..text.len());
    /// assert_eq!(advances.len(), 6);
    /// # });
    /// ```
    pub fn advances_in(&mut self, font: Font, text: &str, range: Range<usize>) -> Vec<f32> {
        let mut out = vec![0.0; text[range.clone()].chars().count()];
        self.glyphs.fill_advances(font.parts(), text, range, &mut out);
        out
    }

    /// Whether glyphs of `slot` at `quarters` (physical pixels × 4) are drawn hinted, for measuring
    /// them as they are drawn.
    fn hinted(&mut self, slot: u8, quarters: u32) -> bool {
        self.glyphs.raster(slot, quarters, self.antialias, self.opaque).1
    }

    /// Returns how far the ink of `c` drawn with `style` reaches above and below the baseline, in
    /// logical pixels, below positive; `None` for characters without ink, such as spaces.
    ///
    /// Formula layout sizes radicals, fraction bars and brackets by it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Font, FontKind};
    /// # cpui_render::doctest::frame(|frame| {
    /// if let Some((above, below)) = frame.ink(Font::new(FontKind::Math, 20.0), '(') {
    ///     // A bracket reaches below the baseline.
    ///     assert!(above > 0.0 && below > 0.0);
    /// }
    /// assert_eq!(frame.ink(Font::ui(20.0), ' '), None);
    /// # });
    /// ```
    pub fn ink(&mut self, font: Font, c: char) -> Option<(f32, f32)> {
        let (kind, style, size) = font.parts();
        let resolved = self.glyphs.lookup_styled(kind, style, size, c);
        let s = self.scale;
        let (_, logical) = crate::text::quantize(size);
        let (quarters, size_px) = crate::text::quantize(logical * s);
        let key = GlyphKey {
            slot: resolved.slot,
            glyph: resolved.glyph,
            size: quarters,
            subpixel: 0,
            oblique: self.slanted(style, resolved.slot),
            widen: resolved.widen,
            squeeze: 0,
            fit: 0,
            brightness_bin: 0,
            raster: Raster::Grayscale,
            hinted: self.hinted(resolved.slot, quarters),
        };
        let glyph = self.glyphs.get(key, size_px, size, &self.gamma.grayscale[0])?;
        (glyph.height > 0).then(|| {
            let top = f32::from(glyph.top) / s;
            (top, f32::from(glyph.height) / s - top)
        })
    }

    /// Returns the metrics of `kind` at `size`, as [`FontSystem::metrics`](crate::FontSystem::metrics).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Font;
    /// # cpui_render::doctest::frame(|frame| {
    /// let metrics = frame.metrics(Font::ui(14.0));
    /// // The line height is the ascent plus the descent.
    /// let line = metrics.ascent + metrics.descent;
    /// assert!(line > 14.0 * 0.8);
    /// # });
    /// ```
    pub fn metrics(&self, font: Font) -> Metrics {
        self.glyphs.metrics(font.kind, font.size)
    }

    /// Returns whether glyphs of `slot` are slanted: italic is asked for and the font is upright,
    /// so that fallback fonts lean with the rest of the line.
    pub(crate) fn slanted(&self, style: FontStyle, slot: u8) -> bool {
        style.italic && !self.glyphs.fonts.is_italic_slot(slot)
    }

    /// Returns the color, clip, size and baseline shared by glyphs of a run, with `color`
    /// already faded.
    fn glyph_run(&self, size: f32, baseline: f32, color: Color, clip: Rect) -> GlyphRun {
        let scale = self.scale;
        let (_, logical) = crate::text::quantize(size);
        let (size_quarters, size_px) = crate::text::quantize(logical * scale);
        GlyphRun {
            color,
            clip: self.clip(clip),
            scale,
            baseline_px: pixel_round(baseline * scale),
            size,
            size_px,
            size_quarters,
        }
    }

    /// Draws a glyph of a run whose shared values are already in `run`; `whole` snaps it to
    /// whole pixels, as wide and emoji glyphs do.
    fn draw_run_glyph(
        &mut self,
        run: &GlyphRun,
        (oblique, widen): (bool, u8),
        (x, whole): (f32, bool),
        (slot, glyph): (u8, u16),
        (raster, hinted): (Raster, bool),
    ) {
        let x_quarters = if whole {
            round_half_up(x * run.scale) * 4.0
        } else {
            round_half_up(x * run.scale * 4.0)
        };
        let snapped = (x_quarters / 4.0).floor();
        let subpixel = (x_quarters - snapped * 4.0) as u8;
        let key = GlyphKey {
            slot,
            glyph,
            size: run.size_quarters,
            subpixel,
            oblique,
            widen,
            squeeze: 0,
            fit: 0,
            brightness_bin: match raster {
                Raster::Subpixel(..) => 0,
                Raster::Grayscale | Raster::Monochrome => brightness_bin(run.color),
            },
            raster,
            hinted,
        };
        self.paint_glyph(
            key,
            run.size_px,
            run.size,
            snapped,
            run.baseline_px,
            run.color,
            run.clip,
        );
    }

    /// Draws `c`, resolved to `slot` and `glyph`, slanted and widened as `oblique` and `widen`
    /// say; skips whitespace, controls and clear colors.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_glyph(
        &mut self,
        (oblique, widen): (bool, u8),
        size: f32,
        (x, baseline): (f32, f32),
        c: char,
        (slot, glyph): (u8, u16),
        color: Color,
        clip: Rect,
    ) {
        self.draw_glyph_at_size(
            (oblique, widen, 0, 0),
            (size, size),
            (x, baseline),
            c,
            (slot, glyph),
            color,
            clip,
        );
    }

    /// Allows fitting ink into a cell while retaining the glyph design selected during layout:
    /// narrowed by `squeeze` sixteenths, or stretched until its advance is `fit` pixels, scaled to
    /// `size` and designed for `optical_size`. A fitted glyph sits on a whole pixel, so that
    /// neighbors meet exactly.
    #[allow(clippy::too_many_arguments)]
    fn draw_glyph_at_size(
        &mut self,
        (oblique, widen, squeeze, fit): (bool, u8, u8, u16),
        (size, optical_size): (f32, f32),
        (x, baseline): (f32, f32),
        c: char,
        (slot, glyph): (u8, u16),
        color: Color,
        clip: Rect,
    ) {
        let color = self.faded(color);
        if color.a <= 0.0 || c.is_whitespace() || c.is_control() {
            return;
        }
        let run = self.glyph_run(size, baseline, color, clip);

        // Quarter-pixel positions; full-width characters and emoji snap to whole pixels.
        let x_quarters = if fit > 0 || full_width(c) || self.glyphs.fonts.is_emoji_slot(slot) {
            round_half_up(x * run.scale) * 4.0
        } else {
            round_half_up(x * run.scale * 4.0)
        };
        let snapped = (x_quarters / 4.0).floor();
        let subpixel = (x_quarters - snapped * 4.0) as u8;
        let (raster, hinted) =
            self.glyphs.raster(slot, run.size_quarters, self.antialias, self.opaque);
        let key = GlyphKey {
            slot,
            glyph,
            size: run.size_quarters,
            subpixel,
            oblique,
            widen,
            squeeze,
            fit,
            brightness_bin: match raster {
                Raster::Subpixel(..) => 0,
                Raster::Grayscale | Raster::Monochrome => brightness_bin(run.color),
            },
            raster,
            hinted,
        };
        self.paint_glyph(
            key,
            run.size_px,
            optical_size,
            snapped,
            run.baseline_px,
            run.color,
            run.clip,
        );
    }

    /// Rasterizes and blends the glyph `key` at the already snapped pixel `snapped` and
    /// `baseline_px`, with `color` faded and `clip` in physical pixels.
    #[allow(clippy::too_many_arguments)]
    fn paint_glyph(
        &mut self,
        key: GlyphKey,
        size_px: f32,
        optical_size: f32,
        snapped: f32,
        baseline_px: i32,
        color: Color,
        clip: IRect,
    ) {
        let gamma = &self.gamma.grayscale[usize::from(key.brightness_bin.min(15))];
        let Some(glyph) = self.glyphs.get(key, size_px, optical_size, gamma) else {
            return;
        };

        let area = IRect::new(
            pixel(snapped) + glyph.left as i32 + self.shift.0,
            baseline_px - glyph.top as i32 + self.shift.1,
            glyph.width as i32,
            glyph.height as i32,
        );

        let format = glyph.format;
        let color = match format {
            GlyphFormat::Color => (color.a.clamp(0.0, 1.0) * 255.0) as u32,
            _ => color.argb(),
        };
        let Some(pending) = self.pending.as_deref_mut() else {
            self.canvas.glyph(
                format,
                area,
                &glyph.data,
                color,
                clip,
                &self.gamma.subpixel,
            );
            return;
        };
        let seen = area.intersect(clip).intersect(self.canvas.region);
        if seen.is_empty() {
            return;
        }
        pending.bounds = Some(pending.bounds.map_or(seen, |b| b.union(seen)));
        pending.pixels += seen.pixels();
        pending.ops.push(GlyphOp {
            data: Arc::clone(&glyph.data),
            area,
            clip,
            color,
            format,
        });
        if pending.ops.len() >= PENDING_LIMIT {
            self.flush();
        }
    }
}

/// East Asian wide characters snap to whole pixels, so thousands of ideographs are not cached
/// once per subpixel position.
fn full_width(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x20000..=0x3FFFD)
}

/// Quantizes `color` luminance into a 4-bit brightness bin (`0..=15`) matching GPUI's
/// DirectWrite `brightness_bin` calculation (`0.30 * r + 0.59 * g + 0.11 * b`).
pub(super) fn brightness_bin(color: Color) -> u8 {
    let lum = 0.30 * color.r + 0.59 * color.g + 0.11 * color.b;
    (lum * 15.0).round().clamp(0.0, 15.0) as u8
}

/// Whether every color of a gradient's table is transparent, so that it draws nothing.
fn clear(ramp: &[Fine]) -> bool {
    ramp.iter().all(|color| color[0] == 0)
}
