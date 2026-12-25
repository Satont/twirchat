//! Linear and radial gradients.

use crate::color::{linear_to_srgb, srgb_to_linear};
use crate::{Color, Rect};

/// How the colors of a gradient are laid out over its box.
///
/// # Examples
///
/// ```
/// # use cpui_render::{Color, ColorStop, GradientShape, Rect};
/// # cpui_render::doctest::frame(|frame| {
/// // A spectrum, left to right.
/// let hue = |hex, at| ColorStop::new(Color::hex(hex), at);
/// let stops = [
///     hue(0xef4444, 0.0),
///     hue(0xeab308, 0.25),
///     hue(0x22c55e, 0.5),
///     hue(0x3b82f6, 0.75),
///     hue(0xa855f7, 1.0),
/// ];
/// let bar = Rect::new(10.0, 10.0, 200.0, 12.0);
/// frame.fill_gradient(bar, 6.0, GradientShape::Linear(90.0), &stops, frame.bounds());
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum GradientShape {
    /// Along a line through the center at an angle in degrees, clockwise from pointing up: 90
    /// runs left to right, 180 top to bottom. The line is long enough for the corners to get
    /// the first and last colors.
    Linear(f32),
    /// Outward from the center in an ellipse of the box's proportions, reaching the last color
    /// at the corners.
    Radial,
}

/// A color at a position along a gradient, from 0 at its start to 1 at its end.
///
/// Colors between stops blend with premultiplied alpha, so a transparent stop fades its neighbor
/// without turning gray. Before the first stop and after the last, a gradient keeps their colors;
/// a stop placed before the one ahead of it is moved up to it, which makes a hard edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorStop {
    /// The color.
    pub color: Color,
    /// Where, from 0 to 1.
    pub at: f32,
}

impl ColorStop {
    /// `color` at `at`, from 0 to 1.
    pub const fn new(color: Color, at: f32) -> ColorStop {
        ColorStop { color, at }
    }
}

/// Entries in a gradient's color table.
pub(crate) const RAMP: usize = 256;

/// A color in a gradient's table: alpha, red, green and blue in 8.8 fixed point, so that dithering
/// can spread the levels between whole ones over neighboring pixels.
pub(crate) type Fine = [u16; 4];

/// Fills `ramp` with the colors of `stops` at evenly spaced positions from 0 to 1, each passed
/// through `ink` (the frame's opacity). Without stops, the gradient is transparent.
///
/// Colors are interpolated in premultiplied linear sRGB so complementary hues stay luminous
/// instead of dipping through dark gray, and transparent stops fade without darkening edges.
pub(crate) fn ramp(stops: &[ColorStop], ink: impl Fn(Color) -> Color, ramp: &mut Vec<Fine>) {
    let premultiplied = |c: Color| {
        [
            srgb_to_linear(c.r) * c.a,
            srgb_to_linear(c.g) * c.a,
            srgb_to_linear(c.b) * c.a,
            c.a,
        ]
    };
    let fine = |c: Color| {
        let c = ink(c);
        [c.a, c.r, c.g, c.b].map(|v| (v.clamp(0.0, 1.0) * 255.0 * 256.0) as u16)
    };
    ramp.clear();
    // Each stop at least as far as the one before.
    let at = |i: usize| stops[..=i].iter().fold(f32::NEG_INFINITY, |a, s| a.max(s.at));
    let mut next = 0;
    ramp.extend((0..RAMP).map(|i| {
        let t = i as f32 / (RAMP - 1) as f32;
        while next < stops.len() && at(next) <= t {
            next += 1;
        }
        let color = match next {
            _ if stops.is_empty() => Color::hex(0).alpha(0.0),
            0 => stops[0].color,
            n if n == stops.len() => stops[n - 1].color,
            n => {
                let (a, b) = (stops[n - 1].color, stops[n].color);
                let k = (t - at(n - 1)) / (at(n) - at(n - 1));
                let (p, q) = (premultiplied(a), premultiplied(b));
                let [r, g, b, alpha] = std::array::from_fn(|i| p[i] + (q[i] - p[i]) * k);
                if alpha <= 0.0 {
                    a.alpha(0.0)
                } else {
                    Color {
                        r: linear_to_srgb(r / alpha),
                        g: linear_to_srgb(g / alpha),
                        b: linear_to_srgb(b / alpha),
                        a: alpha,
                    }
                }
            }
        };
        fine(color)
    }));
}

/// Where each pixel falls along a gradient laid out over a box, in physical pixels.
#[derive(Clone, Copy)]
pub(crate) enum Layout {
    /// The position is `x * dx + y * dy + t0`.
    Linear { dx: f32, dy: f32, t0: f32 },
    /// The position is the distance from the center in units of the ellipse's radii.
    Radial { cx: f32, cy: f32, kx: f32, ky: f32 },
}

impl Layout {
    /// Lays `shape` out over `area` (physical pixels).
    pub(crate) fn new(shape: GradientShape, area: Rect) -> Layout {
        let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        match shape {
            GradientShape::Linear(angle) => {
                let (sin, cos) = angle.to_radians().sin_cos();
                let (ux, uy) = (sin, -cos);
                let length = (area.w * sin).abs() + (area.h * cos).abs();
                let scale = if length > 0.0 { 1.0 / length } else { 0.0 };
                let (dx, dy) = (ux * scale, uy * scale);
                Layout::Linear {
                    dx,
                    dy,
                    t0: 0.5 - cx * dx - cy * dy,
                }
            }
            GradientShape::Radial => {
                let reach = |half: f32| match half * std::f32::consts::SQRT_2 {
                    r if r > 0.0 => 1.0 / r,
                    _ => 0.0,
                };
                Layout::Radial {
                    cx,
                    cy,
                    kx: reach(area.w / 2.0),
                    ky: reach(area.h / 2.0),
                }
            }
        }
    }

    /// The index in a gradient's table at the pixel center `(x, y)`.
    #[inline(always)]
    pub(crate) fn index(self, x: f32, y: f32) -> usize {
        let t = match self {
            Layout::Linear { dx, dy, t0 } => x * dx + y * dy + t0,
            Layout::Radial { cx, cy, kx, ky } => {
                let (u, v) = ((x - cx) * kx, (y - cy) * ky);
                (u * u + v * v).sqrt()
            }
        };
        (t * (RAMP - 1) as f32 + 0.5).clamp(0.0, (RAMP - 1) as f32) as usize
    }
}

/// Thresholds of a 4×4 ordered dither, in 1/256 of a level.
const BAYER: [u16; 16] = {
    let order = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    let mut out = [0; 16];
    let mut i = 0;
    while i < 16 {
        out[i] = order[i] * 16 + 8;
        i += 1;
    }
    out
};

/// `color` as `0xAARRGGBB`, its fractions of a level rounded up or down by the dither at `(x, y)`,
/// counted from the gradient's box so that the pattern moves with it.
#[inline(always)]
pub(crate) fn dither(color: Fine, x: i32, y: i32) -> u32 {
    let d = BAYER[((y & 3) * 4 + (x & 3)) as usize];
    let level = |v: u16| u32::from(v.saturating_add(d) >> 8);
    let [a, r, g, b] = color.map(level);
    a << 24 | r << 16 | g << 8 | b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_interpolates_in_linear_srgb_space() {
        let stops = [
            ColorStop::new(Color::hex(0xff0000), 0.0),
            ColorStop::new(Color::hex(0x00ff00), 1.0),
        ];
        let mut table = Vec::new();
        ramp(&stops, |c| c, &mut table);
        // Midpoint between pure red and pure green in linear light is ~188 (not 128 in sRGB).
        let mid = table[RAMP / 2];
        let (r, g, b) = (mid[1] >> 8, mid[2] >> 8, mid[3] >> 8);
        assert!((185..=191).contains(&r), "expected r ~188, got {r}");
        assert!((185..=191).contains(&g), "expected g ~188, got {g}");
        assert_eq!(b, 0);
    }
}
