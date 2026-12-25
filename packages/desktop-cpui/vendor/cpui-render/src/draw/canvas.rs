//! Pixel canvas: blending into an opaque `0xAARRGGBB` buffer.
//!
//! [`Canvas`] works in physical pixels; [`Stroke`] coordinates are logical pixels.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use crate::geometry::pixel;
use crate::parallel;
use crate::text::glyphs::GlyphFormat;
use crate::vector::{VectorScratch, draw_strokes_direct};

mod layer;
mod shade;
mod wall;
mod wide;

pub(crate) use shade::{Ink, Shade};
pub(crate) use wall::{Tinted, Wall};

/// A rectangle in physical pixels, half-open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct IRect {
    pub(crate) x0: i32,
    pub(crate) y0: i32,
    pub(crate) x1: i32,
    pub(crate) y1: i32,
}

impl IRect {
    pub(crate) fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            x0: x,
            y0: y,
            x1: x.saturating_add(w),
            y1: y.saturating_add(h),
        }
    }

    /// Moved by `(dx, dy)`.
    pub(crate) fn translate(self, (dx, dy): (i32, i32)) -> IRect {
        IRect {
            x0: self.x0 + dx,
            y0: self.y0 + dy,
            x1: self.x1 + dx,
            y1: self.y1 + dy,
        }
    }

    /// May return an empty rectangle.
    pub(crate) fn intersect(self, other: IRect) -> IRect {
        IRect {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }

    pub(crate) fn width(self) -> usize {
        (self.x1 - self.x0).max(0) as usize
    }

    pub(crate) fn is_empty(self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    /// Bounding rectangle of both, ignoring empty ones.
    pub(crate) fn union(self, other: IRect) -> IRect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        IRect {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    pub(crate) fn height(self) -> usize {
        (self.y1 - self.y0).max(0) as usize
    }

    /// Half the short side.
    pub(crate) fn max_radius(self) -> f32 {
        (self.width().min(self.height()) as f32 / 2.0).max(0.0)
    }

    pub(crate) fn pixels(self) -> usize {
        self.width().saturating_mul(self.height())
    }
}

pub(crate) struct Canvas<'a> {
    /// `0xAARRGGBB` pixels in rows.
    pub(crate) px: &'a mut [u32],
    pub(crate) width: usize,
    pub(crate) height: usize,
    /// Pixels per row, possibly more than `width`; the padding is never written.
    pub(crate) stride: usize,
    /// Writable area; all drawing is clipped to it.
    pub(crate) region: IRect,
    /// Canvas row of the first row in `px`; parallel bands start further down.
    pub(crate) top: usize,
    /// Maximum threads; 1 disables parallelism.
    pub(crate) threads: usize,
    /// Pixels keep their alpha; the ones of an opaque canvas are all `0xff`.
    pub(crate) alpha: bool,
}

impl<'a> Canvas<'a> {
    pub(crate) fn new(px: &'a mut [u32], width: usize, height: usize, stride: usize) -> Canvas<'a> {
        let region = IRect::new(0, 0, width as i32, height as i32);
        Canvas {
            px,
            width,
            height,
            stride,
            region,
            top: 0,
            threads: 1,
            alpha: false,
        }
    }

    pub(crate) fn limited(&mut self, region: IRect) -> Canvas<'_> {
        let region = region.intersect(self.region);
        Canvas {
            px: &mut *self.px,
            region,
            ..*self
        }
    }

    /// Moves the pixels in `rect` by `(dx, dy)`. Pixels moved past `rect` are dropped, and those
    /// it leaves behind keep their old values for the caller to redraw.
    pub(crate) fn move_rect(&mut self, rect: IRect, (dx, dy): (i32, i32), seam: &mut Vec<u32>) {
        let rect = rect.intersect(IRect::new(0, 0, self.width as i32, self.height as i32));
        // Where the pixels land within `rect`.
        let to = IRect {
            x0: rect.x0 + dx.max(0),
            y0: rect.y0 + dy.max(0),
            x1: rect.x1 + dx.min(0),
            y1: rect.y1 + dy.min(0),
        };
        if to.is_empty() || (dx, dy) == (0, 0) {
            return;
        }
        let (stride, x0, width) = (self.stride, to.x0 as usize, to.width());
        let rows = to.y0 as usize..to.y1 as usize;
        if dx == 0 {
            let columns = (x0, width);
            if parallel::move_rows(
                self.px,
                stride,
                self.threads,
                columns,
                rows.clone(),
                dy,
                seam,
            ) {
                return;
            }
        }
        let from_x = (to.x0 - dx) as usize;
        let mut copy = |y: usize| {
            let from = (y as isize - dy as isize) as usize * stride + from_x;
            self.px.copy_within(from..from + width, y * stride + x0);
        };
        // Rows that are read later are written last.
        if dy > 0 {
            rows.rev().for_each(&mut copy);
        } else {
            rows.for_each(&mut copy);
        }
    }

    pub(crate) fn shape(&self) -> Shape {
        Shape {
            width: self.width,
            height: self.height,
            stride: self.stride,
            region: self.region,
            alpha: self.alpha,
        }
    }

    /// A canvas over the rows `px` starting at row `top`, writable only there.
    pub(crate) fn band(px: &'a mut [u32], top: usize, shape: Shape) -> Canvas<'a> {
        let rows = px.len().div_ceil(shape.stride.max(1));
        let lines = IRect::new(0, top as i32, shape.width as i32, rows as i32);
        Canvas {
            px,
            width: shape.width,
            height: shape.height,
            stride: shape.stride,
            region: shape.region.intersect(lines),
            top,
            threads: 1,
            alpha: shape.alpha,
        }
    }

    /// Pixels of rows `from..to`.
    pub(crate) fn lines(&mut self, from: i32, to: i32) -> &mut [u32] {
        let start = (from as usize - self.top) * self.stride;
        let end = ((to as usize - self.top) * self.stride).min(self.px.len());
        &mut self.px[start.min(end)..end]
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Shape {
    width: usize,
    height: usize,
    stride: usize,
    region: IRect,
    alpha: bool,
}

/// `x / 255` rounded, exact for `0..=65025`.
#[inline(always)]
fn div255(x: u32) -> u32 {
    (x + 128 + ((x + 128) >> 8)) >> 8
}

/// Blends the non-premultiplied `src` over `dst` with coverage `cov` (0–255); opaque result.
#[inline(always)]
fn blend(dst: u32, src: u32, cov: u32) -> u32 {
    let a = (src >> 24) & 0xff;

    if a == 0 || cov == 0 {
        return dst;
    }

    let sa = div255(a * cov);

    if sa >= 255 {
        return src | 0xff00_0000;
    }
    mix(dst, src, sa)
}

/// Blends the color of `src` over `dst` with alpha `sa` (0–255), ignoring its own alpha.
///
/// Red and blue share one multiplication in 16-bit lanes. A lane peaks at 65025 and cannot
/// overflow with the carry, so results equal per-channel [`div255`].
#[inline(always)]
fn mix(dst: u32, src: u32, sa: u32) -> u32 {
    let da = 255 - sa;
    let rb = (src & 0x00ff_00ff) * sa + (dst & 0x00ff_00ff) * da + 0x0080_0080;
    let rb = ((rb + ((rb >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
    let g = div255(((src >> 8) & 0xff) * sa + ((dst >> 8) & 0xff) * da);
    0xff00_0000 | rb | (g << 8)
}

/// Blends the non-premultiplied `src` over `dst` with coverage `cov` (0–255), as src-over of
/// premultiplied pixels: `dst` keeps its alpha, moved toward opaque by `cov`.
#[inline(always)]
fn blend_alpha(dst: u32, src: u32, cov: u32) -> u32 {
    let a = (src >> 24) & 0xff;

    if a == 0 || cov == 0 {
        return dst;
    }

    let sa = div255(a * cov);

    if sa >= 255 {
        return src | 0xff00_0000;
    }
    mix_alpha(dst, src, sa)
}

/// [`mix`] over premultiplied pixels, which keep their alpha: the colors add up as their
/// coverage does, and the alpha becomes `sa + dst_alpha * (255 - sa) / 255`.
#[inline(always)]
fn mix_alpha(dst: u32, src: u32, sa: u32) -> u32 {
    let da = 255 - sa;
    let alpha = sa + div255((dst >> 24) * da);
    let rb = (src & 0x00ff_00ff) * sa + (dst & 0x00ff_00ff) * da + 0x0080_0080;
    let rb = ((rb + ((rb >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
    let g = div255(((src >> 8) & 0xff) * sa + ((dst >> 8) & 0xff) * da);
    (alpha << 24) | rb | (g << 8)
}

/// Linearly blends premultiplied `dst` toward premultiplied `src` by `sa` (0–255).
#[inline(always)]
fn mix_premul(dst: u32, src: u32, sa: u32) -> u32 {
    let da = 255 - sa;
    let rb = (src & 0x00ff_00ff) * sa + (dst & 0x00ff_00ff) * da + 0x0080_0080;
    let rb = ((rb + ((rb >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
    let ag = ((src >> 8) & 0x00ff_00ff) * sa + ((dst >> 8) & 0x00ff_00ff) * da + 0x0080_0080;
    let ag = ((ag + ((ag >> 8) & 0x00ff_00ff)) >> 8) & 0x00ff_00ff;
    (ag << 8) | rb
}

/// Blends the color of `src` over `dst` with alphas (0–255) per channel, ignoring its own alpha.
#[inline(always)]
fn mix_channels(dst: u32, src: u32, [ar, ag, ab]: [u32; 3]) -> u32 {
    let channel = |shift: u32, a: u32| {
        let (s, d) = ((src >> shift) & 0xff, (dst >> shift) & 0xff);
        div255(s * a + d * (255 - a)) << shift
    };
    0xff00_0000 | channel(16, ar) | channel(8, ag) | channel(0, ab)
}

/// Moves the opaque `d` toward `s` by weight `a` (1/256 units, 0–256).
///
/// Red and blue share one multiplication in 16-bit lanes that peak at 65280, so results equal
/// per-channel arithmetic.
#[inline(always)]
fn lerp(d: u32, s: u32, a: u32) -> u32 {
    let da = 256 - a;
    let rb = ((d & 0x00ff_00ff) * da + (s & 0x00ff_00ff) * a) >> 8;
    let g = ((d & 0x0000_ff00) * da + (s & 0x0000_ff00) * a) >> 8;
    0xff00_0000 | (rb & 0x00ff_00ff) | (g & 0x0000_ff00)
}

/// [`lerp`] including the alpha channel, for premultiplied pixels.
#[inline(always)]
fn lerp_alpha(d: u32, s: u32, a: u32) -> u32 {
    let da = 256 - a;
    let channel =
        |shift: u32| ((((d >> shift) & 0xff) * da + ((s >> shift) & 0xff) * a) >> 8) << shift;
    channel(24) | channel(16) | channel(8) | channel(0)
}

/// `radii`: top left, top right, bottom right, bottom left.
#[inline(always)]
fn corner_radius(radii: [f32; 4], left: bool, top: bool) -> f32 {
    match (left, top) {
        (true, true) => radii[0],
        (false, true) => radii[1],
        (false, false) => radii[2],
        (true, false) => radii[3],
    }
}

/// How strong a soft shadow is along one row, at each column.
#[derive(Clone, Copy)]
pub(super) struct Falloff {
    area: IRect,
    /// The radii of the left and right corners on the row's side.
    radii: (f32, f32),
    blur: f32,
    /// The shadow color's alpha.
    strength: f32,
    /// The middle of the row's pixels.
    y: f32,
}

impl Falloff {
    /// The opacity (0–255) at column `x`.
    #[inline(always)]
    pub(super) fn at(self, x: i32) -> u32 {
        let px = x as f32 + 0.5;
        let left = 2.0 * px < (self.area.x0 + self.area.x1) as f32;
        let r = if left { self.radii.0 } else { self.radii.1 };
        let d = rounded_distance(self.area, r, px, self.y);
        // Smoothstep: half strength at the edge.
        let u = ((d / self.blur + 1.0) / 2.0).clamp(0.0, 1.0);
        (self.strength * (1.0 - u * u * (3.0 - 2.0 * u))) as u32
    }
}

/// Pixel coverage (`0..=255`) inside `area` rounded by corner radius `r`, at physical pixel
/// `(x, y)`.
///
/// Pixels strictly inside or outside the corner arc exit after a single center check; pixels
/// straddling the boundary use 2×2 sub-pixel SDF averaging so small radii (`2–4 px`) stay smooth
/// and symmetric across fills, clips, gradients, and restored corners.
#[inline(always)]
pub(super) fn rounded_coverage(area: IRect, r: f32, x: i32, y: i32) -> u32 {
    let (fx, fy) = (x as f32, y as f32);
    let d = rounded_distance(area, r, fx + 0.5, fy + 0.5);
    if d <= -0.75 {
        return 255;
    }
    if d >= 0.75 {
        return 0;
    }
    let mut sum = 0.0f32;
    for oy in [0.25, 0.75] {
        for ox in [0.25, 0.75] {
            let sd = rounded_distance(area, r, fx + ox, fy + oy);
            sum += (0.5 - 2.0 * sd).clamp(0.0, 1.0);
        }
    }
    (sum * (255.0 / 4.0) + 0.5) as u32
}

/// Signed distance to the rounded rectangle's edge, negative inside.
#[inline(always)]
fn rounded_distance(area: IRect, r: f32, px: f32, py: f32) -> f32 {
    let half_w = (area.x1 - area.x0) as f32 / 2.0;
    let half_h = (area.y1 - area.y0) as f32 / 2.0;
    let qx = (px - (area.x0 as f32 + half_w)).abs() - (half_w - r);
    let qy = (py - (area.y0 as f32 + half_h)).abs() - (half_h - r);
    let outside = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

/// Cost of blending a pixel relative to overwriting it, for sizing parallel work.
pub(crate) const BLEND_COST: usize = 8;

/// A basic stroke shape, in logical pixels.
///
/// A line of no length, or a circle too small to see, is a dot as wide as the stroke.
///
/// # Examples
///
/// ```
/// # use cpui_render::{Color, Stroke};
/// # cpui_render::doctest::frame(|frame| {
/// // A check mark.
/// let check = [Stroke::Line(4.0, 9.0, 8.0, 13.0), Stroke::Line(8.0, 13.0, 16.0, 5.0)];
/// let clip = frame.bounds();
/// frame.stroke(&check, 2.0, Color::hex(0x16a34a), clip);
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum Stroke {
    /// A line segment from `(x0, y0)` to `(x1, y1)` with round ends.
    Line(f32, f32, f32, f32),
    /// A circle around `(x, y)` with radius `r`.
    Circle(f32, f32, f32),
    /// An arc of the circle around `(x, y)` with radius `r`, from the angle `from` to `to`
    /// (radians, `from < to`). The angles may be any number of turns around, as a spinner's
    /// grow: from 4π to 5π is the arc from 0 to π, and an arc of a turn or more is the circle.
    ///
    /// Angle 0 points right; screen y points down, so -π to 0 is the top half. The ends are round.
    Arc(f32, f32, f32, f32, f32),
}

impl Stroke {
    /// The same shape, with an arc starting within the first turn, which draws and caches alike.
    pub(crate) fn wrapped(self) -> Stroke {
        match self {
            Stroke::Arc(cx, cy, r, from, to) => {
                // `rem_euclid` can round up to a whole turn.
                let start = from.rem_euclid(TAU) % TAU;
                Stroke::Arc(cx, cy, r, start, start + (to - from))
            }
            other => other,
        }
    }

    /// Returns the outline of a rounded rectangle as four sides and four corner arcs.
    ///
    /// `radius` (logical pixels), one or per corner, should be at most half the short side of
    /// `rect`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect, Stroke};
    /// # cpui_render::doctest::frame(|frame| {
    /// let outline = Stroke::rounded_rect(Rect::new(10.0, 10.0, 80.0, 40.0), 6.0);
    /// let clip = frame.bounds();
    /// frame.stroke(&outline, 1.5, Color::hex(0x71717a), clip);
    /// # });
    /// ```
    pub fn rounded_rect(rect: crate::Rect, radius: impl Into<crate::Corners>) -> [Stroke; 8] {
        let [tl, tr, br, bl] = radius.into().to_array();
        let (x, y) = (rect.x, rect.y);
        let (right, bottom) = (rect.right(), rect.bottom());
        [
            Stroke::Line(x + tl, y, right - tr, y),
            Stroke::Arc(right - tr, y + tr, tr, -FRAC_PI_2, 0.0),
            Stroke::Line(right, y + tr, right, bottom - br),
            Stroke::Arc(right - br, bottom - br, br, 0.0, FRAC_PI_2),
            Stroke::Line(right - br, bottom, x + bl, bottom),
            Stroke::Arc(x + bl, bottom - bl, bl, FRAC_PI_2, PI),
            Stroke::Line(x, bottom - bl, x, y + tl),
            Stroke::Arc(x + tl, y + tl, tl, -PI, -FRAC_PI_2),
        ]
    }

    /// (left, top, right, bottom) in logical pixels, without the pen width.
    fn bounds(self) -> (f32, f32, f32, f32) {
        match self {
            Stroke::Line(x0, y0, x1, y1) => (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)),
            Stroke::Circle(cx, cy, r) | Stroke::Arc(cx, cy, r, ..) => {
                (cx - r, cy - r, cx + r, cy + r)
            }
        }
    }

    /// Physical pixels that may be covered: includes `half` the pen and 1 pixel of antialiasing.
    fn pixel_area(self, half: f32, scale: f32) -> IRect {
        let (left, top, right, bottom) = self.bounds();
        IRect {
            x0: pixel((left * scale - half - 1.0).floor()),
            y0: pixel((top * scale - half - 1.0).floor()),
            x1: pixel((right * scale + half + 1.0).ceil()),
            y1: pixel((bottom * scale + half + 1.0).ceil()),
        }
    }
}

/// Physical pixels the stroke may cover; `None` when `shapes` is empty.
pub(crate) fn stroke_area(shapes: &[Stroke], width: f32, scale: f32) -> Option<IRect> {
    let half = width * scale / 2.0;
    shapes.iter().map(|s| s.pixel_area(half, scale)).reduce(|a, b| IRect {
        x0: a.x0.min(b.x0),
        y0: a.y0.min(b.y0),
        x1: a.x1.max(b.x1),
        y1: a.y1.max(b.y1),
    })
}

/// Shorter spans of a shadow row blend pixel by pixel: finding their constant part costs more
/// than it saves. As measured, that is below about 256 pixels on 64-bit ARM, and below 32 on
/// x86-64, where each pixel costs more.
const SHADOW_SPAN: i32 = if cfg!(target_arch = "aarch64") {
    256
} else {
    32
};

/// Buffers owned by the renderer, so drawing stops allocating once they have grown.
#[derive(Default)]
pub(crate) struct Scratch {
    /// Polygon vertices in physical pixels.
    pub(crate) points: Vec<(f32, f32)>,
    /// Coverage of one polygon row.
    pub(crate) cover: Vec<f32>,
    /// Paths and masks of strokes and vector paths.
    pub(crate) vector: VectorScratch,
    /// Samples and rows of a capture blended scaled.
    pub(crate) layer: layer::LayerBuffers,
    /// Backdrop corner pixels saved around active rounded clips, stacked for nesting.
    pub(crate) corners: Vec<u32>,
    /// The colors of the gradient being drawn.
    pub(crate) ramp: Vec<crate::gradient::Fine>,
}

/// The radii `area` is rounded with, from the top left, clockwise, each at most half its shorter
/// side, and the squares of its corners, which do not overlap and are empty where square; `None`
/// if it is square.
pub(crate) fn corner_tiles(area: IRect, radii: [f32; 4]) -> Option<([f32; 4], [IRect; 4])> {
    if area.is_empty() {
        return None;
    }
    let limit = area.max_radius();
    let radii = radii.map(|r| match r.clamp(0.0, limit) {
        r if r > 0.5 => r,
        _ => 0.0,
    });
    if radii.iter().all(|&r| r <= 0.0) {
        return None;
    }
    let IRect { x0, y0, x1, y1 } = area;
    // Split at the middle, so that the corners of a circle of odd size do not overlap.
    let (mid_x, mid_y) = (x0 + (x1 - x0 + 1) / 2, y0 + (y1 - y0 + 1) / 2);
    let n = radii.map(|r| r.ceil() as i32);
    let tile = |x0, y0, x1, y1| IRect { x0, y0, x1, y1 };
    Some((
        radii,
        [
            tile(x0, y0, (x0 + n[0]).min(mid_x), (y0 + n[0]).min(mid_y)),
            tile((x1 - n[1]).max(mid_x), y0, x1, (y0 + n[1]).min(mid_y)),
            tile((x1 - n[2]).max(mid_x), (y1 - n[2]).max(mid_y), x1, y1),
            tile(x0, (y1 - n[3]).max(mid_y), (x0 + n[3]).min(mid_x), y1),
        ],
    ))
}

impl Canvas<'_> {
    /// Fills the canvas, forcing opacity unless it keeps alpha.
    pub(crate) fn fill(&mut self, color: u32) {
        let n = (self.stride * self.height).min(self.px.len());
        let color = if self.alpha {
            color
        } else {
            color | 0xff00_0000
        };
        let (color, stride, threads) = (color, self.stride, self.threads);
        parallel::bands(&mut self.px[..n], stride, threads, n, |_, band| {
            band.fill(color);
        });
    }

    /// Like [`Self::fill`], skipping `covered`.
    pub(crate) fn fill_except(&mut self, color: u32, covered: Option<Covered>) {
        let Some(covered) = covered else {
            return self.fill(color);
        };
        let all = IRect {
            x0: 0,
            y0: 0,
            x1: self.width as i32,
            y1: self.height as i32,
        };
        let color = if self.alpha {
            color
        } else {
            color | 0xff00_0000
        };
        for y in 0..self.height as i32 {
            for (a, b) in uncovered(all, Some(covered), y) {
                self.span(y, a, b).fill(color);
            }
        }
    }

    /// Fills `background`, then `rects` in order, forcing opacity.
    ///
    /// Writes in address order: rows between rectangle edges are identical, so one is built and
    /// copied.
    pub(crate) fn fill_layered(&mut self, background: u32, rects: &[(IRect, u32)]) {
        let (stride, threads, w) = (self.stride, self.threads, self.width as i32);
        if stride == 0 {
            return;
        }
        let n = (stride * self.height).min(self.px.len());
        let force = if self.alpha { 0 } else { 0xff00_0000 };
        parallel::bands(&mut self.px[..n], stride, threads, n, |first, band| {
            let (mut y, bottom) = (first as i32, (first + band.len().div_ceil(stride)) as i32);
            while y < bottom {
                let end = rects
                    .iter()
                    .flat_map(|(r, _)| [r.y0, r.y1])
                    .filter(|&edge| edge > y)
                    .fold(bottom, i32::min);
                let from = (y as usize - first) * stride;
                let to = ((end as usize - first) * stride).min(band.len());
                let (head, rest) = band[from..to].split_at_mut(stride.min(to - from));
                head.fill(background | force);
                for &(r, color) in rects {
                    let last = (w as usize).min(head.len());
                    let (a, b) = (r.x0.clamp(0, w) as usize, r.x1.clamp(0, w) as usize);
                    if r.y0 <= y && y < r.y1 && a < b.min(last) {
                        head[a..b.min(last)].fill(color | force);
                    }
                }
                for line in rest.chunks_mut(stride) {
                    line.copy_from_slice(&head[..line.len()]);
                }
                y = end;
            }
        });
    }

    /// Clears `area`, within the canvas, to transparent: where a frame that keeps alpha redraws.
    pub(crate) fn clear(&mut self, area: IRect) {
        let all = IRect::new(0, 0, self.width as i32, self.height as i32);
        let Some(v) = self.visible(area, all) else {
            return;
        };
        for y in v.y0..v.y1 {
            self.span(y, v.x0, v.x1).fill(0);
        }
    }

    /// Draws a rectangle, blending unless opaque, and skips `covered`. With `tint` it writes the
    /// background image showing through instead.
    pub(crate) fn rect(
        &mut self,
        area: IRect,
        color: u32,
        clip: IRect,
        covered: Option<Covered>,
        tint: Option<Tinted<'_>>,
    ) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let opaque = color >> 24 == 0xff;
        let alpha = self.alpha;
        let (stride, threads) = (self.stride, self.threads);
        let work = v.pixels() * if opaque { 1 } else { BLEND_COST };

        parallel::bands(
            self.lines(v.y0, v.y1),
            stride,
            threads,
            work,
            |first, band| {
                for (i, line) in band.chunks_mut(stride).enumerate() {
                    let y = v.y0 + (first + i) as i32;

                    for (a, b) in uncovered(v, covered, y) {
                        let row = &mut line[a as usize..b as usize];

                        if let Some(tint) = tint {
                            tint.write(y, a, row);
                        } else if opaque {
                            row.fill(color);
                        } else if alpha {
                            wide::mix_span_alpha(row, color, color >> 24);
                        } else {
                            wide::mix_span(row, color, color >> 24);
                        }
                    }
                }
            },
        );
    }

    /// Draws an antialiased rounded rectangle, skipping `covered`; `tint` as in [`Self::rect`].
    ///
    /// `radii` start top left, clockwise, each capped at half the short side.
    pub(crate) fn rounded_rect(
        &mut self,
        area: IRect,
        radii: [f32; 4],
        color: u32,
        clip: IRect,
        covered: Option<Covered>,
        tint: Option<Tinted<'_>>,
    ) {
        match self.alpha {
            true => self.rounded_rect_as::<true>(area, radii, color, clip, covered, tint),
            false => self.rounded_rect_as::<false>(area, radii, color, clip, covered, tint),
        }
    }

    /// [`Self::rounded_rect`] with the canvas mode fixed, so that its loops do not branch on it.
    fn rounded_rect_as<const ALPHA: bool>(
        &mut self,
        area: IRect,
        radii: [f32; 4],
        color: u32,
        clip: IRect,
        covered: Option<Covered>,
        tint: Option<Tinted<'_>>,
    ) {
        let limit = area.max_radius();
        let radii = radii.map(|r| r.clamp(0.0, limit));

        if radii.iter().all(|&r| r <= 0.5) {
            self.rect(area, color, clip, covered, tint);
            return;
        }

        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let center = (
            (area.x0 + area.x1) as f32 / 2.0,
            (area.y0 + area.y1) as f32 / 2.0,
        );
        let opaque = color >> 24 == 0xff;
        let alpha = ALPHA;
        // Only the corners need distances to an arc.
        let r_max = radii.iter().copied().fold(0.0, f32::max).ceil() as i32;

        for y in v.y0..v.y1 {
            let py = y as f32 + 0.5;
            let (solid0, solid1) = if y >= area.y0 + r_max && y < area.y1 - r_max {
                (i32::MIN, i32::MAX)
            } else {
                (area.x0 + r_max, area.x1 - r_max)
            };

            for (a, b) in uncovered(v, covered, y) {
                // Left corner, solid middle (possibly empty), right corner.
                let mid0 = solid0.clamp(a, b);
                let mid1 = solid1.clamp(mid0, b);
                let row = self.span(y, a, b);
                let (left, rest) = row.split_at_mut((mid0 - a) as usize);
                let (mid, right) = rest.split_at_mut((mid1 - mid0) as usize);

                if let Some(tint) = tint {
                    tint.write(y, mid0, mid);
                } else if opaque {
                    mid.fill(color);
                } else if alpha {
                    wide::mix_span_alpha(mid, color, color >> 24);
                } else {
                    wide::mix_span(mid, color, color >> 24);
                }

                for (start, part) in [(a, left), (mid1, right)] {
                    for (i, p) in part.iter_mut().enumerate() {
                        let x = start + i as i32;
                        let px = x as f32 + 0.5;
                        let r = corner_radius(radii, px < center.0, py < center.1);
                        let cov = rounded_coverage(area, r, x, y);

                        if cov > 0 {
                            let color = tint.map_or(color, |t| t.at(x, y));
                            *p = if alpha {
                                blend_alpha(*p, color, cov)
                            } else {
                                blend(*p, color, cov)
                            };
                        }
                    }
                }
            }
        }
    }

    /// Fills outside the corner arcs with `color`, rounding content drawn square; `tint` as in
    /// [`Self::rect`].
    ///
    /// `radii` start top left, clockwise, each capped at half the short side.
    pub(crate) fn round_corners(
        &mut self,
        area: IRect,
        radii: [f32; 4],
        color: u32,
        clip: IRect,
        tint: Option<Tinted<'_>>,
    ) {
        match self.alpha {
            true => self.round_corners_as::<true>(area, radii, color, clip, tint),
            false => self.round_corners_as::<false>(area, radii, color, clip, tint),
        }
    }

    /// [`Self::round_corners`] with the canvas mode fixed, so that its loops do not branch on it.
    fn round_corners_as<const ALPHA: bool>(
        &mut self,
        area: IRect,
        radii: [f32; 4],
        color: u32,
        clip: IRect,
        tint: Option<Tinted<'_>>,
    ) {
        let Some((radii, corners)) = corner_tiles(area, radii) else {
            return;
        };

        for (corner, r) in corners.into_iter().zip(radii) {
            let Some(v) = self.visible(corner, clip) else {
                continue;
            };

            for y in v.y0..v.y1 {
                for (i, p) in self.span(y, v.x0, v.x1).iter_mut().enumerate() {
                    let x = v.x0 + i as i32;
                    let cov = 255 - rounded_coverage(area, r, x, y);

                    if cov > 0 {
                        let color = tint.map_or(color, |t| t.at(x, y));
                        *p = if ALPHA {
                            blend_alpha(*p, color, cov)
                        } else {
                            blend(*p, color, cov)
                        };
                    }
                }
            }
        }
    }

    /// Puts the pixels `saved` from `tiles` back outside the corners of `area` rounded by `radii`,
    /// blended with what is drawn there along the arcs.
    pub(crate) fn restore_rounded_corners(
        &mut self,
        area: IRect,
        radii: [f32; 4],
        tiles: [IRect; 4],
        saved: &[u32],
    ) {
        let alpha = self.alpha;
        let mut saved = saved.iter();
        for (tile, r) in tiles.into_iter().zip(radii) {
            for y in tile.y0..tile.y1 {
                let row = self.span(y, tile.x0, tile.x1).iter_mut().zip(saved.by_ref());
                for (x, (p, &backdrop)) in (tile.x0..).zip(row) {
                    match rounded_coverage(area, r, x, y) {
                        0 => *p = backdrop,
                        255 => {}
                        cov if alpha => *p = mix_premul(backdrop, *p, cov),
                        cov => *p = mix(backdrop, *p, cov),
                    }
                }
            }
        }
    }

    /// Draws a rounded rectangle's shadow, fading from `blur` pixels inside the edge to `blur`
    /// outside. Skips `covered`.
    pub(crate) fn shadow(
        &mut self,
        area: IRect,
        radii: [f32; 4],
        blur: f32,
        color: u32,
        clip: IRect,
        covered: Option<Covered>,
    ) {
        match self.alpha {
            true => self.shadow_as::<true>(area, radii, blur, color, clip, covered),
            false => self.shadow_as::<false>(area, radii, blur, color, clip, covered),
        }
    }

    /// [`Self::shadow`] with the canvas mode fixed, so that its loops do not branch on it.
    fn shadow_as<const ALPHA: bool>(
        &mut self,
        area: IRect,
        radii: [f32; 4],
        blur: f32,
        color: u32,
        clip: IRect,
        covered: Option<Covered>,
    ) {
        let spread = pixel(blur.ceil());
        let outer = IRect {
            x0: area.x0 - spread,
            y0: area.y0 - spread,
            x1: area.x1 + spread,
            y1: area.y1 + spread,
        };
        let Some(v) = self.visible(outer, clip) else {
            return;
        };
        let radii = radii.map(|r| r.min(area.max_radius()).max(0.0));
        let strength = ((color >> 24) & 0xff) as f32;
        let alpha = ALPHA;

        let middle = (area.x0 as f32 + (area.x1 - area.x0) as f32 / 2.0).floor() as i32;
        let center = (area.y0 + area.y1) as f32 / 2.0;
        for y in v.y0..v.y1 {
            let py = y as f32 + 0.5;
            let top = py < center;
            let falloff = Falloff {
                area,
                radii: (
                    corner_radius(radii, true, top),
                    corner_radius(radii, false, top),
                ),
                blur,
                strength,
                y: py,
            };
            let opacity = |x| falloff.at(x);
            for (start, end) in uncovered(v, covered, y) {
                // Along a row, the opacity rises toward the middle of the shadow and falls after
                // it: two binary searches find the part at its peak, which blends as one span.
                let (first, last) = match end - start >= SHADOW_SPAN && blur > 0.0 {
                    true => {
                        let center = middle.clamp(start, end - 1);
                        let peak = opacity(center);
                        let first = shadow_partition(start, center, |x| opacity(x) < peak);
                        let last = shadow_partition(center + 1, end, |x| opacity(x) == peak);
                        let row = self.span(y, first, last);
                        match alpha {
                            true => wide::mix_span_alpha(row, color, peak),
                            false => wide::mix_span(row, color, peak),
                        }
                        (first, last)
                    }
                    false => (end, end),
                };
                for (from, to) in [(start, first), (last, end)] {
                    let row = self.span(y, from, to);
                    match alpha {
                        true => wide::mix_falloff_alpha(row, from, falloff, color),
                        false => wide::mix_falloff(row, from, falloff, color),
                    }
                }
            }
        }
    }

    /// Strokes `shapes` with round caps and joins, moved by `shift` whole physical pixels;
    /// coordinates and `width` are logical pixels.
    ///
    /// Each pixel blends once, so translucent crossings do not darken.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn stroke(
        &mut self,
        shapes: &[Stroke],
        width: f32,
        scale: f32,
        shift: (i32, i32),
        color: u32,
        clip: IRect,
        scratch: &mut VectorScratch,
    ) {
        draw_strokes_direct(self, shapes, width, scale, shift, color, clip, scratch);
    }

    /// Draws an 8-bit coverage mask the size of `area` in `color`, without remapping coverage.
    ///
    /// # Panics
    ///
    /// Panics if `data` is shorter than the area of `area` and the visible part reaches past it.
    pub(crate) fn coverage(&mut self, area: IRect, data: &[u8], color: u32, clip: IRect) {
        match self.alpha {
            true => self.coverage_as::<true>(area, data, color, clip),
            false => self.coverage_as::<false>(area, data, color, clip),
        }
    }

    /// [`Self::coverage`] with the canvas mode fixed, so that its loops do not branch on it.
    fn coverage_as<const ALPHA: bool>(
        &mut self,
        area: IRect,
        data: &[u8],
        color: u32,
        clip: IRect,
    ) {
        let opacity = (color >> 24) & 0xff;
        let Some(v) = self.visible(area, clip).filter(|_| opacity > 0) else {
            return;
        };
        let (w, cols) = (area.width(), v.width());
        let alpha = ALPHA;

        for y in v.y0..v.y1 {
            let src = (y - area.y0) as usize * w + (v.x0 - area.x0) as usize;
            let mask = &data[src..src + cols];
            let row = self.row(y, v);

            match (alpha, opacity == 255) {
                (false, true) => wide::mix_mask(row, mask, color),
                (true, true) => wide::mix_mask_alpha(row, mask, color),
                (false, false) => wide::mix_mask_opacity(row, mask, color, opacity),
                (true, false) => wide::mix_mask_opacity_alpha(row, mask, color, opacity),
            }
        }
    }

    /// Draws a glyph's bitmap of `format` the size of `area`: in `color`, or at the opacity
    /// `color` (0–255) for color glyphs.
    pub(crate) fn glyph(
        &mut self,
        format: GlyphFormat,
        area: IRect,
        data: &[u8],
        color: u32,
        clip: IRect,
        subpixel_gammas: &[[u8; 256]; 16],
    ) {
        match format {
            GlyphFormat::Coverage => self.coverage(area, data, color, clip),
            GlyphFormat::Subpixel => self.subpixel(area, data, color, clip, subpixel_gammas),
            GlyphFormat::Color => self.rgba(area, data, color, clip),
        }
    }

    /// Draws red, green and blue coverage, three bytes per pixel of `area`, in `color`, applying
    /// per-channel DirectWrite subpixel gamma LUTs so colored ink matches `gpui-wgpu`.
    ///
    /// # Panics
    ///
    /// Panics if `data` is shorter than three bytes per pixel of `area` and the visible part
    /// reaches past it.
    pub(crate) fn subpixel(
        &mut self,
        area: IRect,
        data: &[u8],
        color: u32,
        clip: IRect,
        subpixel_gammas: &[[u8; 256]; 16],
    ) {
        let alpha = (color >> 24) & 0xff;
        let Some(v) = self.visible(area, clip).filter(|_| alpha > 0) else {
            return;
        };
        let r_bin = ((((color >> 16) & 0xff) * 15 + 127) / 255) as usize;
        let g_bin = ((((color >> 8) & 0xff) * 15 + 127) / 255) as usize;
        let b_bin = (((color & 0xff) * 15 + 127) / 255) as usize;
        let lut_r = &subpixel_gammas[r_bin.min(15)];
        let lut_g = &subpixel_gammas[g_bin.min(15)];
        let lut_b = &subpixel_gammas[b_bin.min(15)];
        let (w, cols) = (area.width(), v.width());

        for y in v.y0..v.y1 {
            let src = ((y - area.y0) as usize * w + (v.x0 - area.x0) as usize) * 3;
            let coverage = data[src..src + cols * 3].as_chunks::<3>().0;
            for (p, &[cr, cg, cb]) in self.row(y, v).iter_mut().zip(coverage) {
                let mapped = [
                    lut_r[usize::from(cr)],
                    lut_g[usize::from(cg)],
                    lut_b[usize::from(cb)],
                ];
                let rgb = match alpha {
                    255 => mapped.map(u32::from),
                    _ => mapped.map(|m| div255(alpha * u32::from(m))),
                };
                match rgb {
                    [0, 0, 0] => {}
                    [r, g, b] if r == g && g == b => *p = mix(*p, color, r),
                    rgb => *p = mix_channels(*p, color, rgb),
                }
            }
        }
    }

    /// Draws a non-premultiplied RGBA8 bitmap the size of `area` at `opacity` (0–255).
    ///
    /// # Panics
    ///
    /// Panics if `data` is shorter than 4 bytes per pixel of `area` and the visible part reaches
    /// past it.
    pub(crate) fn rgba(&mut self, area: IRect, data: &[u8], opacity: u32, clip: IRect) {
        match self.alpha {
            true => self.rgba_as::<true>(area, data, opacity, clip),
            false => self.rgba_as::<false>(area, data, opacity, clip),
        }
    }

    /// [`Self::rgba`] with the canvas mode fixed, so that its loops do not branch on it.
    fn rgba_as<const ALPHA: bool>(&mut self, area: IRect, data: &[u8], opacity: u32, clip: IRect) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let (w, cols) = (area.width(), v.width());
        let alpha = ALPHA;

        for y in v.y0..v.y1 {
            let src = ((y - area.y0) as usize * w + (v.x0 - area.x0) as usize) * 4;

            for (p, rgba) in
                self.row(y, v).iter_mut().zip(data[src..src + cols * 4].as_chunks::<4>().0)
            {
                let [r, g, b, a] = rgba.map(u32::from);
                let color = (a << 24) | (r << 16) | (g << 8) | b;
                *p = if alpha {
                    blend_alpha(*p, color, opacity)
                } else {
                    blend(*p, color, opacity)
                };
            }
        }
    }

    /// Scales a non-premultiplied RGBA bitmap of `size` into `area` by nearest neighbor.
    ///
    /// # Panics
    ///
    /// Panics if `data` is shorter than 4 bytes per pixel of `size`.
    pub(crate) fn rgba_scaled(
        &mut self,
        area: IRect,
        (width, height): (usize, usize),
        data: &[u8],
        opacity: u32,
        clip: IRect,
    ) {
        match self.alpha {
            true => self.rgba_scaled_as::<true>(area, (width, height), data, opacity, clip),
            false => self.rgba_scaled_as::<false>(area, (width, height), data, opacity, clip),
        }
    }

    /// [`Self::rgba_scaled`] with the canvas mode fixed, so that its loops do not branch on it.
    fn rgba_scaled_as<const ALPHA: bool>(
        &mut self,
        area: IRect,
        (width, height): (usize, usize),
        data: &[u8],
        opacity: u32,
        clip: IRect,
    ) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        if width == 0 || height == 0 {
            return;
        }
        let (w, h) = (area.width(), area.height());
        // 32-bit fraction fixed point. The step must round up, or pixels on a source boundary
        // take the previous pixel, unlike the vertical integer division.
        let step = ((width as u64) << 32).div_ceil(w as u64);
        let first = (v.x0 - area.x0) as u64 * step;
        let alpha = ALPHA;
        for y in v.y0..v.y1 {
            let row = ((y - area.y0) as usize * height / h).min(height - 1);
            let line = &data[row * width * 4..(row + 1) * width * 4];
            let mut at = first;
            for p in self.row(y, v) {
                let x = ((at >> 32) as usize).min(width - 1) * 4;
                let [r, g, b, a] = [line[x], line[x + 1], line[x + 2], line[x + 3]].map(u32::from);
                let color = (a << 24) | (r << 16) | (g << 8) | b;
                *p = if alpha {
                    blend_alpha(*p, color, opacity)
                } else {
                    blend(*p, color, opacity)
                };
                at += step;
            }
        }
    }

    /// Fills an antialiased convex polygon (physical pixels, either winding), moved by `shift`
    /// whole pixels, 4 scanlines per row.
    pub(crate) fn polygon(
        &mut self,
        points: &[(f32, f32)],
        shift: (i32, i32),
        color: u32,
        clip: IRect,
        cover: &mut Vec<f32>,
    ) {
        match self.alpha {
            true => self.polygon_as::<true>(points, shift, color, clip, cover),
            false => self.polygon_as::<false>(points, shift, color, clip, cover),
        }
    }

    /// [`Self::polygon`] with the canvas mode fixed, so that its loops do not branch on it.
    fn polygon_as<const ALPHA: bool>(
        &mut self,
        points: &[(f32, f32)],
        shift: (i32, i32),
        color: u32,
        clip: IRect,
        cover: &mut Vec<f32>,
    ) {
        if points.len() < 3 {
            return;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in points {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let area = IRect {
            x0: pixel(x0.floor()),
            y0: pixel(y0.floor()),
            x1: pixel(x1.ceil()),
            y1: pixel(y1.ceil()),
        };
        let Some(v) = self.visible(area.translate(shift), clip) else {
            return;
        };
        cover.clear();
        cover.resize(v.width(), 0.0);
        // Crossings are found where the points are, before the shift.
        let (dx, dy) = shift;
        let (vx0, vx1) = (v.x0 - dx, v.x1 - dx);
        let alpha = ALPHA;
        for y in v.y0..v.y1 {
            cover.fill(0.0);
            for k in 0..4 {
                let sy = (y - dy) as f32 + 0.125 + k as f32 * 0.25;
                // A convex polygon spans from the leftmost to the rightmost crossing.
                let (mut l, mut r) = (f32::MAX, f32::MIN);
                for (i, &(ax, ay)) in points.iter().enumerate() {
                    let (bx, by) = points[(i + 1) % points.len()];
                    if (ay <= sy) == (by <= sy) {
                        continue;
                    }
                    let x = ax + (sy - ay) / (by - ay) * (bx - ax);
                    (l, r) = (l.min(x), r.max(x));
                }
                if l >= r {
                    continue;
                }
                let (from, to) = ((l.floor() as i32).max(vx0), (r.ceil() as i32).min(vx1));
                for x in from..to {
                    let part = (r.min(x as f32 + 1.0) - l.max(x as f32)).clamp(0.0, 1.0);
                    cover[(x - vx0) as usize] += part * 0.25;
                }
            }
            for (p, &c) in self.row(y, v).iter_mut().zip(cover.iter()) {
                let cov = (c.min(1.0) * 255.0).round() as u32;
                if cov > 0 {
                    *p = if alpha {
                        blend_alpha(*p, color, cov)
                    } else {
                        blend(*p, color, cov)
                    };
                }
            }
        }
    }

    pub(crate) fn visible(&self, area: IRect, clip: IRect) -> Option<IRect> {
        let canvas = IRect::new(0, 0, self.width as i32, self.height as i32);
        let v = area.intersect(clip).intersect(canvas).intersect(self.region);
        (!v.is_empty()).then_some(v)
    }

    fn row(&mut self, y: i32, v: IRect) -> &mut [u32] {
        self.span(y, v.x0, v.x1)
    }

    fn span(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let start = (y as usize - self.top) * self.stride;
        &mut self.px[start + x0 as usize..start + x1 as usize]
    }
}

/// The pixels an opaque rounded rectangle is certain to cover completely.
///
/// Rows at least one radius from the top and bottom are covered whole, other rows lose one radius
/// on each side. Shadows, borders and scrims drawn beneath the rectangle can skip these pixels.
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
#[derive(Debug, Clone, Copy)]
pub struct Covered {
    area: IRect,
    /// Corner radii from the top left, clockwise, rounded up, at most half the short side.
    r: [i32; 4],
}

impl Covered {
    pub(crate) fn new(area: IRect, radii: [f32; 4]) -> Self {
        let limit = area.max_radius();
        Covered {
            area,
            r: radii.map(|r| r.clamp(0.0, limit).ceil() as i32),
        }
    }

    /// Covered half-open columns of row `y`, possibly empty.
    pub(super) fn span(self, y: i32) -> (i32, i32) {
        let a = self.area;
        let [tl, tr, br, bl] = self.r;
        // Within a corner's rows, skip its square; a row can be within both on its side.
        let inset = |top: i32, bottom: i32| {
            let top = if y < a.y0 + top { top } else { 0 };
            top.max(if y >= a.y1 - bottom { bottom } else { 0 })
        };
        if y < a.y0 || y >= a.y1 {
            (0, 0)
        } else {
            (a.x0 + inset(tl, bl), a.x1 - inset(tr, br))
        }
    }
}

/// Uncovered parts of row `y` of `v`: two spans, either possibly empty.
fn uncovered(v: IRect, covered: Option<Covered>, y: i32) -> [(i32, i32); 2] {
    let Some((c0, c1)) = covered.map(|c| c.span(y)).filter(|(c0, c1)| c0 < c1) else {
        return [(v.x0, v.x1), (v.x1, v.x1)];
    };
    let left_end = c0.clamp(v.x0, v.x1);
    let right_start = c1.clamp(left_end, v.x1);
    [(v.x0, left_end), (right_start, v.x1)]
}

/// Returns the first column of `start..end` where `test`, true and then false along it, is false.
fn shadow_partition(mut start: i32, mut end: i32, test: impl Fn(i32) -> bool) -> i32 {
    while start < end {
        let middle = start + (end - start) / 2;
        if test(middle) {
            start = middle + 1;
        } else {
            end = middle;
        }
    }
    start
}

#[cfg(test)]
mod tests;
