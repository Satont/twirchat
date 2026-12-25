//! Compositing one layer of a color glyph onto another, premultiplied RGBA with channels 0 to 1.

use skrifa::font::glyph::color::CompositeMode;

/// Composites `source` onto `backdrop` with `mode`.
pub(super) fn composite(mode: CompositeMode, source: [f32; 4], backdrop: [f32; 4]) -> [f32; 4] {
    let (sa, ba) = (source[3], backdrop[3]);
    // The Porter-Duff operators: the share of each input kept.
    let kept = |from_source: f32, from_backdrop: f32| {
        std::array::from_fn(|i| {
            (source[i] * from_source + backdrop[i] * from_backdrop).clamp(0.0, 1.0)
        })
    };
    match mode {
        CompositeMode::Clear => [0.0; 4],
        CompositeMode::Src => source,
        CompositeMode::Dest => backdrop,
        CompositeMode::DestOver => kept(1.0 - ba, 1.0),
        CompositeMode::SrcIn => kept(ba, 0.0),
        CompositeMode::DestIn => kept(0.0, sa),
        CompositeMode::SrcOut => kept(1.0 - ba, 0.0),
        CompositeMode::DestOut => kept(0.0, 1.0 - sa),
        CompositeMode::SrcAtop => kept(ba, 1.0 - sa),
        CompositeMode::DestAtop => kept(1.0 - ba, sa),
        CompositeMode::Xor => kept(1.0 - ba, 1.0 - sa),
        CompositeMode::Plus => kept(1.0, 1.0),
        CompositeMode::SrcOver => kept(1.0, 1.0 - sa),
        // The blend modes: the backdrop and source colors mixed by a function of the two.
        _ => {
            let blended = blend(mode, straight(backdrop), straight(source));
            let mut out = [0.0; 4];
            for i in 0..3 {
                out[i] = (1.0 - ba) * source[i] + (1.0 - sa) * backdrop[i] + sa * ba * blended[i];
            }
            out[3] = sa + ba - sa * ba;
            out.map(|v| v.clamp(0.0, 1.0))
        }
    }
}

/// The color of a premultiplied pixel without its alpha.
fn straight([r, g, b, a]: [f32; 4]) -> [f32; 3] {
    if a <= 0.0 {
        [0.0; 3]
    } else {
        [r / a, g / a, b / a]
    }
}

/// The blend function of `mode` for backdrop color `cb` and source color `cs`.
fn blend(mode: CompositeMode, cb: [f32; 3], cs: [f32; 3]) -> [f32; 3] {
    let each = |f: fn(f32, f32) -> f32| std::array::from_fn(|i| f(cb[i], cs[i]));
    match mode {
        CompositeMode::Screen => each(screen),
        CompositeMode::Overlay => each(|b, s| hard_light(s, b)),
        CompositeMode::Darken => each(f32::min),
        CompositeMode::Lighten => each(f32::max),
        CompositeMode::ColorDodge => each(|b, s| {
            if b == 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (b / (1.0 - s)).min(1.0)
            }
        }),
        CompositeMode::ColorBurn => each(|b, s| {
            if b >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - b) / s).min(1.0)
            }
        }),
        CompositeMode::HardLight => each(hard_light),
        CompositeMode::SoftLight => each(|b, s| {
            if s <= 0.5 {
                b - (1.0 - 2.0 * s) * b * (1.0 - b)
            } else {
                let d = if b <= 0.25 {
                    ((16.0 * b - 12.0) * b + 4.0) * b
                } else {
                    b.sqrt()
                };
                b + (2.0 * s - 1.0) * (d - b)
            }
        }),
        CompositeMode::Difference => each(|b, s| (b - s).abs()),
        CompositeMode::Exclusion => each(|b, s| b + s - 2.0 * b * s),
        CompositeMode::Multiply => each(|b, s| b * s),
        CompositeMode::HslHue => set_lum(set_sat(cs, sat(cb)), lum(cb)),
        CompositeMode::HslSaturation => set_lum(set_sat(cb, sat(cs)), lum(cb)),
        CompositeMode::HslColor => set_lum(cs, lum(cb)),
        _ => set_lum(cb, lum(cs)),
    }
}

fn screen(b: f32, s: f32) -> f32 {
    b + s - b * s
}

fn hard_light(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        b * 2.0 * s
    } else {
        screen(b, 2.0 * s - 1.0)
    }
}

fn lum([r, g, b]: [f32; 3]) -> f32 {
    0.3 * r + 0.59 * g + 0.11 * b
}

fn sat([r, g, b]: [f32; 3]) -> f32 {
    r.max(g).max(b) - r.min(g).min(b)
}

/// The color moved to luminosity `l`, then brought back into range.
fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    let c = c.map(|v| v + d);
    let (l, n, x) = (lum(c), c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    c.map(|v| {
        let mut v = v;
        if n < 0.0 {
            v = l + (v - l) * l / (l - n);
        }
        if x > 1.0 {
            v = l + (v - l) * (1.0 - l) / (x - l);
        }
        v
    })
}

/// The color with its saturation set to `s`.
fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let (n, x) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    if x <= n {
        return [0.0; 3];
    }
    c.map(|v| (v - n) * s / (x - n))
}
