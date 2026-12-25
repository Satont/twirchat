//! Gradients of color glyphs: where a point falls on the color line, and the color there.

use skrifa::font::glyph::color::Extend;
use skrifa::raw::types::{Matrix, Point};

use super::paint::apply;

/// A color along the line: its position and premultiplied RGBA.
pub(super) type Stop = (f32, [f32; 4]);

/// A gradient, in the space of the font.
pub(super) enum Shape {
    Linear {
        from: Point<f32>,
        to: Point<f32>,
    },
    /// Between two circles.
    Radial {
        c0: Point<f32>,
        r0: f32,
        c1: Point<f32>,
        r1: f32,
    },
    /// Around a point, with angles in degrees clockwise as the paint graph gives them.
    Sweep {
        center: Point<f32>,
        start: f32,
        end: f32,
    },
}

/// A gradient ready to be read at pixels.
pub(super) struct Gradient {
    pub(super) shape: Shape,
    pub(super) stops: Vec<Stop>,
    pub(super) extend: Extend,
    /// From pixels to the space of the font.
    pub(super) inverse: Matrix<f32>,
}

impl Gradient {
    /// The color at the pixel centered on (`x`, `y`), premultiplied.
    pub(super) fn at(&self, x: f32, y: f32) -> [f32; 4] {
        let (x, y) = apply(self.inverse, x, y);
        match self.position(x, y) {
            Some(t) => self.color(self.wrap(t)),
            None => [0.0; 4],
        }
    }

    /// Where (`x`, `y`) falls on the color line; `None` where nothing is painted.
    fn position(&self, x: f32, y: f32) -> Option<f32> {
        match self.shape {
            Shape::Linear { from, to } => {
                let (dx, dy) = (to.x - from.x, to.y - from.y);
                let length = dx * dx + dy * dy;
                (length > 0.0).then(|| ((x - from.x) * dx + (y - from.y) * dy) / length)
            }
            Shape::Radial { c0, r0, c1, r1 } => {
                // The circle at t has center c0 + t (c1 - c0) and radius r0 + t (r1 - r0); the
                // point lies on it where this quadratic is zero. The largest t with a radius that
                // is not negative is the circle drawn last, the one on top.
                let (px, py) = (x - c0.x, y - c0.y);
                let (cx, cy, dr) = (c1.x - c0.x, c1.y - c0.y, r1 - r0);
                let a = cx * cx + cy * cy - dr * dr;
                let b = px * cx + py * cy + r0 * dr;
                let c = px * px + py * py - r0 * r0;
                let usable = |t: f32| r0 + t * dr >= 0.0;
                if a.abs() < 1e-6 {
                    let t = c / (2.0 * b);
                    return (b != 0.0 && usable(t)).then_some(t);
                }
                let discriminant = b * b - a * c;
                if discriminant < 0.0 {
                    return None;
                }
                let root = discriminant.sqrt();
                let (t0, t1) = ((b + root) / a, (b - root) / a);
                let (high, low) = (t0.max(t1), t0.min(t1));
                [high, low].into_iter().find(|&t| usable(t))
            }
            Shape::Sweep { center, start, end } => {
                if end == start {
                    return None;
                }
                // The paint graph counts clockwise on a screen; the font's y axis points up.
                let degrees = (y - center.y).atan2(x - center.x).to_degrees();
                let angle = (360.0 - degrees).rem_euclid(360.0);
                // The range can reach past a turn on either side.
                let inside = [angle, angle - 360.0, angle + 360.0]
                    .into_iter()
                    .find(|a| (start..=end).contains(a));
                Some((inside.unwrap_or(angle) - start) / (end - start))
            }
        }
    }

    /// Brings a position outside the color line back onto it.
    fn wrap(&self, t: f32) -> f32 {
        match self.extend {
            Extend::Repeat => t - t.floor(),
            Extend::Reflect => {
                let u = t.rem_euclid(2.0);
                if u > 1.0 { 2.0 - u } else { u }
            }
            _ => t.clamp(0.0, 1.0),
        }
    }

    /// The color at `t` on the line, by interpolating premultiplied colors.
    fn color(&self, t: f32) -> [f32; 4] {
        let stops = &self.stops;
        let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
            return [0.0; 4];
        };
        if t <= first.0 {
            return first.1;
        }
        for pair in stops.windows(2) {
            let ((t0, c0), (t1, c1)) = (pair[0], pair[1]);
            if t <= t1 {
                let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 1.0 };
                return std::array::from_fn(|i| c0[i] + (c1[i] - c0[i]) * f);
            }
        }
        last.1
    }
}
