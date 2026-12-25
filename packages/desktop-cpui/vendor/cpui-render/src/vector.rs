//! 2D vector paths and stroke styles rasterized through `zeno`.
//!
//! [`Path`] records subpaths of lines, Bézier curves and circular arcs. [`Frame::fill_path`] and
//! [`Frame::stroke_path`] rasterize them into the frame with antialiasing, using the same
//! `zeno` stroker that draws icons and [`Stroke`](crate::Stroke) shapes.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::hash::{Hash, Hasher};

use zeno::{self, Origin, Point, Transform, Vector, Verb};

use crate::cache::FxHasher;
use crate::draw::canvas::{Canvas, IRect, Ink, Stroke, stroke_area};
use crate::geometry::pixel;
use crate::gradient::{ColorStop, GradientShape};
use crate::{Color, Corners, Frame, Rect};

/// The most dashes a path is stroked with: about as many as a frame's worth of time allows.
const MAX_DASHES: f32 = 100_000.0;

/// How far from the origin, in physical pixels, a path is drawn: beyond, the rasterizer's fixed
/// point overflows, drawing nothing on some processors and something on others.
const MAX_COORDINATE: f32 = 8_000_000.0;

/// How overlapping subpaths determine what is inside a filled [`Path`].
///
/// # Examples
///
/// ```
/// # use cpui_render::{Color, FillRule, Path};
/// # cpui_render::doctest::frame(|frame| {
/// let mut path = Path::new();
/// path.move_to(10.0, 10.0)
///     .line_to(90.0, 10.0)
///     .line_to(90.0, 70.0)
///     .line_to(10.0, 70.0)
///     .close()
///     .move_to(30.0, 25.0)
///     .line_to(70.0, 25.0)
///     .line_to(70.0, 55.0)
///     .line_to(30.0, 55.0)
///     .close();
/// let clip = frame.bounds();
/// frame.fill_path(&path, FillRule::EvenOdd, Color::hex(0x2563eb), clip);
/// # });
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FillRule {
    /// Non-zero winding rule: a point is inside if its net winding count is non-zero.
    #[default]
    NonZero,
    /// Even-odd rule: a point is inside if a ray from it crosses an odd number of edges.
    EvenOdd,
}

impl FillRule {
    pub(crate) fn to_zeno(self) -> zeno::Fill {
        match self {
            FillRule::NonZero => zeno::Fill::NonZero,
            FillRule::EvenOdd => zeno::Fill::EvenOdd,
        }
    }
}

/// The shape drawn at the open ends of a stroked [`Path`].
///
/// A subpath of no length has only its two ends: with round caps it draws as a dot, with square
/// ones as a square, and with butt ones not at all.
///
/// # Examples
///
/// ```
/// # use cpui_render::{LineCap, StrokeStyle};
/// let style = StrokeStyle::new(3.0).cap(LineCap::Round);
/// assert_eq!(style.width(), 3.0);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LineCap {
    /// Flat end flush with the endpoint.
    #[default]
    Butt,
    /// Semicircle extending half the stroke width past the endpoint.
    Round,
    /// Square extending half the stroke width past the endpoint.
    Square,
}

impl LineCap {
    pub(crate) fn to_zeno(self) -> zeno::Cap {
        match self {
            LineCap::Butt => zeno::Cap::Butt,
            LineCap::Round => zeno::Cap::Round,
            LineCap::Square => zeno::Cap::Square,
        }
    }
}

/// The shape drawn where two segments meet in a stroked [`Path`].
///
/// # Examples
///
/// ```
/// # use cpui_render::{LineJoin, StrokeStyle};
/// let style = StrokeStyle::new(2.0).join(LineJoin::Round);
/// assert_eq!(style.width(), 2.0);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum LineJoin {
    /// Sharp corner extended until the outer edges meet, or beveled beyond the miter limit.
    #[default]
    Miter,
    /// Circular arc joining the outer edges.
    Round,
    /// Flat chamfer connecting the outer edges directly.
    Bevel,
}

impl LineJoin {
    pub(crate) fn to_zeno(self) -> zeno::Join {
        match self {
            LineJoin::Miter => zeno::Join::Miter,
            LineJoin::Round => zeno::Join::Round,
            LineJoin::Bevel => zeno::Join::Bevel,
        }
    }
}

/// Parameters for stroking a [`Path`]: width, caps, joins, miter limit and dash pattern.
///
/// Lengths are in logical pixels.
///
/// # Examples
///
/// ```
/// # use cpui_render::{Color, LineCap, LineJoin, Path, StrokeStyle};
/// # cpui_render::doctest::frame(|frame| {
/// let mut path = Path::new();
/// path.move_to(10.0, 20.0).line_to(90.0, 20.0).line_to(90.0, 60.0);
/// let dashes = [8.0, 4.0];
/// let style = StrokeStyle::new(2.0)
///     .cap(LineCap::Round)
///     .join(LineJoin::Round)
///     .dash(&dashes, 0.0);
/// let clip = frame.bounds();
/// frame.stroke_path(&path, style, Color::hex(0x18181b), clip);
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrokeStyle<'a> {
    width: f32,
    cap: LineCap,
    join: LineJoin,
    miter_limit: f32,
    dashes: &'a [f32],
    dash_offset: f32,
}

impl Default for StrokeStyle<'static> {
    fn default() -> Self {
        Self::new(1.0)
    }
}

impl<'a> StrokeStyle<'a> {
    /// A solid stroke of `width` logical pixels with butt caps and miter joins.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::StrokeStyle;
    /// let style = StrokeStyle::new(2.5);
    /// assert_eq!(style.width(), 2.5);
    /// ```
    #[must_use]
    pub const fn new(width: f32) -> StrokeStyle<'static> {
        StrokeStyle {
            width,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            miter_limit: 4.0,
            dashes: &[],
            dash_offset: 0.0,
        }
    }

    /// Sets the end cap for open subpaths.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{LineCap, StrokeStyle};
    /// let style = StrokeStyle::new(2.0).cap(LineCap::Round);
    /// assert_eq!(style.width(), 2.0);
    /// ```
    #[must_use]
    pub const fn cap(mut self, cap: LineCap) -> Self {
        self.cap = cap;
        self
    }

    /// Sets the join between connected segments.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{LineJoin, StrokeStyle};
    /// let style = StrokeStyle::new(2.0).join(LineJoin::Bevel);
    /// assert_eq!(style.width(), 2.0);
    /// ```
    #[must_use]
    pub const fn join(mut self, join: LineJoin) -> Self {
        self.join = join;
        self
    }

    /// Sets the maximum ratio of miter length to half stroke width before falling back to a bevel.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{LineJoin, StrokeStyle};
    /// let style = StrokeStyle::new(2.0).join(LineJoin::Miter).miter_limit(6.0);
    /// assert_eq!(style.width(), 2.0);
    /// ```
    #[must_use]
    pub const fn miter_limit(mut self, limit: f32) -> Self {
        self.miter_limit = limit;
        self
    }

    /// Sets a repeating dash pattern (alternating drawn and gap lengths, in logical pixels)
    /// starting at `offset` along each subpath.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::StrokeStyle;
    /// let dashes = [6.0, 3.0];
    /// let style = StrokeStyle::new(1.5).dash(&dashes, 1.0);
    /// assert_eq!(style.width(), 1.5);
    /// ```
    #[must_use]
    pub const fn dash<'b>(self, dashes: &'b [f32], offset: f32) -> StrokeStyle<'b> {
        StrokeStyle {
            width: self.width,
            cap: self.cap,
            join: self.join,
            miter_limit: self.miter_limit,
            dashes,
            dash_offset: offset,
        }
    }

    /// Returns the stroke width in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::StrokeStyle;
    /// assert_eq!(StrokeStyle::new(3.0).width(), 3.0);
    /// ```
    pub const fn width(&self) -> f32 {
        self.width
    }

    /// The stroke of `points` in physical pixels, dashes scaled into `scaled_dashes`.
    pub(crate) fn to_zeno<'b>(
        self,
        scale: f32,
        scaled_dashes: &'b mut Vec<f32>,
        points: &[Point],
    ) -> zeno::Stroke<'b> {
        let mut stroke = zeno::Stroke::new(self.width * scale);
        stroke.scale(false);
        stroke.cap(self.cap.to_zeno());
        stroke.join(self.join.to_zeno());
        stroke.miter_limit(self.miter_limit);
        // Dashing walks the whole path however little of it shows: too many dashes stroke solid.
        let period: f32 = self.dashes.iter().sum();
        let length =
            || -> f32 { points.windows(2).map(|p| (p[1].x - p[0].x).hypot(p[1].y - p[0].y)).sum() };
        if !self.dashes.is_empty() && length() / period <= MAX_DASHES {
            scaled_dashes.clear();
            scaled_dashes.extend(self.dashes.iter().map(|&d| d * scale));
            stroke.dash(scaled_dashes.as_slice(), self.dash_offset * scale);
        }
        stroke
    }
}

/// A 2D vector path in logical pixels: subpaths of lines, Bézier curves and circular arcs.
///
/// [`Path::clear`] keeps its buffers, so a path kept across frames is rebuilt without allocating.
/// A path reaching more than 8,000,000 physical pixels from the origin is not drawn.
///
/// # Examples
///
/// ```
/// # use cpui_render::{Color, FillRule, Path};
/// # cpui_render::doctest::frame(|frame| {
/// let mut path = Path::new();
/// path.move_to(20.0, 60.0)
///     .quad_to(60.0, 10.0, 100.0, 60.0)
///     .close();
/// let clip = frame.bounds();
/// frame.fill_path(&path, FillRule::NonZero, Color::hex(0x2563eb), clip);
/// # });
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Path {
    verbs: Vec<Verb>,
    points: Vec<Point>,
    /// A subpath is open: segments continue it instead of starting one.
    open: bool,
}

impl Path {
    /// An empty path.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Path;
    /// assert!(Path::new().is_empty());
    /// ```
    #[must_use]
    pub const fn new() -> Path {
        Path {
            verbs: Vec::new(),
            points: Vec::new(),
            open: false,
        }
    }

    /// Empties the path, keeping its buffers.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Path;
    /// let mut path = Path::new();
    /// path.move_to(0.0, 0.0).line_to(10.0, 10.0);
    /// path.clear();
    /// assert!(path.is_empty());
    /// ```
    pub fn clear(&mut self) {
        self.verbs.clear();
        self.points.clear();
        self.open = false;
    }

    /// Whether nothing was added since it was made or cleared.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Path;
    /// let mut path = Path::new();
    /// path.move_to(1.0, 2.0);
    /// assert!(!path.is_empty());
    /// ```
    pub fn is_empty(&self) -> bool {
        self.verbs.is_empty()
    }

    /// Starts a subpath at `(x, y)`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Path;
    /// let mut path = Path::new();
    /// path.move_to(10.0, 20.0).line_to(40.0, 20.0);
    /// ```
    pub fn move_to(&mut self, x: f32, y: f32) -> &mut Self {
        self.verbs.push(Verb::MoveTo);
        self.points.push(Point::new(x, y));
        self.open = true;
        self
    }

    /// Adds a line to `(x, y)`, or starts a subpath there when none is open.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Path;
    /// let mut path = Path::new();
    /// path.move_to(0.0, 0.0).line_to(20.0, 10.0);
    /// ```
    pub fn line_to(&mut self, x: f32, y: f32) -> &mut Self {
        if !self.open {
            return self.move_to(x, y);
        }
        self.verbs.push(Verb::LineTo);
        self.points.push(Point::new(x, y));
        self
    }

    /// Adds a quadratic Bézier curve through control point `(cx, cy)` to `(x, y)`. With no
    /// subpath open, one starts at the control point.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Path;
    /// let mut path = Path::new();
    /// path.move_to(0.0, 20.0).quad_to(20.0, 0.0, 40.0, 20.0);
    /// ```
    pub fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) -> &mut Self {
        if !self.open {
            self.move_to(cx, cy);
        }
        self.verbs.push(Verb::QuadTo);
        self.points.extend([Point::new(cx, cy), Point::new(x, y)]);
        self
    }

    /// Adds a cubic Bézier curve through control points `(c1x, c1y)` and `(c2x, c2y)` to
    /// `(x, y)`. With no subpath open, one starts at the first control point.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Path;
    /// let mut path = Path::new();
    /// path.move_to(0.0, 20.0)
    ///     .cubic_to(10.0, 0.0, 30.0, 40.0, 40.0, 20.0);
    /// ```
    pub fn cubic_to(
        &mut self,
        c1x: f32,
        c1y: f32,
        c2x: f32,
        c2y: f32,
        x: f32,
        y: f32,
    ) -> &mut Self {
        if !self.open {
            self.move_to(c1x, c1y);
        }
        self.verbs.push(Verb::CurveTo);
        let (c1, c2) = (Point::new(c1x, c1y), Point::new(c2x, c2y));
        self.points.extend([c1, c2, Point::new(x, y)]);
        self
    }

    /// Adds a circular arc around `center` from angle `from` to `to`, in radians: 0 points right
    /// and, as y points down, a growing angle turns clockwise. A line joins it to an open
    /// subpath; otherwise a subpath starts where it does.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::f32::consts::PI;
    /// # use cpui_render::Path;
    /// let mut path = Path::new();
    /// path.arc((30.0, 30.0), 16.0, -PI, 0.0);
    /// ```
    pub fn arc(&mut self, center: (f32, f32), radius: f32, from: f32, to: f32) -> &mut Self {
        let len = self.verbs.len();
        push_arc(
            &mut self.verbs,
            &mut self.points,
            center,
            radius,
            from,
            to,
            self.open,
            false,
        );
        self.open |= self.verbs.len() > len;
        self
    }

    /// Closes the open subpath with a line back to its start.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Path;
    /// let mut path = Path::new();
    /// path.move_to(0.0, 0.0).line_to(20.0, 0.0).line_to(10.0, 20.0).close();
    /// ```
    pub fn close(&mut self) -> &mut Self {
        if self.open {
            self.verbs.push(Verb::Close);
            self.open = false;
        }
        self
    }

    /// Adds the outline of `rect` rounded by `radius`, one or per corner, as a closed subpath.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::Path;
    /// # use cpui_render::Rect;
    /// // A tab: only the top corners rounded.
    /// let mut tab = Path::new();
    /// tab.rounded_rect(Rect::new(0.0, 0.0, 80.0, 30.0), [6.0, 6.0, 0.0, 0.0]);
    /// ```
    pub fn rounded_rect(&mut self, rect: Rect, radius: impl Into<Corners>) -> &mut Self {
        push_rounded_rect(rect, radius.into(), &mut self.verbs, &mut self.points);
        self.open = false;
        self
    }

    pub(crate) fn data(&self) -> (&[Point], &[Verb]) {
        (&self.points, &self.verbs)
    }
}

/// How a path is painted.
#[derive(Clone, Copy)]
pub(crate) enum Paint<'a> {
    Fill(FillRule),
    Stroke(StrokeStyle<'a>),
}

impl Paint<'_> {
    /// The style of `points` in physical pixels, dashes scaled into `dashes`.
    pub(crate) fn to_zeno<'b>(
        self,
        scale: f32,
        dashes: &'b mut Vec<f32>,
        points: &[Point],
    ) -> zeno::Style<'b> {
        match self {
            Paint::Fill(rule) => zeno::Style::Fill(rule.to_zeno()),
            Paint::Stroke(style) => zeno::Style::Stroke(style.to_zeno(scale, dashes, points)),
        }
    }
}

/// Appends the geometry of `path`.
fn copy(path: &Path) -> impl FnOnce(&mut Vec<Verb>, &mut Vec<Point>) + '_ {
    |verbs, points| {
        verbs.extend_from_slice(&path.verbs);
        points.extend_from_slice(&path.points);
    }
}

/// Paths copied as a canvas paints them, drawn when its frame is. For the canvases of `cpui`.
#[doc(hidden)]
#[derive(Default)]
pub struct PathList {
    verbs: Vec<Verb>,
    points: Vec<Point>,
    dashes: Vec<f32>,
    stops: Vec<ColorStop>,
    ops: Vec<PathOp>,
}

/// What a recorded path is painted with.
#[derive(Clone, Copy)]
enum Tone {
    Solid(Color),
    /// The stops in `PathList::stops` from `.2.0` to `.2.1`, laid out over an area.
    Gradient(GradientShape, Rect, (u32, u32)),
}

struct PathOp {
    /// Where its verbs, points and dashes end.
    ends: (u32, u32, u32),
    /// Without its dashes.
    paint: Paint<'static>,
    tone: Tone,
}

impl PathList {
    /// Forgets the paths, keeping the buffers.
    pub fn clear(&mut self) {
        self.verbs.clear();
        self.points.clear();
        self.dashes.clear();
        self.stops.clear();
        self.ops.clear();
    }

    /// Copies `path` filled with `rule`: returns its index and a hash of what it draws.
    pub fn fill(&mut self, path: &Path, rule: FillRule, color: Color) -> (u32, u64) {
        self.push(copy(path), Paint::Fill(rule), &[], Tone::Solid(color))
    }

    /// Adds `rect` rounded by `radius`, filled with `color`: returns its index and a hash of what
    /// it draws.
    pub fn fill_rounded(&mut self, rect: Rect, radius: Corners, color: Color) -> (u32, u64) {
        let outline = |v: &mut Vec<Verb>, p: &mut Vec<Point>| push_rounded_rect(rect, radius, v, p);
        self.push(
            outline,
            Paint::Fill(FillRule::NonZero),
            &[],
            Tone::Solid(color),
        )
    }

    /// Copies `path` filled with `rule` and a gradient of `stops` over `area` as `shape`: returns
    /// its index and a hash of what it draws.
    pub fn fill_gradient(
        &mut self,
        path: &Path,
        rule: FillRule,
        gradient: (GradientShape, &[ColorStop]),
        area: Rect,
    ) -> (u32, u64) {
        let tone = self.gradient(gradient, area);
        self.push(copy(path), Paint::Fill(rule), &[], tone)
    }

    /// Adds `rect` rounded by `radius`, filled with a gradient of `stops` over it as `shape`:
    /// returns its index and a hash of what it draws.
    pub fn fill_rounded_gradient(
        &mut self,
        rect: Rect,
        radius: Corners,
        gradient: (GradientShape, &[ColorStop]),
    ) -> (u32, u64) {
        let tone = self.gradient(gradient, rect);
        let outline = |v: &mut Vec<Verb>, p: &mut Vec<Point>| push_rounded_rect(rect, radius, v, p);
        self.push(outline, Paint::Fill(FillRule::NonZero), &[], tone)
    }

    /// Copies `path` stroked with `style`: returns its index and a hash of what it draws.
    pub fn stroke(&mut self, path: &Path, style: StrokeStyle<'_>, color: Color) -> (u32, u64) {
        let paint = Paint::Stroke(StrokeStyle {
            dashes: &[],
            ..style
        });
        self.push(copy(path), paint, style.dashes, Tone::Solid(color))
    }

    /// Keeps `stops` for a gradient over `area`.
    fn gradient(&mut self, (shape, stops): (GradientShape, &[ColorStop]), area: Rect) -> Tone {
        let start = self.stops.len() as u32;
        self.stops.extend_from_slice(stops);
        Tone::Gradient(shape, area, (start, self.stops.len() as u32))
    }

    /// Appends the geometry `outline` writes, painted with `paint`, `dashes` and `tone`.
    fn push(
        &mut self,
        outline: impl FnOnce(&mut Vec<Verb>, &mut Vec<Point>),
        paint: Paint<'static>,
        dashes: &[f32],
        tone: Tone,
    ) -> (u32, u64) {
        let (verbs, points) = (self.verbs.len(), self.points.len());
        outline(&mut self.verbs, &mut self.points);
        let mut h = FxHasher::default();
        self.verbs[verbs..].iter().for_each(|&v| (v as u8).hash(&mut h));
        let floats = self.points[points..].iter().flat_map(|p| [p.x, p.y]);
        let floats = floats.chain(dashes.iter().copied());
        let rgba = |c: Color| [c.r, c.g, c.b, c.a];
        let (color, gradient) = match tone {
            Tone::Solid(color) => (rgba(color), None),
            Tone::Gradient(shape, area, (from, to)) => {
                let stops = &self.stops[from as usize..to as usize];
                let stops = stops.iter().flat_map(move |s| [s.at].into_iter().chain(rgba(s.color)));
                let shape = match shape {
                    GradientShape::Linear(angle) => [1.0, angle],
                    GradientShape::Radial => [2.0, 0.0],
                };
                let area = [area.x, area.y, area.w, area.h];
                ([0.0; 4], Some(shape.into_iter().chain(area).chain(stops)))
            }
        };
        floats
            .chain(color)
            .chain(gradient.into_iter().flatten())
            .for_each(|f| f.to_bits().hash(&mut h));
        match paint {
            Paint::Fill(rule) => rule.hash(&mut h),
            Paint::Stroke(s) => {
                (s.cap, s.join).hash(&mut h);
                [s.width, s.miter_limit, s.dash_offset].map(f32::to_bits).hash(&mut h);
            }
        }
        self.dashes.extend_from_slice(dashes);
        let ends = (self.verbs.len(), self.points.len(), self.dashes.len());
        let ends = (ends.0 as u32, ends.1 as u32, ends.2 as u32);
        self.ops.push(PathOp { ends, paint, tone });
        (self.ops.len() as u32 - 1, h.finish())
    }

    /// Draws path `index` moved by `offset` logical pixels.
    pub fn draw(&self, index: u32, frame: &mut Frame<'_>, offset: (f32, f32), clip: Rect) {
        let index = index as usize;
        let start = index.checked_sub(1).map_or((0, 0, 0), |i| self.ops[i].ends);
        let PathOp { ends, paint, tone } = self.ops[index];
        let range = |a: u32, b: u32| a as usize..b as usize;
        let data = (
            &self.points[range(start.1, ends.1)],
            &self.verbs[range(start.0, ends.0)],
        );
        let paint = match paint {
            Paint::Stroke(style) => {
                Paint::Stroke(style.dash(&self.dashes[range(start.2, ends.2)], style.dash_offset))
            }
            fill => fill,
        };
        match tone {
            Tone::Solid(color) => frame.draw_path(data, offset, paint, color, clip),
            Tone::Gradient(shape, area, (from, to)) => {
                let stops = &self.stops[from as usize..to as usize];
                frame.draw_path_gradient(data, offset, paint, (shape, stops, area), clip)
            }
        }
    }
}

/// Reusable `zeno` buffers owned by the renderer so vector rasterization stays allocation-free.
#[derive(Default)]
pub(crate) struct VectorScratch {
    pub(crate) zeno: zeno::Scratch,
    pub(crate) mask: Vec<u8>,
    /// One shape of several, before it joins `mask`.
    piece: Vec<u8>,
    pub(crate) verbs: Vec<Verb>,
    pub(crate) points: Vec<Point>,
    pub(crate) dashes: Vec<f32>,
}

/// Appends a circular arc approximated with at most 4 cubic Bézier segments (max 90° each).
///
/// When `connect` is true, connects with `LineTo` from the current point; otherwise starts a new
/// subpath with `MoveTo`. When `close_full` is true and the arc covers a full turn, closes the
/// loop so stroked circles have no cap seam.
#[allow(clippy::too_many_arguments)]
fn push_arc(
    verbs: &mut Vec<Verb>,
    points: &mut Vec<Point>,
    (cx, cy): (f32, f32),
    radius: f32,
    from: f32,
    to: f32,
    connect: bool,
    close_full: bool,
) {
    if !radius.is_finite() || radius < 0.0 || !from.is_finite() || !to.is_finite() {
        return;
    }
    if radius == 0.0 {
        let p = Point::new(cx, cy);
        if connect {
            verbs.push(Verb::LineTo);
            points.push(p);
        } else {
            verbs.push(Verb::MoveTo);
            points.push(p);
            verbs.push(Verb::LineTo);
            points.push(p);
        }
        return;
    }
    let mut span = to - from;
    let from = from.rem_euclid(TAU) % TAU;
    let full = span.abs() >= TAU - 1e-4;
    if full {
        span = if span >= 0.0 { TAU } else { -TAU };
    }
    let (s0, c0) = from.sin_cos();
    let start = Point::new(cx + radius * c0, cy + radius * s0);
    if connect {
        verbs.push(Verb::LineTo);
    } else {
        verbs.push(Verb::MoveTo);
    }
    points.push(start);

    if span == 0.0 {
        if !connect {
            verbs.push(Verb::LineTo);
            points.push(start);
        }
        return;
    }

    let segments = (span.abs() / FRAC_PI_2 - 1e-4).ceil().max(1.0) as usize;
    let step = span / segments as f32;
    let k = (4.0 / 3.0) * (step / 4.0).tan();

    let (mut sin0, mut cos0) = (s0, c0);
    let mut p0 = start;
    for i in 0..segments {
        let last = i + 1 == segments;
        let a1 = from + (i + 1) as f32 * step;
        let (sin1, cos1) = if full && last { (s0, c0) } else { a1.sin_cos() };
        let p3 = if full && last {
            start
        } else {
            Point::new(cx + radius * cos1, cy + radius * sin1)
        };
        let cp1 = Point::new(p0.x - k * radius * sin0, p0.y + k * radius * cos0);
        let cp2 = Point::new(p3.x + k * radius * sin1, p3.y - k * radius * cos1);
        verbs.push(Verb::CurveTo);
        points.push(cp1);
        points.push(cp2);
        points.push(p3);
        (sin0, cos0, p0) = (sin1, cos1, p3);
    }
    if full && close_full {
        verbs.push(Verb::Close);
    }
}

/// Strokes reaching no further than this from where they start, in physical pixels, are dots.
const DOT: f32 = 0.05;

fn near(a: Point, b: Point, reach: f32) -> bool {
    (a.x - b.x).abs() <= reach && (a.y - b.y).abs() <= reach
}

/// Appends a subpath of no length at `at`, closed, which strokes as its caps: a dot with round
/// ones, a square with square ones and nothing with butt ones, as SVG draws one. The rasterizer
/// drops segments shorter than a hundredth of a pixel, and the caps of a subpath made of them.
fn push_dot(verbs: &mut Vec<Verb>, points: &mut Vec<Point>, at: Point) {
    verbs.extend([Verb::MoveTo, Verb::Close]);
    points.push(at);
}

/// The point of `shape` if it is no more than `reach` across.
fn dot(shape: Stroke, reach: f32) -> Option<Point> {
    match shape {
        Stroke::Line(x0, y0, x1, y1) => {
            let from = Point::new(x0, y0);
            near(from, Point::new(x1, y1), reach).then_some(from)
        }
        Stroke::Circle(cx, cy, r) => (0.0..=reach).contains(&r).then_some(Point::new(cx, cy)),
        Stroke::Arc(cx, cy, r, from, to) => {
            let small = (0.0..=reach).contains(&r) || r * (to - from) <= reach;
            let (sin, cos) = from.sin_cos();
            (to >= from && r >= 0.0 && small).then_some(Point::new(cx + r * cos, cy + r * sin))
        }
    }
}

/// Converts a [`Stroke`] primitive (of an icon, a checkmark, an outline) into `zeno`
/// verbs/points, drawn at `scale`.
fn write_stroke(shape: Stroke, scale: f32, verbs: &mut Vec<Verb>, points: &mut Vec<Point>) {
    verbs.clear();
    points.clear();
    if let Some(at) = dot(shape, DOT / scale) {
        push_dot(verbs, points, at);
        return;
    }
    match shape {
        Stroke::Line(x0, y0, x1, y1) => {
            verbs.push(Verb::MoveTo);
            points.push(Point::new(x0, y0));
            verbs.push(Verb::LineTo);
            points.push(Point::new(x1, y1));
        }
        Stroke::Circle(cx, cy, r) => {
            push_arc(verbs, points, (cx, cy), r, 0.0, TAU, false, true);
        }
        Stroke::Arc(cx, cy, r, from, to) => {
            if to >= from {
                push_arc(verbs, points, (cx, cy), r, from, to, false, true);
            }
        }
    }
}

/// The subpaths of a path, each with its points.
fn subpaths<'a>(
    mut points: &'a [Point],
    mut verbs: &'a [Verb],
) -> impl Iterator<Item = (&'a [Point], &'a [Verb])> {
    std::iter::from_fn(move || {
        let next = verbs.iter().skip(1).position(|&v| matches!(v, Verb::MoveTo));
        let (own, rest) = verbs.split_at(next.map_or(verbs.len(), |n| n + 1));
        let count: usize = own
            .iter()
            .map(|v| match v {
                Verb::MoveTo | Verb::LineTo => 1,
                Verb::QuadTo => 2,
                Verb::CurveTo => 3,
                Verb::Close => 0,
            })
            .sum();
        let (at, after) = points.split_at(count.min(points.len()));
        (verbs, points) = (rest, after);
        (!own.is_empty()).then_some((at, own))
    })
}

/// Whether a subpath draws something no more than `reach` across.
fn is_dot((points, verbs): (&[Point], &[Verb]), reach: f32) -> bool {
    let small = |&start: &Point| points.iter().all(|&p| near(p, start, reach));
    verbs.len() > 1 && points.first().is_some_and(small)
}

/// If a subpath of `path`, stroked at `scale`, is a dot, writes the path with its dots as
/// [`push_dot`] does into `verbs` and `points` and returns `true`.
pub(crate) fn with_dots(
    (points_in, verbs_in): (&[Point], &[Verb]),
    scale: f32,
    verbs: &mut Vec<Verb>,
    points: &mut Vec<Point>,
) -> bool {
    let reach = DOT / scale;
    if !subpaths(points_in, verbs_in).any(|sub| is_dot(sub, reach)) {
        return false;
    }
    verbs.clear();
    points.clear();
    for sub in subpaths(points_in, verbs_in) {
        if is_dot(sub, reach) {
            push_dot(verbs, points, sub.0[0]);
        } else {
            points.extend_from_slice(sub.0);
            verbs.extend_from_slice(sub.1);
        }
    }
    true
}

/// Appends the outline of `rect` rounded by `radius`, each capped at half the short side, as one
/// closed subpath, starting where the top left corner ends.
pub(crate) fn push_rounded_rect(
    rect: Rect,
    radius: Corners,
    verbs: &mut Vec<Verb>,
    points: &mut Vec<Point>,
) {
    let limit = (rect.w.min(rect.h) / 2.0).max(0.0);
    let [tl, tr, br, bl] = radius.to_array().map(|r| r.clamp(0.0, limit));
    let (x0, y0, x1, y1) = (rect.x, rect.y, rect.right(), rect.bottom());
    let quarter = std::f32::consts::FRAC_PI_2;
    verbs.push(Verb::MoveTo);
    points.push(Point::new(x0 + tl, y0));
    for (r, (cx, cy), from, (x, y)) in [
        (tr, (x1 - tr, y0 + tr), -quarter, (x1 - tr, y0)),
        (br, (x1 - br, y1 - br), 0.0, (x1, y1 - br)),
        (bl, (x0 + bl, y1 - bl), quarter, (x0 + bl, y1)),
        (tl, (x0 + tl, y0 + tl), 2.0 * quarter, (x0, y0 + tl)),
    ] {
        verbs.push(Verb::LineTo);
        points.push(Point::new(x, y));
        if r > 0.0 {
            push_arc(
                verbs,
                points,
                (cx, cy),
                r,
                from,
                from + quarter,
                true,
                false,
            );
        }
    }
    verbs.push(Verb::Close);
}

/// Returns the rounded-cap/join `zeno::Stroke` used by [`Frame::stroke`](crate::Frame::stroke).
pub(crate) fn round_stroke(width: f32, scale: f32) -> zeno::Stroke<'static> {
    let mut stroke = zeno::Stroke::new(width * scale);
    stroke.scale(false);
    stroke.cap(zeno::Cap::Round);
    stroke.join(zeno::Join::Round);
    stroke
}

/// Computes the exact clipped physical bounds of `path` under `style` and `transform`.
pub(crate) fn raster_bounds(
    path: (&[Point], &[Verb]),
    style: zeno::Style<'_>,
    transform: Transform,
    scratch: &mut zeno::Scratch,
) -> Option<IRect> {
    if path.1.is_empty() {
        return None;
    }
    let b = scratch.bounds(path, style, Some(transform));
    // Also false for NaN and infinities.
    let near = [b.min.x, b.min.y, b.max.x, b.max.y].iter().all(|v| v.abs() <= MAX_COORDINATE);
    if !near {
        return None;
    }
    let area = IRect {
        x0: pixel(b.min.x.floor()),
        y0: pixel(b.min.y.floor()),
        x1: pixel(b.max.x.ceil()),
        y1: pixel(b.max.y.ceil()),
    };
    (!area.is_empty()).then_some(area)
}

/// Rasterizes `path` into `scratch.mask` for the visible area `area` (moved by `shift` whole
/// physical pixels) and composites it onto `canvas`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn rasterize_to_canvas(
    canvas: &mut Canvas<'_>,
    path: (&[Point], &[Verb]),
    style: zeno::Style<'_>,
    transform: Transform,
    shift: (i32, i32),
    ink: Ink<'_>,
    area: IRect,
    zeno: &mut zeno::Scratch,
    mask: &mut Vec<u8>,
) {
    let (w, h) = (area.width(), area.height());
    let len = w * h;
    if len == 0 {
        return;
    }
    if mask.len() < len {
        mask.resize(len, 0);
    }
    mask[..len].fill(0);
    zeno::Mask::with_scratch(path, zeno)
        .style(style)
        .transform(Some(transform))
        .origin(Origin::TopLeft)
        .size(w as u32, h as u32)
        .offset(Vector::new(
            (shift.0 - area.x0) as f32,
            (shift.1 - area.y0) as f32,
        ))
        .render_into(&mut mask[..len], Some(w));
    match ink {
        Ink::Color(color) => canvas.coverage(area, &mask[..len], color, area),
        Ink::Shade(shade) => canvas.shade_coverage(area, &mask[..len], shade, area),
    }
}

/// Rasterizes `shapes` one at a time into `mask`, which is clear and covers `area`, keeping the
/// larger coverage where they meet. Rasterized as one path, the partly covered pixels of
/// overlapping ends add up, and the joints of an icon or an outline come out as blots.
fn stroke_coverage(
    shapes: &[Stroke],
    width: f32,
    scale: f32,
    area: IRect,
    mask: &mut [u8],
    scratch: &mut VectorScratch,
) {
    let transform = Transform::new(scale, 0.0, 0.0, scale, 0.0, 0.0);
    let style = zeno::Style::Stroke(round_stroke(width, scale));
    let VectorScratch {
        zeno,
        piece,
        verbs,
        points,
        ..
    } = scratch;
    let mut first = true;
    for &shape in shapes {
        write_stroke(shape, scale, verbs, points);
        let path = (points.as_slice(), verbs.as_slice());
        let Some(own) = raster_bounds(path, style, transform, zeno) else {
            continue;
        };
        let own = own.intersect(area);
        if own.is_empty() {
            continue;
        }
        let (w, h) = (own.width(), own.height());
        let corner = (own.y0 - area.y0) as usize * area.width() + (own.x0 - area.x0) as usize;
        let mut one = zeno::Mask::with_scratch(path, zeno);
        one.style(style)
            .transform(Some(transform))
            .origin(Origin::TopLeft)
            .size(w as u32, h as u32)
            .offset(Vector::new(-own.x0 as f32, -own.y0 as f32));
        if std::mem::take(&mut first) {
            one.render_into(&mut mask[corner..], Some(area.width()));
            continue;
        }
        piece.clear();
        piece.resize(w * h, 0);
        one.render_into(piece, Some(w));
        for (row, from) in piece.chunks_exact(w).enumerate() {
            let at = corner + row * area.width();
            for (to, &covered) in mask[at..at + w].iter_mut().zip(from) {
                *to = (*to).max(covered);
            }
        }
    }
}

/// Rasterizes [`Stroke`] primitives into an owned coverage mask matching `area`, for `StrokeCache`.
pub(crate) fn rasterize_stroke_mask(
    shapes: &[Stroke],
    width: f32,
    scale: f32,
    area: IRect,
    scratch: &mut VectorScratch,
) -> Box<[u8]> {
    let mut data = vec![0u8; area.width() * area.height()];
    stroke_coverage(shapes, width, scale, area, &mut data, scratch);
    data.into_boxed_slice()
}

/// Draws [`Stroke`] primitives directly onto `canvas`, moved by `shift` whole physical pixels and
/// reusing `scratch`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_strokes_direct(
    canvas: &mut Canvas<'_>,
    shapes: &[Stroke],
    width: f32,
    scale: f32,
    shift: (i32, i32),
    color: u32,
    clip: IRect,
    scratch: &mut VectorScratch,
) {
    let Some(bounds) = stroke_area(shapes, width, scale) else {
        return;
    };
    let Some(v) = canvas.visible(bounds.translate(shift), clip) else {
        return;
    };
    let mut mask = std::mem::take(&mut scratch.mask);
    mask.clear();
    mask.resize(v.width() * v.height(), 0);
    let area = v.translate((-shift.0, -shift.1));
    stroke_coverage(shapes, width, scale, area, &mut mask, scratch);
    canvas.coverage(v, &mask, color, v);
    scratch.mask = mask;
}
