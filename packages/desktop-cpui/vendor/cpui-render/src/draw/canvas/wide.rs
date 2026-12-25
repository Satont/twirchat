//! Branch-free span blending loops. Baseline x86-64 lacks 32-bit vector multiplication, so an
//! AVX2 copy is also compiled and picked at runtime.

#![allow(unsafe_code)]

use super::{Falloff, div255, lerp, lerp_alpha, mix, mix_alpha};

/// Defines a span function in both builds.
macro_rules! wide {
    ($(#[$doc:meta])* fn $name:ident($($arg:ident: $ty:ty),* $(,)?) $body:block) => {
        $(#[$doc])*
        pub(super) fn $name($($arg: $ty),*) {
            #[inline(always)]
            fn body($($arg: $ty),*) $body

            #[cfg(target_arch = "x86_64")]
            {
                #[target_feature(enable = "avx2")]
                fn avx2($($arg: $ty),*) {
                    body($($arg),*)
                }

                if std::is_x86_feature_detected!("avx2") {
                    // SAFETY: AVX2 support was checked above.
                    return unsafe { avx2($($arg),*) };
                }
            }
            body($($arg),*)
        }
    };
}

wide! {
    /// [`mix`]es `color` at alpha `sa` into every pixel of `row`.
    fn mix_span(row: &mut [u32], color: u32, sa: u32) {
        for p in row {
            *p = mix(*p, color, sa);
        }
    }
}

wide! {
    /// [`mix_alpha`]s `color` at alpha `sa` into every pixel of `row`.
    fn mix_span_alpha(row: &mut [u32], color: u32, sa: u32) {
        for p in row {
            *p = mix_alpha(*p, color, sa);
        }
    }
}

wide! {
    /// [`mix`]es `color` into `row`, whose first pixel is column `x`, as strong as `falloff`
    /// there. No branch on the opacity, to allow vectorizing: alpha 0 changes nothing.
    fn mix_falloff(row: &mut [u32], x: i32, falloff: Falloff, color: u32) {
        for (i, p) in row.iter_mut().enumerate() {
            *p = mix(*p, color, falloff.at(x + i as i32));
        }
    }
}

wide! {
    /// [`mix_alpha`]s `color` into `row` as [`mix_falloff`] [`mix`]es it.
    fn mix_falloff_alpha(row: &mut [u32], x: i32, falloff: Falloff, color: u32) {
        for (i, p) in row.iter_mut().enumerate() {
            *p = mix_alpha(*p, color, falloff.at(x + i as i32));
        }
    }
}

wide! {
    /// Sets each pixel of `out` to the matching pixel of `src` moved toward `color` by weight `a`;
    /// see [`lerp`].
    fn lerp_to_color(out: &mut [u32], src: &[u32], color: u32, a: u32) {
        for (p, &s) in out.iter_mut().zip(src) {
            *p = lerp(s, color, a);
        }
    }
}

wide! {
    /// Sets each pixel of `out` to `first` moved toward `second` by weight `a`.
    fn lerp_rows(out: &mut [u32], first: &[u32], second: &[u32], a: u32) {
        for ((p, &f), &s) in out.iter_mut().zip(first).zip(second) {
            *p = lerp(f, s, a);
        }
    }
}

wide! {
    /// Moves each pixel of `row` toward the matching pixel of `top` by weight `a`.
    fn lerp_onto(row: &mut [u32], top: &[u32], a: u32) {
        for (p, &t) in row.iter_mut().zip(top) {
            *p = lerp(*p, t, a);
        }
    }
}

wide! {
    /// Mixes `first` and `second` by their `weights`, then moves `row` toward the result by `a`.
    fn lerp_pairs_onto(
        row: &mut [u32],
        first: &[u32],
        second: &[u32],
        weights: &[u32],
        a: u32,
    ) {
        for (((p, &f), &s), &w) in row.iter_mut().zip(first).zip(second).zip(weights) {
            *p = lerp(*p, lerp(f, s, w), a);
        }
    }
}

wide! {
    /// As [`lerp_to_color`], with the alpha channel: `color` becomes opaque.
    fn lerp_to_color_alpha(out: &mut [u32], src: &[u32], color: u32, a: u32) {
        let color = color | 0xff00_0000;
        for (p, &s) in out.iter_mut().zip(src) {
            *p = lerp_alpha(s, color, a);
        }
    }
}

wide! {
    /// As [`lerp_rows`], with the alpha channel.
    fn lerp_rows_alpha(out: &mut [u32], first: &[u32], second: &[u32], a: u32) {
        for ((p, &f), &s) in out.iter_mut().zip(first).zip(second) {
            *p = lerp_alpha(f, s, a);
        }
    }
}

wide! {
    /// As [`lerp_onto`], with the alpha channel.
    fn lerp_onto_alpha(row: &mut [u32], top: &[u32], a: u32) {
        for (p, &t) in row.iter_mut().zip(top) {
            *p = lerp_alpha(*p, t, a);
        }
    }
}

wide! {
    /// [`mix`]es `color` into `row` by each pixel's 8-bit `mask` coverage.
    fn mix_mask(row: &mut [u32], mask: &[u8], color: u32) {
        for (p, &m) in row.iter_mut().zip(mask) {
            *p = mix(*p, color, u32::from(m));
        }
    }
}

wide! {
    /// [`mix_alpha`]s `color` into `row` by each pixel's 8-bit `mask` coverage.
    fn mix_mask_alpha(row: &mut [u32], mask: &[u8], color: u32) {
        for (p, &m) in row.iter_mut().zip(mask) {
            *p = mix_alpha(*p, color, u32::from(m));
        }
    }
}

wide! {
    /// [`mix`]es `color` into `row` by each pixel's 8-bit `mask` coverage scaled by `opacity`.
    fn mix_mask_opacity(row: &mut [u32], mask: &[u8], color: u32, opacity: u32) {
        for (p, &m) in row.iter_mut().zip(mask) {
            *p = mix(*p, color, div255(opacity * u32::from(m)));
        }
    }
}

wide! {
    /// [`mix_alpha`]s `color` into `row` by each pixel's 8-bit `mask` coverage scaled by `opacity`.
    fn mix_mask_opacity_alpha(row: &mut [u32], mask: &[u8], color: u32, opacity: u32) {
        for (p, &m) in row.iter_mut().zip(mask) {
            *p = mix_alpha(*p, color, div255(opacity * u32::from(m)));
        }
    }
}

wide! {
    /// As [`lerp_pairs_onto`], with the alpha channel.
    fn lerp_pairs_onto_alpha(
        row: &mut [u32],
        first: &[u32],
        second: &[u32],
        weights: &[u32],
        a: u32,
    ) {
        for (((p, &f), &s), &w) in row.iter_mut().zip(first).zip(second).zip(weights) {
            *p = lerp_alpha(*p, lerp_alpha(f, s, w), a);
        }
    }
}
