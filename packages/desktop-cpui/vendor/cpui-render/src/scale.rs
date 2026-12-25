//! Scaling RGBA images, as images and color emoji are drawn at other sizes.

/// Scales the `width` × `height` pixels at `(x, y)` of `rgba`, straight RGBA rows `stride` pixels
/// wide, to `size`.
///
/// Along a shrinking axis, each pixel is the area-weighted average of the source pixels it covers;
/// along a growing axis, pixels are bilinearly interpolated between neighboring source centers.
/// Colors are weighted by alpha so that transparent pixels do not darken edges.
///
/// # Panics
///
/// Panics if the area lies outside `rgba`.
pub fn scale_rgba(
    rgba: &[u8],
    stride: u32,
    (x, y, width, height): (u32, u32, u32, u32),
    size: (u32, u32),
) -> Vec<u8> {
    let columns = Spans::new(x, width, size.0);
    let rows = Spans::new(y, height, size.1);
    let pixels = rgba.as_chunks::<4>().0;
    // Premultiplied sums of a source row under each column, kept for the next target row, which
    // may start on the same source row; and of the rows of a target row.
    let (mut row, mut row_at) = (vec![[0.0_f32; 4]; size.0 as usize], None);
    let mut premultiplied = Vec::with_capacity(stride as usize);
    let mut sum = vec![[0.0_f32; 4]; size.0 as usize];
    let mut out = Vec::with_capacity(size.0 as usize * size.1 as usize * 4);
    for target in 0..size.1 as usize {
        sum.fill([0.0; 4]);
        let (first, weights) = rows.of(target);
        for (source, &weight) in (first..).zip(weights) {
            if row_at != Some(source) {
                let line = &pixels[source * stride as usize..][..stride as usize];
                premultiplied.clear();
                premultiplied.extend(line.iter().map(|&[r, g, b, a]| {
                    let a = f32::from(a);
                    [f32::from(r) * a, f32::from(g) * a, f32::from(b) * a, a]
                }));
                for (column, pixel) in row.iter_mut().enumerate() {
                    let (first, weights) = columns.of(column);
                    let mut total = [0.0; 4];
                    for (p, weight) in premultiplied[first..].iter().zip(weights) {
                        for (total, channel) in total.iter_mut().zip(p) {
                            *total += channel * weight;
                        }
                    }
                    *pixel = total;
                }
                row_at = Some(source);
            }
            for (total, pixel) in sum.iter_mut().zip(&row) {
                for (total, channel) in total.iter_mut().zip(pixel) {
                    *total += channel * weight;
                }
            }
        }
        for &[r, g, b, a] in &sum {
            let color = |c: f32| if a > 0.0 { (c / a).round() as u8 } else { 0 };
            out.extend([color(r), color(g), color(b), a.round() as u8]);
        }
    }
    out
}

/// Which source pixels along one axis make up each target pixel, and how much each weighs.
struct Spans {
    /// Per target pixel: its first source pixel and the range of its weights.
    spans: Vec<(usize, std::ops::Range<usize>)>,
    weights: Vec<f32>,
}

impl Spans {
    /// `source` pixels from `from` onto `target` pixels.
    fn new(from: u32, source: u32, target: u32) -> Spans {
        let mut spans = Vec::with_capacity(target as usize);
        let mut weights = Vec::new();
        let step = f64::from(source) / f64::from(target);
        for at in 0..target {
            let start = weights.len();
            if source <= 1 || source == target {
                let offset = if source <= 1 { 0 } else { at };
                spans.push(((from + offset) as usize, start..start + 1));
                weights.push(1.0);
                continue;
            }
            if step < 1.0 {
                // Bilinear interpolation between the two nearest source pixel centers.
                let pos = ((f64::from(at) + 0.5) * step - 0.5).clamp(0.0, f64::from(source - 1));
                let first = pos.floor() as u32;
                let frac = (pos - f64::from(first)) as f32;
                if frac == 0.0 || first + 1 >= source {
                    weights.push(1.0);
                    spans.push(((from + first) as usize, start..start + 1));
                } else {
                    weights.extend([1.0 - frac, frac]);
                    spans.push(((from + first) as usize, start..start + 2));
                }
                continue;
            }
            let (left, right) = (f64::from(at) * step, f64::from(at + 1) * step);
            let first = left.floor() as u32;
            let last = (right.ceil() as u32).min(source);
            for pixel in first..last {
                let covered = right.min(f64::from(pixel + 1)) - left.max(f64::from(pixel));
                weights.push((covered / step) as f32);
            }
            spans.push(((from + first) as usize, start..weights.len()));
        }
        Spans { spans, weights }
    }

    /// The first source pixel of target pixel `at`, and the weights of it and those after it.
    fn of(&self, at: usize) -> (usize, &[f32]) {
        let (first, ref range) = self.spans[at];
        (first, &self.weights[range.clone()])
    }
}

#[cfg(test)]
mod tests {
    use super::scale_rgba;

    #[test]
    fn upscaling_interpolates_bilinearly_without_darkening_transparent_edges() {
        // Two pixels side by side: opaque white and transparent black.
        let src = [255, 255, 255, 255, 0, 0, 0, 0];
        let out = scale_rgba(&src, 2, (0, 0, 2, 1), (4, 1));
        assert_eq!(
            out,
            [
                255, 255, 255, 255, // x=0: center of white pixel
                255, 255, 255, 191, // x=1: 75% alpha, still pure white (no dark halo)
                255, 255, 255, 64, //  x=2: 25% alpha, still pure white
                0, 0, 0, 0, //         x=3: center of transparent pixel
            ]
        );
    }
}
