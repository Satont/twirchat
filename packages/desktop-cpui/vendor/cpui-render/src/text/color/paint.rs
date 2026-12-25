//! Painting a `COLR` glyph: a paint graph of clips, gradients and layers, composited into one
//! image.

use skrifa::font::glyph::color::{Brush, ColorStop, CompositeMode, PaintSink};
use skrifa::raw::types::{BoundingBox, GlyphId, Matrix};
use skrifa::{DrawMemory, Font, PathSink, ScalerFont};
use zeno::{Fill, Style, Vector};

use super::blend::composite;
use super::gradient::{Gradient, Shape, Stop};
use crate::text::glyphs::mask;
use crate::text::system_outline::GlyphPath;

/// The color of layers painted in the text's own color. The image is shared by every text color.
const FOREGROUND: [f32; 4] = [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0];

/// Most layers open at once. Each is as large as the image.
const LAYERS: usize = 8;

/// A block of pixels: `top` is the height of its top edge above the baseline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Area {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) width: usize,
    pub(super) height: usize,
}

impl Area {
    fn right(self) -> i32 {
        self.left + self.width as i32
    }

    fn bottom(self) -> i32 {
        self.top - self.height as i32
    }

    fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    fn union(self, other: Area) -> Area {
        let (left, top) = (self.left.min(other.left), self.top.max(other.top));
        let (right, bottom) = (
            self.right().max(other.right()),
            self.bottom().min(other.bottom()),
        );
        Area {
            left,
            top,
            width: (right - left) as usize,
            height: (top - bottom) as usize,
        }
    }

    fn intersection(self, other: Area) -> Option<Area> {
        let (left, top) = (self.left.max(other.left), self.top.min(other.top));
        let (right, bottom) = (
            self.right().min(other.right()),
            self.bottom().max(other.bottom()),
        );
        (right > left && top > bottom).then(|| Area {
            left,
            top,
            width: (right - left) as usize,
            height: (top - bottom) as usize,
        })
    }
}

/// What a clip lets through: coverage from 0 to 255 over an area.
struct Clip {
    area: Area,
    cover: Vec<u8>,
}

impl Clip {
    fn empty() -> Clip {
        Clip {
            area: Area {
                left: 0,
                top: 0,
                width: 0,
                height: 0,
            },
            cover: Vec::new(),
        }
    }

    /// Rasterizes `path`, in pixels.
    fn of(path: &GlyphPath) -> Clip {
        let (cover, at) = mask(
            path,
            Style::Fill(Fill::NonZero),
            None,
            Vector::new(0.0, 0.0),
        );
        let area = Area {
            left: at.left,
            top: at.top,
            width: at.width as usize,
            height: at.height as usize,
        };
        Clip { area, cover }
    }

    /// What both this and `parent` let through.
    fn within(self, parent: &Clip) -> Clip {
        let Some(area) = self.area.intersection(parent.area) else {
            return Clip::empty();
        };
        let mut cover = Vec::with_capacity(area.width * area.height);
        for row in 0..area.height {
            let y = area.top - row as i32;
            let at = |clip: &Clip, x: i32| {
                let index =
                    (clip.area.top - y) as usize * clip.area.width + (x - clip.area.left) as usize;
                u16::from(clip.cover[index])
            };
            for column in 0..area.width {
                let x = area.left + column as i32;
                cover.push(((at(&self, x) * at(parent, x) + 127) / 255) as u8);
            }
        }
        Clip { area, cover }
    }
}

/// A layer of the image, premultiplied RGBA, and how it is put onto the one below when done.
struct Layer {
    mode: CompositeMode,
    pixels: Vec<[f32; 4]>,
}

/// Receives what a color glyph paints. The first pass, with no image, only finds how large it
/// is; the second paints it.
pub(super) struct Painter {
    scaler: ScalerFont,
    /// Straight RGBA of each palette entry.
    palette: Vec<[f32; 4]>,
    /// The current transformation, from font units to pixels, and those it was pushed over.
    transform: Matrix<f32>,
    saved: Vec<Matrix<f32>>,
    clips: Vec<Clip>,
    /// The size of the image; `None` in the first pass.
    image: Option<Area>,
    layers: Vec<Layer>,
    /// What the first pass found painted.
    pub(super) extent: Option<Area>,
    /// Size in pixels per em, which bounds what a font can ask for.
    size: f32,
    /// Whether every operation so far could be painted.
    pub(super) supported: bool,
}

impl Painter {
    /// A painter for `font` under `base`, which maps font units to pixels.
    pub(super) fn new(font: &Font, base: Matrix<f32>, size: f32, image: Option<Area>) -> Painter {
        let palette = font.palettes().get(0).map_or(Vec::new(), |palette| {
            palette
                .colors()
                .iter()
                .map(|c| [c.red, c.green, c.blue, c.alpha].map(|v| f32::from(v) / 255.0))
                .collect()
        });
        let layers = image
            .map(|area| Layer {
                mode: CompositeMode::SrcOver,
                pixels: vec![[0.0; 4]; area.width * area.height],
            })
            .into_iter()
            .collect();
        Painter {
            scaler: ScalerFont::force_unhinted(font.clone(), None),
            palette,
            transform: base,
            saved: Vec::new(),
            clips: Vec::new(),
            image,
            layers,
            extent: None,
            size,
            supported: true,
        }
    }

    /// The image painted, as premultiplied RGBA over its area.
    pub(super) fn finish(mut self) -> Option<(Area, Vec<[f32; 4]>)> {
        let area = self.image?;
        (self.layers.len() == 1).then(|| (area, self.layers.remove(0).pixels))
    }

    /// The outline of `glyph` under the current transformation.
    fn outline(&self, glyph: GlyphId) -> Option<GlyphPath> {
        let mut path = GlyphPath::default();
        let mut sink = Transformed {
            path: &mut path,
            transform: self.transform,
        };
        self.scaler.outline(glyph)?.draw(DrawMemory::Scratch, &mut sink).ok()?;
        Some(path)
    }

    /// Straight RGBA of palette entry `index`, its alpha scaled by `alpha`.
    fn color(&self, index: u16, alpha: f32) -> [f32; 4] {
        let mut color = self.palette.get(usize::from(index)).copied().unwrap_or(FOREGROUND);
        color[3] *= alpha.clamp(0.0, 1.0);
        color
    }

    /// Clips to `path`, in pixels, within the clip so far.
    fn clip_to(&mut self, path: &GlyphPath) {
        // A font that asks for something far larger than an em, or for no number at all, is not
        // given the memory.
        let limit = self.size * 2.0 + 64.0;
        let far = path.points.iter().any(|p| !(p.x.abs() <= limit && p.y.abs() <= limit));
        if far {
            self.supported = false;
        }
        let clip = if far { Clip::empty() } else { Clip::of(path) };
        let clip = match self.clips.last() {
            Some(parent) => clip.within(parent),
            None => clip,
        };
        self.clips.push(clip);
    }

    /// The colors of `stops` in premultiplied RGBA.
    fn stops(&self, stops: &[ColorStop]) -> Vec<Stop> {
        stops
            .iter()
            .map(|stop| {
                let [r, g, b, a] = self.color(stop.palette_index, stop.alpha);
                (stop.offset, [r * a, g * a, b * a, a])
            })
            .collect()
    }
}

/// How a fill takes the color of each pixel.
enum Source {
    Solid([f32; 4]),
    Gradient(Gradient),
}

impl PaintSink for Painter {
    fn push_transform(&mut self, t: Matrix<f32>) {
        let a = self.transform;
        self.saved.push(a);
        self.transform = Matrix {
            xx: a.xx * t.xx + a.xy * t.yx,
            yx: a.yx * t.xx + a.yy * t.yx,
            xy: a.xx * t.xy + a.xy * t.yy,
            yy: a.yx * t.xy + a.yy * t.yy,
            dx: a.xx * t.dx + a.xy * t.dy + a.dx,
            dy: a.yx * t.dx + a.yy * t.dy + a.dy,
        };
    }

    fn pop_transform(&mut self) {
        if let Some(before) = self.saved.pop() {
            self.transform = before;
        }
    }

    fn push_clip_glyph(&mut self, glyph: GlyphId) {
        match self.outline(glyph) {
            Some(path) => self.clip_to(&path),
            None => {
                self.supported = false;
                self.clips.push(Clip::empty());
            }
        }
    }

    fn push_clip_box(&mut self, b: BoundingBox<f32>) {
        let mut path = GlyphPath::default();
        let (x, y) = apply(self.transform, b.x_min, b.y_min);
        path.move_to(x, y);
        for (x, y) in [(b.x_max, b.y_min), (b.x_max, b.y_max), (b.x_min, b.y_max)] {
            let (x, y) = apply(self.transform, x, y);
            path.line_to(x, y);
        }
        path.close();
        self.clip_to(&path);
    }

    fn pop_clip(&mut self) {
        self.clips.pop();
    }

    fn fill(&mut self, brush: Brush<'_>) {
        let Some(clip) = self.clips.last() else {
            // Nothing bounds the fill.
            self.supported = false;
            return;
        };
        let area = clip.area;
        if area.is_empty() {
            return;
        }
        let Some(image) = self.image else {
            self.extent = Some(self.extent.map_or(area, |seen| seen.union(area)));
            return;
        };
        let t = self.transform;
        let determinant = t.xx * t.yy - t.xy * t.yx;
        if determinant.abs() < 1e-12 {
            return;
        }
        let inverse = Matrix {
            xx: t.yy / determinant,
            yx: -t.yx / determinant,
            xy: -t.xy / determinant,
            yy: t.xx / determinant,
            dx: (t.xy * t.dy - t.yy * t.dx) / determinant,
            dy: (t.yx * t.dx - t.xx * t.dy) / determinant,
        };
        let source = match brush {
            Brush::Solid {
                palette_index,
                alpha,
            } => {
                let [r, g, b, a] = self.color(palette_index, alpha);
                Source::Solid([r * a, g * a, b * a, a])
            }
            Brush::LinearGradient {
                p0,
                p1,
                color_stops,
                extend,
            } => Source::Gradient(Gradient {
                shape: Shape::Linear { from: p0, to: p1 },
                stops: self.stops(color_stops),
                extend,
                inverse,
            }),
            Brush::RadialGradient {
                c0,
                r0,
                c1,
                r1,
                color_stops,
                extend,
            } => Source::Gradient(Gradient {
                shape: Shape::Radial { c0, r0, c1, r1 },
                stops: self.stops(color_stops),
                extend,
                inverse,
            }),
            Brush::SweepGradient {
                c0,
                start_angle,
                end_angle,
                color_stops,
                extend,
            } => Source::Gradient(Gradient {
                shape: Shape::Sweep {
                    center: c0,
                    start: start_angle,
                    end: end_angle,
                },
                stops: self.stops(color_stops),
                extend,
                inverse,
            }),
        };
        let (Some(clip), Some(layer)) = (self.clips.last(), self.layers.last_mut()) else {
            return;
        };
        for row in 0..area.height {
            let y = (area.top - row as i32) as f32 - 0.5;
            let line = (image.top - area.top) as usize + row;
            for column in 0..area.width {
                let cover = clip.cover[row * area.width + column];
                if cover == 0 {
                    continue;
                }
                let x = (area.left + column as i32) as f32 + 0.5;
                let color = match &source {
                    Source::Solid(color) => *color,
                    Source::Gradient(gradient) => gradient.at(x, y),
                };
                let share = f32::from(cover) / 255.0;
                let at = line * image.width + (area.left - image.left) as usize + column;
                layer.pixels[at] = composite(
                    CompositeMode::SrcOver,
                    color.map(|v| v * share),
                    layer.pixels[at],
                );
            }
        }
    }

    fn push_layer(&mut self, mode: CompositeMode) {
        if matches!(mode, CompositeMode::Unknown) || self.layers.len() >= LAYERS {
            self.supported = false;
        }
        if let Some(image) = self.image
            && self.supported
        {
            self.layers.push(Layer {
                mode,
                pixels: vec![[0.0; 4]; image.width * image.height],
            });
        }
    }

    fn pop_layer(&mut self) {
        // The first layer is the image itself.
        if self.layers.len() < 2 {
            return;
        }
        if let Some(top) = self.layers.pop()
            && let Some(below) = self.layers.last_mut()
        {
            for (under, over) in below.pixels.iter_mut().zip(top.pixels) {
                *under = composite(top.mode, over, *under);
            }
        }
    }
}

/// Appends an outline to a path through a transformation.
struct Transformed<'a> {
    path: &'a mut GlyphPath,
    transform: Matrix<f32>,
}

impl Transformed<'_> {
    fn point(&self, x: f32, y: f32) -> (f32, f32) {
        apply(self.transform, x, y)
    }
}

/// The point (`x`, `y`) under `m`.
pub(super) fn apply(m: Matrix<f32>, x: f32, y: f32) -> (f32, f32) {
    (m.xx * x + m.xy * y + m.dx, m.yx * x + m.yy * y + m.dy)
}

impl PathSink for Transformed<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.path.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.point(x, y);
        self.path.line_to(x, y);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let ((cx, cy), (x, y)) = (self.point(cx, cy), self.point(x, y));
        self.path.quad_to(cx, cy, x, y);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let ((cx0, cy0), (cx1, cy1)) = (self.point(cx0, cy0), self.point(cx1, cy1));
        let (x, y) = self.point(x, y);
        self.path.curve_to(cx0, cy0, cx1, cy1, x, y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}
