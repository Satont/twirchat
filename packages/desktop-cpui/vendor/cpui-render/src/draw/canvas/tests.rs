//! Tests of `Canvas`.

use super::*;

const ALL: IRect = IRect {
    x0: i32::MIN,
    y0: i32::MIN,
    x1: i32::MAX,
    y1: i32::MAX,
};

fn canvas(px: &mut [u32], w: usize, h: usize) -> Canvas<'_> {
    Canvas::new(px, w, h, w)
}

#[test]
fn blend_endpoints() {
    assert_eq!(blend(0xff00_0000, 0xffff_ffff, 255), 0xffff_ffff);
    assert_eq!(blend(0xff12_3456, 0xffff_ffff, 0), 0xff12_3456);
    assert_eq!(blend(0xff12_3456, 0x00ff_ffff, 255), 0xff12_3456);

    // Half-opaque white on black gives mid grey, within 1 of 128.
    let mid = blend(0xff00_0000, 0x80ff_ffff, 255);
    assert!(((mid >> 16) & 0xff).abs_diff(128) <= 1);
}

#[test]
fn mix_matches_per_channel() {
    // Distinct channels together cover all `(src, dst, sa)`.
    for sa in 0..=255 {
        for s in 0..=255 {
            for d in 0..=255 {
                let src = s << 16 | (255 - s) << 8 | s;
                let dst = 0xff00_0000 | d << 16 | d << 8 | (255 - d);
                let want = |shift: u32| {
                    div255(((src >> shift) & 0xff) * sa + ((dst >> shift) & 0xff) * (255 - sa))
                        << shift
                };
                let want = 0xff00_0000 | want(16) | want(8) | want(0);
                assert_eq!(
                    mix(dst, src, sa),
                    want,
                    "src={src:06x} dst={dst:08x} sa={sa}"
                );
            }
        }
    }
    assert_eq!(mix(0xff12_3456, 0x00ab_cdef, 0), 0xff12_3456);
    assert_eq!(mix(0xff12_3456, 0x00ab_cdef, 255), 0xffab_cdef);
}

#[test]
fn span_loops_match_the_single_pixel_functions() {
    let row: Vec<u32> = (0..1031u32)
        .map(|i| 0xff00_0000 | ((i * 89) & 0xff) << 16 | ((i * 3) & 0xff) << 8 | ((i * 17) & 0xff))
        .collect();
    let other: Vec<u32> = row.iter().rev().copied().collect();
    let weights: Vec<u32> = (0..row.len() as u32).map(|i| i % 257).collect();
    let run = |f: &dyn Fn(&mut [u32])| {
        let mut out = row.clone();
        f(&mut out);
        out
    };
    for (color, a) in [(0x00c8_4010, 0), (0x80c8_4010, 128), (0xfe01_ff7f, 256)] {
        let sa = a.min(255);

        // A translucent fill matches per-pixel `blend`.
        let want: Vec<u32> = row.iter().map(|&p| blend(p, color, 255)).collect();
        assert_eq!(run(&|o| wide::mix_span(o, color, color >> 24)), want);
        let want: Vec<u32> = row.iter().map(|&p| mix(p, color, sa)).collect();
        assert_eq!(run(&|o| wide::mix_span(o, color, sa)), want);

        let want: Vec<u32> = other.iter().map(|&s| lerp(s, color, a)).collect();
        assert_eq!(run(&|o| wide::lerp_to_color(o, &other, color, a)), want);
        let want: Vec<u32> = (0..row.len()).map(|i| lerp(other[i], row[i], a)).collect();
        assert_eq!(run(&|o| wide::lerp_rows(o, &other, &row, a)), want);
        let want: Vec<u32> = (0..row.len()).map(|i| lerp(row[i], other[i], a)).collect();
        assert_eq!(run(&|o| wide::lerp_onto(o, &other, a)), want);
        let want: Vec<u32> = (0..row.len())
            .map(|i| lerp(row[i], lerp(row[i], other[i], weights[i]), a))
            .collect();
        let pairs = run(&|o| wide::lerp_pairs_onto(o, &row, &other, &weights, a));
        assert_eq!(pairs, want);
    }
}

#[test]
fn lerp_matches_per_channel() {
    let per_channel = |d: u32, s: u32, a: u32| {
        let ch = |shift: u32| {
            let (d, s) = ((d >> shift) & 0xff, (s >> shift) & 0xff);
            ((d * (256 - a) + s * a) >> 8) << shift
        };
        0xff00_0000 | ch(16) | ch(8) | ch(0)
    };
    let values = [0x00u32, 0x01, 0x7f, 0x80, 0xfe, 0xff];
    for &d in &values {
        for &s in &values {
            let (d, s) = (d << 16 | (255 - d) << 8 | d, s << 16 | s << 8 | (255 - s));
            for a in 0..=256 {
                assert_eq!(lerp(d, s, a), per_channel(d, s, a), "{d:x} {s:x} {a}");
            }
        }
    }
}

#[test]
fn alpha_blending_keeps_premultiplied_pixels() {
    // Over a clear canvas, a pixel becomes its color times its opacity.
    for src in [
        0xff7d_8ba3,
        0x737d_8ba3,
        0x80ff_ffff,
        0x2000_0000,
        0x00ff_0000,
    ] {
        let a = src >> 24;
        let pixel = blend_alpha(0, src, 255);
        assert_eq!(pixel >> 24, a, "{src:08x}");
        for shift in [0, 8, 16] {
            let want = div255(((src >> shift) & 0xff) * a);
            assert!(((pixel >> shift) & 0xff).abs_diff(want) <= 1, "{src:08x}");
        }
    }
    // Opaque content stays opaque.
    assert_eq!(blend_alpha(0, 0xff33_66cc, 255), 0xff33_66cc);
}

#[test]
fn blending_adds_up_the_opacity_of_what_is_there() {
    // Three quarter-opaque layers over a clear canvas, as `blend_alpha` composes them.
    let mut pixel = 0;
    for _ in 0..3 {
        pixel = blend_alpha(pixel, 0x4012_3456, 255);
    }
    assert_eq!(pixel >> 24, 148);
    // The destination's own alpha raises the result, whatever its color.
    let sum = |dst_alpha: u32| mix_alpha(dst_alpha << 24, 0x4000_0000, 128) >> 24;
    assert_eq!(sum(0), 128);
    assert_eq!(sum(128), 192);
    assert_eq!(sum(255), 255);
    // Colors composite as premultiplied: each is weighed by the coverage, then added.
    let mixed = mix_alpha(0x4020_3010, 0x4000_4080, 128);
    for shift in [0, 8, 16] {
        let (dst, src) = ((0x4020_3010 >> shift) & 0xff, (0x4000_4080 >> shift) & 0xff);
        let want = div255(dst * 127 + src * 128);
        assert!(
            ((mixed >> shift) & 0xff).abs_diff(want) <= 1,
            "shift {shift}"
        );
    }
}

#[test]
fn div255_exact() {
    for x in 0..=255 * 255 {
        assert_eq!(div255(x), (x as f32 / 255.0).round() as u32, "x={x}");
    }
}

#[test]
fn rect_is_clipped_to_canvas_and_clip() {
    let mut px = vec![0u32; 8 * 4];
    let mut c = canvas(&mut px, 8, 4);
    c.rect(IRect::new(-2, -2, 6, 4), 0xffff_0000, ALL, None, None);
    c.rect(
        IRect::new(4, 0, 10, 10),
        0xff00_ff00,
        IRect::new(5, 1, 2, 2),
        None,
        None,
    );

    assert_eq!(px[0], 0xffff_0000);
    assert_eq!(px[3], 0xffff_0000);
    assert_eq!(px[4], 0);
    assert_eq!(px[8 + 3], 0xffff_0000);
    assert_eq!(px[2 * 8], 0);
    assert_eq!(px[8 + 5], 0xff00_ff00);
    assert_eq!(px[2 * 8 + 6], 0xff00_ff00);
    assert_eq!(px[8 + 7], 0);
    assert_eq!(px[3 * 8 + 5], 0);
}

#[test]
fn stride_padding_is_untouched() {
    let mut px = vec![7u32; 6 * 2];
    let mut c = Canvas::new(&mut px, 4, 2, 6);
    c.rect(IRect::new(0, 0, 100, 100), 0xff00_00ff, ALL, None, None);
    assert_eq!(&px[4..6], &[7, 7]);
    assert_eq!(px[6], 0xff00_00ff);
}

#[test]
fn rounded_corners_are_soft() {
    let mut px = vec![0xff00_0000u32; 20 * 20];
    let mut c = canvas(&mut px, 20, 20);
    c.rounded_rect(
        IRect::new(0, 0, 20, 20),
        [8.0; 4],
        0xffff_ffff,
        ALL,
        None,
        None,
    );
    assert_eq!(px[0], 0xff00_0000);
    assert_eq!(px[10 * 20 + 10], 0xffff_ffff);
    assert_ne!(px[2 * 20 + 2], 0xffff_ffff);
}

#[test]
fn per_corner_radii_and_shadow() {
    let mut px = vec![0xff00_0000u32; 20 * 20];
    let mut c = canvas(&mut px, 20, 20);
    c.rounded_rect(
        IRect::new(0, 0, 20, 20),
        [8.0, 0.0, 0.0, 0.0],
        0xffff_ffff,
        ALL,
        None,
        None,
    );
    // Only the top left corner is rounded.
    assert_eq!(px[0], 0xff00_0000);
    assert_eq!(px[19], 0xffff_ffff);
    assert_eq!(px[19 * 20], 0xffff_ffff);
    // Trimming rounds only the top right corner.
    let mut c = canvas(&mut px, 20, 20);
    c.round_corners(
        IRect::new(0, 0, 20, 20),
        [0.0, 8.0, 0.0, 0.0],
        0xff00_0000,
        ALL,
        None,
    );
    assert_eq!(px[19], 0xff00_0000);
    assert_eq!(px[19 * 20 + 19], 0xffff_ffff);

    let mut px = vec![0xffff_ffffu32; 20 * 20];
    let mut c = canvas(&mut px, 20, 20);
    c.shadow(
        IRect::new(5, 5, 10, 10),
        [2.0, 2.0, 5.0, 0.0],
        4.0,
        0x8000_0000,
        ALL,
        None,
    );
    // Darkest at the center, fading outward, nothing beyond `blur`.
    let at = |x: usize| px[10 * 20 + x] & 0xff;
    assert!(at(10) < at(15) && at(15) < at(16) && at(16) < 0xff);
    assert_eq!(at(19), 0xff);
    // A square corner casts more shadow than a round one.
    assert!(px[15 * 20 + 4] & 0xff < px[15 * 20 + 15] & 0xff);
}

#[test]
fn skipping_what_an_opaque_card_covers_changes_nothing_you_can_see() {
    // Skipping covered pixels does not change the result.
    let draw = |covered: bool| {
        let mut px = vec![0xff20_4060u32; 40 * 40];
        let mut c = canvas(&mut px, 40, 40);
        let card = IRect::new(8, 6, 24, 26);
        let skip = covered.then(|| Covered::new(card, [5.0, 0.0, 8.0, 2.0]));
        c.rect(IRect::new(0, 0, 40, 40), 0x5900_0000, ALL, skip, None);
        c.shadow(
            IRect::new(8, 9, 24, 26),
            [5.0; 4],
            6.0,
            0x8000_0000,
            ALL,
            skip,
        );
        c.rounded_rect(
            IRect::new(7, 5, 26, 28),
            [6.0; 4],
            0x14ff_ffff,
            ALL,
            skip,
            None,
        );
        c.rounded_rect(card, [5.0, 0.0, 8.0, 2.0], 0xffee_eeee, ALL, None, None);
        px
    };
    assert_eq!(draw(true), draw(false));
}

#[test]
fn strokes_blend_once_where_they_cross() {
    let mut px = vec![0xff00_0000u32; 20 * 20];
    let mut c = canvas(&mut px, 20, 20);
    let cross = [
        Stroke::Line(2.0, 10.0, 18.0, 10.0),
        Stroke::Line(10.0, 2.0, 10.0, 18.0),
    ];
    c.stroke(
        &cross,
        2.0,
        1.0,
        (0, 0),
        0x80ff_ffff,
        ALL,
        &mut VectorScratch::default(),
    );
    // A crossing blends only once; distant pixels are untouched.
    assert_eq!(px[10 * 20 + 10], px[10 * 20 + 4]);
    assert_ne!(px[10 * 20 + 4], 0xff00_0000);
    assert_eq!(px[4 * 20 + 4], 0xff00_0000);

    let mut px = vec![0xff00_0000u32; 20 * 20];
    let mut c = canvas(&mut px, 20, 20);
    c.stroke(
        &[Stroke::Circle(10.0, 10.0, 6.0)],
        2.0,
        1.0,
        (0, 0),
        0xffff_ffff,
        ALL,
        &mut VectorScratch::default(),
    );
    assert_eq!(px[10 * 20 + 15], 0xffff_ffff);
    assert_eq!(px[10 * 20 + 10], 0xff00_0000);

    let mut px = vec![0xff00_0000u32; 20 * 20];
    let mut c = canvas(&mut px, 20, 20);
    let upper = Stroke::Arc(10.0, 10.0, 6.0, -std::f32::consts::PI, 0.0);
    c.stroke(
        &[upper],
        2.0,
        1.0,
        (0, 0),
        0xffff_ffff,
        ALL,
        &mut VectorScratch::default(),
    );
    // Only the upper half is drawn.
    assert_eq!(px[4 * 20 + 10], 0xffff_ffff);
    assert_eq!(px[16 * 20 + 10], 0xff00_0000);
}

#[test]
fn arcs_draw_the_same_any_number_of_turns_around() {
    use std::f32::consts::PI;
    let render = |shape: Stroke| {
        let mut px = vec![0xff00_0000u32; 32 * 32];
        let mut c = canvas(&mut px, 32, 32);
        let mut scratch = VectorScratch::default();
        c.stroke(
            &[shape],
            2.5,
            1.0,
            (0, 0),
            0xffff_ffff,
            IRect::new(0, 0, 32, 32),
            &mut scratch,
        );
        px
    };
    let arc = |from: f32, to: f32| Stroke::Arc(16.0, 16.0, 10.0, from, to);
    // The lower half, as a spinner draws it turns on: its body, not only its ends.
    let base = render(arc(0.0, PI));
    for (from, to) in [(4.0 * PI, 5.0 * PI), (-4.0 * PI, -3.0 * PI)] {
        let shifted = render(arc(from, to));
        // `f32` at 5π moves the ends by about 1e-6 px: a coverage step at most.
        let near = |(a, b): (&u32, &u32)| (a & 0xff).abs_diff(b & 0xff) <= 1;
        assert!(shifted.iter().zip(&base).all(near), "[{from}, {to}]");
        assert_eq!(shifted[26 * 32 + 16], 0xffff_ffff);
    }
}

#[test]
fn strokes_of_no_length_draw_their_round_ends() {
    use std::f32::consts::PI;
    // A dot of the "more" icon at 16 px, a circle of no radius and a line of no length, each
    // alone, so that nothing else covers where it should be.
    let dots = [
        Stroke::Circle(8.3, 8.6, 0.0067),
        Stroke::Circle(8.3, 8.6, 0.0),
        Stroke::Line(8.3, 8.6, 8.3, 8.6),
    ];
    let mut scratch = VectorScratch::default();
    let mut mask = |shapes: &[Stroke], scale: f32| {
        let area = stroke_area(shapes, 2.0, scale).unwrap();
        crate::vector::rasterize_stroke_mask(shapes, 2.0, scale, area, &mut scratch)
    };
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for dot in dots {
            let ink: f32 = mask(&[dot], scale).iter().map(|&a| f32::from(a) / 255.0).sum();
            let disc = PI * scale * scale;
            assert!((ink / disc - 1.0).abs() < 0.2, "{dot:?} ×{scale}: {ink}");
        }
    }
}

#[test]
fn strokes_that_meet_are_no_heavier_than_one() {
    // A line, and the same one in two pieces with a dot where they meet: their round ends
    // overlap, which must not darken the edges there.
    let one = [Stroke::Line(2.0, 6.3, 20.0, 6.3)];
    let pieces = [
        Stroke::Line(2.0, 6.3, 11.4, 6.3),
        Stroke::Line(11.4, 6.3, 11.4, 6.3),
        Stroke::Line(11.4, 6.3, 20.0, 6.3),
    ];
    let mut scratch = VectorScratch::default();
    for scale in [1.0, 1.25, 2.0] {
        let area = stroke_area(&one, 1.33, scale).unwrap();
        let mut mask = |shapes: &[Stroke]| {
            crate::vector::rasterize_stroke_mask(shapes, 1.33, scale, area, &mut scratch)
        };
        let (whole, joined) = (mask(&one), mask(&pieces));
        // Round ends may leave the joint a shade lighter, never darker.
        let pairs = || whole.iter().zip(&joined);
        let darker = pairs().map(|(&a, &b)| b.saturating_sub(a)).max();
        let lighter = pairs().map(|(&a, &b)| a.saturating_sub(b)).max();
        assert!(
            darker <= Some(2) && lighter <= Some(16),
            "×{scale}: {darker:?} {lighter:?}"
        );
    }
}

#[test]
fn rounded_rect_spans_match_pixel_by_pixel() {
    // Matches a per-pixel test, including oversized radii, translucency and partial cover.
    let reference = |area: IRect, radii: [f32; 4], color: u32, covered: Option<Covered>| {
        let mut px = vec![0xff20_4060u32; 30 * 30];
        let limit = ((area.x1 - area.x0).min(area.y1 - area.y0) as f32 / 2.0).max(0.0);
        let radii = radii.map(|r| r.clamp(0.0, limit));
        let r_max = radii.iter().copied().fold(0.0, f32::max).ceil() as i32;
        let center = (
            (area.x0 + area.x1) as f32 / 2.0,
            (area.y0 + area.y1) as f32 / 2.0,
        );
        let v = area.intersect(IRect::new(0, 0, 30, 30));
        for y in v.y0..v.y1 {
            let py = y as f32 + 0.5;
            let solid = if y >= area.y0 + r_max && y < area.y1 - r_max {
                i32::MIN..i32::MAX
            } else {
                area.x0 + r_max..area.x1 - r_max
            };
            for (a, b) in uncovered(v, covered, y) {
                for x in a..b {
                    let p = &mut px[y as usize * 30 + x as usize];
                    if solid.contains(&x) {
                        *p = blend(*p, color, 255);
                        continue;
                    }
                    let px = x as f32 + 0.5;
                    let r = corner_radius(radii, px < center.0, py < center.1);
                    let cov = rounded_coverage(area, r, x, y);
                    if cov > 0 {
                        *p = blend(*p, color, cov);
                    }
                }
            }
        }
        px
    };
    let cases = [
        (IRect::new(2, 3, 21, 17), [6.0, 2.0, 0.0, 4.5]),
        (IRect::new(4, 4, 5, 12), [4.0; 4]),
        (IRect::new(-3, 1, 30, 25), [7.0; 4]),
    ];
    for (area, radii) in cases {
        for color in [0xffee_eeee, 0x80ff_ffff] {
            for covered in [None, Some(Covered::new(IRect::new(6, 6, 12, 14), [3.0; 4]))] {
                let mut px = vec![0xff20_4060u32; 30 * 30];
                canvas(&mut px, 30, 30).rounded_rect(area, radii, color, ALL, covered, None);
                let want = reference(area, radii, color, covered);
                assert!(px == want, "{area:?} {radii:?} {color:08x}");
            }
        }
    }
}

#[test]
fn coverage_is_clipped_against_its_own_origin() {
    let mut px = vec![0xff00_0000u32; 4 * 4];
    let data = [255, 0, 0, 255];
    canvas(&mut px, 4, 4).coverage(IRect::new(-1, -1, 2, 2), &data, 0xffff_ffff, ALL);
    assert_eq!(px[0], 0xffff_ffff);
    assert_eq!(px[1], 0xff00_0000);
}

#[test]
fn fill_except_leaves_the_covered_block_alone() {
    let (w, h) = (8, 6);
    let mut px = vec![7; w * h];
    let area = IRect {
        x0: 2,
        y0: 1,
        x1: 6,
        y1: 4,
    };
    canvas(&mut px, w, h).fill_except(0x123456, Some(Covered::new(area, [0.0; 4])));
    for y in 0..h {
        for x in 0..w {
            let inside = (2..6).contains(&x) && (1..4).contains(&y);
            let want = if inside { 7 } else { 0xff12_3456 };
            assert_eq!(px[y * w + x], want, "({x}, {y})");
        }
    }
    // With nothing to skip, same as `fill`.
    canvas(&mut px, w, h).fill_except(0x123456, None);
    assert!(px.iter().all(|&p| p == 0xff12_3456));
}

#[test]
fn layered_fill_matches_filling_then_drawing_each_rect() {
    let rect = |x0, y0, x1, y1| IRect { x0, y0, x1, y1 };
    let rects = [
        (rect(1, 1, 4, 6), 0xff11_1111),
        // Overlaps the previous one; alpha is not `0xff`.
        (rect(3, 0, 9, 3), 0x0022_2222),
        // Off canvas.
        (rect(-5, 5, 30, 40), 0xff33_3333),
        // Empty, and entirely outside.
        (rect(4, 4, 4, 6), 0xff44_4444),
        (rect(-8, 0, 0, 7), 0xff55_5555),
    ];
    // Stride exceeds width; `short` drops the last row's padding.
    let (w, h, stride) = (9, 7, 12);
    for (count, short) in [(5, false), (5, true), (1, false), (0, false)] {
        let len = stride * h - if short { stride - w } else { 0 };
        let rects = &rects[..count];
        let mut want = vec![7; len];
        let mut c = Canvas::new(&mut want, w, h, stride);
        c.fill(0x123456);
        for &(area, color) in rects {
            c.rect(area, color | 0xff00_0000, ALL, None, None);
        }
        let mut got = vec![7; len];
        let mut c = Canvas::new(&mut got, w, h, stride);
        c.fill_layered(0x123456, rects);
        assert_eq!(got, want, "{count} rects, short = {short}");
    }
    canvas(&mut [], 0, 4).fill_layered(0x123456, &rects);
}

#[test]
fn shadows_blend_their_flat_parts_as_each_pixel_would() {
    // Wide enough for spans worth batching on every target.
    let (w, h) = (320, 48);
    let areas = [
        IRect::new(2, 3, 300, 30),
        IRect::new(-5, -4, 290, 25),
        IRect::new(0, 0, 320, 48),
    ];
    let holes = [None, Some(Covered::new(IRect::new(6, 8, 22, 26), [4.0; 4]))];
    for (alpha, area, radius, blur, covered) in (areas.into_iter())
        .flat_map(|a| [0.0, 8.0].map(|r| (a, r)))
        .flat_map(|(a, r)| [1.0, 6.0].map(|b| (a, r, b)))
        .flat_map(|(a, r, b)| holes.map(|c| (a, r, b, c)))
        .flat_map(|(a, r, b, c)| [false, true].map(|alpha| (alpha, a, r, b, c)))
    {
        let shadow = |px: &mut [u32], clip: IRect| {
            let mut c = canvas(px, w, h);
            c.alpha = alpha;
            c.shadow(area, [radius; 4], blur, 0x8012_3456, clip, covered);
        };
        // In columns narrower than a span worth batching, each pixel blends on its own.
        let mut want = vec![0xff20_4060u32; w * h];
        for x in (0..w as i32).step_by(8) {
            shadow(&mut want, IRect::new(x, 0, 8, h as i32));
        }
        let mut got = vec![0xff20_4060u32; w * h];
        shadow(&mut got, ALL);
        let case = format!("alpha {alpha}, {area:?}, radius {radius}, blur {blur}, {covered:?}");
        assert!(got == want, "{case}");
    }
}
