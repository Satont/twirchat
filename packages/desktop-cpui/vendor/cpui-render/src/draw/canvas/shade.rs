//! Filling with a gradient.

use super::{
    BLEND_COST, Canvas, Covered, IRect, blend, blend_alpha, corner_radius, rounded_coverage,
};
use crate::gradient::{Fine, Layout, dither};
use crate::parallel;

/// What a coverage mask is drawn in.
#[derive(Clone, Copy)]
pub(crate) enum Ink<'a> {
    /// `0xAARRGGBB`.
    Color(u32),
    Shade(Shade<'a>),
}

/// A gradient's colors (`gradient::ramp`) and where they fall.
#[derive(Clone, Copy)]
pub(crate) struct Shade<'a> {
    pub(crate) ramp: &'a [Fine],
    /// Laid out without `shift`, so that the colors move by whole pixels exactly with it.
    pub(crate) layout: Layout,
    /// The whole physical pixels drawing is moved by.
    pub(crate) shift: (i32, i32),
    /// The pixel the dither pattern starts at: the gradient box's top left.
    pub(crate) origin: (i32, i32),
}

impl Shade<'_> {
    #[inline(always)]
    fn at(self, x: i32, y: i32) -> u32 {
        let (px, py) = (
            (x - self.shift.0) as f32 + 0.5,
            (y - self.shift.1) as f32 + 0.5,
        );
        let color = self.ramp[self.layout.index(px, py)];
        dither(color, x - self.origin.0, y - self.origin.1)
    }
}

impl Canvas<'_> {
    /// Fills `area`, rounded by `radii` (from the top left, clockwise), with `shade`.
    pub(crate) fn shade_rect(
        &mut self,
        area: IRect,
        radii: [f32; 4],
        shade: Shade<'_>,
        clip: IRect,
    ) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let limit = area.max_radius();
        let radii = radii.map(|r| r.clamp(0.0, limit));
        let round = radii.iter().any(|&r| r > 0.5);
        let center = (
            (area.x0 + area.x1) as f32 / 2.0,
            (area.y0 + area.y1) as f32 / 2.0,
        );
        let inside = Covered::new(area, radii);
        let alpha = self.alpha;
        let (stride, threads) = (self.stride, self.threads);
        let work = v.pixels() * BLEND_COST;
        parallel::bands(
            self.lines(v.y0, v.y1),
            stride,
            threads,
            work,
            |first, band| {
                for (i, line) in band.chunks_mut(stride).enumerate() {
                    let y = v.y0 + (first + i) as i32;
                    let py = y as f32 + 0.5;
                    // Away from the corners, every pixel is covered whole.
                    let (whole0, whole1) = inside.span(y);
                    for x in v.x0..v.x1 {
                        let cov = match round && (x < whole0 || x >= whole1) {
                            true => {
                                let px = x as f32 + 0.5;
                                let r = corner_radius(radii, px < center.0, py < center.1);
                                rounded_coverage(area, r, x, y)
                            }
                            false => 255,
                        };
                        if cov > 0 {
                            let p = &mut line[x as usize];
                            let color = shade.at(x, y);
                            *p = if alpha {
                                blend_alpha(*p, color, cov)
                            } else {
                                blend(*p, color, cov)
                            };
                        }
                    }
                }
            },
        );
    }

    /// Draws an 8-bit coverage mask the size of `area` with `shade`.
    pub(crate) fn shade_coverage(
        &mut self,
        area: IRect,
        data: &[u8],
        shade: Shade<'_>,
        clip: IRect,
    ) {
        let Some(v) = self.visible(area, clip) else {
            return;
        };
        let (w, cols) = (area.width(), v.width());
        let alpha = self.alpha;
        for y in v.y0..v.y1 {
            let src = (y - area.y0) as usize * w + (v.x0 - area.x0) as usize;
            let row = self.row(y, v).iter_mut().zip(&data[src..src + cols]);
            for (x, (p, &m)) in (v.x0..).zip(row) {
                if m > 0 {
                    let color = shade.at(x, y);
                    let cov = u32::from(m);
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
