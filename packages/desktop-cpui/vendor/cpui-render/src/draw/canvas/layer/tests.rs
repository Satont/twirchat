//! Tests of captures, restores, card layers and checkerboards.

use super::super::IRect;
use crate::draw::canvas::Canvas;

fn canvas(px: &mut [u32], w: usize, h: usize) -> Canvas<'_> {
    Canvas::new(px, w, h, w)
}

#[test]
fn a_card_layer_fades_and_scales_as_a_whole() {
    // White at half opacity over black: every pixel is the same grey, none shows more black.
    let mut px = vec![0xff00_0000; 8 * 8];
    let area = IRect::new(0, 0, 8, 8);
    let layer = vec![0xffff_ffff; 64];
    canvas(&mut px, 8, 8).blend_layer(area, &layer, 0.5, 1.0, 0.0, &mut Default::default());
    assert!(px.iter().all(|&p| p == px[0]), "{px:x?}");
    assert!(((px[0] >> 16) & 0xff).abs_diff(128) <= 1, "{:x}", px[0]);

    // Halved about the center: white in the middle, the edges keep the black.
    let mut px = vec![0xff00_0000; 8 * 8];
    canvas(&mut px, 8, 8).blend_layer(area, &layer, 1.0, 0.5, 0.0, &mut Default::default());
    assert_eq!(px[0], 0xff00_0000);
    assert_eq!(px[3 * 8 + 3], 0xffff_ffff);
    assert_eq!(px[7 * 8 + 7], 0xff00_0000);

    // A copy reaching outside is cut to the canvas.
    let mut px = vec![0xff00_0000; 4];
    let mut under = Vec::new();
    let copied = canvas(&mut px, 2, 2).copy_into(IRect::new(-5, -5, 20, 20), &mut under);
    assert_eq!((copied, under.len()), (IRect::new(0, 0, 2, 2), 4));
}

/// Blends pixel by pixel with bilinear samples, independently of `Canvas::blend_layer`.
fn reference_layer(
    (w, h): (usize, usize),
    under: u32,
    layer: &[u32],
    (opacity, scale, radius): (f32, f32, f32),
) -> Vec<u32> {
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (hw, hh, r) = (cx * scale, cy * scale, radius * scale);
    let channel = |p: u32, shift: u32| (p >> shift) & 0xff;
    let mut out = vec![under; w * h];
    for y in 0..h {
        let py = (y as f32 + 0.5 - cy).abs();
        let sy = (cy + (y as f32 + 0.5 - cy) / scale - 0.5).clamp(0.0, (h - 1) as f32);
        let (y0, fy) = (sy.floor() as usize, ((sy - sy.floor()) * 256.0) as u32);
        let y1 = (y0 + 1).min(h - 1);
        for x in 0..w {
            let px = (x as f32 + 0.5 - cx).abs();
            if px > hw + 1.0 || py > hh + 1.0 {
                continue;
            }
            let qx = px - (hw - r);
            let qy = py - (hh - r);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let a = (opacity * (0.5 - d).clamp(0.0, 1.0) * 256.0).round() as u32;
            let sx = (cx + (x as f32 + 0.5 - cx) / scale - 0.5).clamp(0.0, (w - 1) as f32);
            let (x0, fx) = (sx.floor() as usize, ((sx - sx.floor()) * 256.0) as u32);
            let x1 = (x0 + 1).min(w - 1);
            let ch = |shift: u32| {
                let c = |px: usize, py: usize| channel(layer[py * w + px], shift);
                let top = c(x0, y0) * (256 - fx) + c(x1, y0) * fx;
                let bottom = c(x0, y1) * (256 - fx) + c(x1, y1) * fx;
                let s = (top * (256 - fy) + bottom * fy) >> 16;
                let d = channel(under, shift);
                ((d * (256 - a) + s * a) >> 8) << shift
            };
            out[y * w + x] = 0xff00_0000 | ch(16) | ch(8) | ch(0);
        }
    }
    out
}

#[test]
fn card_layers_match_the_pixel_by_pixel_result() {
    let (w, h) = (41usize, 29usize);
    let under = 0xff20_3040u32;
    let layer: Vec<u32> = (0..w * h)
        .map(|i| 0xff00_0000 | ((i as u32 * 7) & 0xff) << 16 | ((i as u32 * 13) & 0xff) << 8 | 0x55)
        .collect();
    let area = IRect::new(0, 0, w as i32, h as i32);
    for opacity in [0.0, 0.25, 0.6, 1.0] {
        for scale in [0.5, 0.9, 0.97, 1.0] {
            for radius in [0.0, 3.0, 8.0, 14.0] {
                let mut px = vec![under; w * h];
                canvas(&mut px, w, h).blend_layer(
                    area,
                    &layer,
                    opacity,
                    scale,
                    radius,
                    &mut Default::default(),
                );
                let expected = reference_layer((w, h), under, &layer, (opacity, scale, radius));
                // Scaling rounds twice, vertically then horizontally.
                let tolerance = if scale == 1.0 { 0 } else { 2 };
                for (i, (&got, &want)) in px.iter().zip(&expected).enumerate() {
                    for shift in [16, 8, 0] {
                        let (g, e) = ((got >> shift) & 0xff, (want >> shift) & 0xff);
                        assert!(
                            g.abs_diff(e) <= tolerance,
                            "pixel {i}: {got:x} vs {want:x}, {opacity} {scale} {radius}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn card_layers_write_only_the_damaged_region() {
    let (w, h) = (12usize, 10usize);
    let area = IRect::new(0, 0, w as i32, h as i32);
    let layer = vec![0xffff_ffff; w * h];
    let mut whole = vec![0xff00_0000; w * h];
    canvas(&mut whole, w, h).blend_layer(area, &layer, 0.8, 0.9, 3.0, &mut Default::default());

    let region = IRect::new(3, 2, 5, 4);
    let mut part = vec![0xff00_0000; w * h];
    canvas(&mut part, w, h).limited(region).blend_layer(
        area,
        &layer,
        0.8,
        0.9,
        3.0,
        &mut Default::default(),
    );
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let i = y as usize * w + x as usize;
            let inside = region.intersect(IRect::new(x, y, 1, 1)) == IRect::new(x, y, 1, 1);
            let want = if inside { whole[i] } else { 0xff00_0000 };
            assert_eq!(part[i], want, "({x}, {y})");
        }
    }
}

#[test]
fn pasting_clips_to_the_canvas() {
    // Rows of a 3 × 2 copy at (-1, 1): only the first row's last two pixels land on 2 × 2.
    let mut px = vec![0; 4];
    canvas(&mut px, 2, 2).paste(IRect::new(-1, 1, 3, 2), &[1, 2, 3, 4, 5, 6]);
    assert_eq!(px, [0, 0, 2, 3]);
    // Tinted pastes clip too, and an area wholly outside writes nothing.
    let mut px = vec![0; 4];
    let mut c = canvas(&mut px, 2, 2);
    c.paste_tinted(IRect::new(1, -1, 2, 2), &[0xff00_0000; 4], 0x80ff_ffff);
    c.paste(IRect::new(5, 5, 1, 1), &[9]);
    assert_eq!(px[0], 0);
    assert_ne!(px[1], 0);
    assert_eq!(px[2..], [0, 0]);
}

#[test]
fn tinting_a_capture_keeps_the_alpha() {
    // Half-transparent pixels tinted by an opaque color move toward opaque, as over a backdrop.
    let alpha_of = |px: &[u32]| px.iter().map(|p| p >> 24).collect::<Vec<_>>();
    let mut px = vec![0x4020_4060; 2];
    {
        let mut c = canvas(&mut px, 2, 1);
        c.alpha = true;
        c.paste_tinted(IRect::new(0, 0, 2, 1), &[0x4020_4060; 2], 0x80ff_ffff);
    }
    assert_eq!(alpha_of(&px), [0x9f, 0x9f]);
    // Opaque pixels stay opaque whatever the tint.
    {
        let mut c = canvas(&mut px, 2, 1);
        c.alpha = true;
        c.paste_tinted(IRect::new(0, 0, 2, 1), &[0xff20_4060; 2], 0x80ff_ffff);
    }
    assert_eq!(alpha_of(&px), [0xff, 0xff]);
}

#[test]
fn checkers_alternate_cell_by_cell() {
    let (a, b) = (0xff11_1111, 0xff22_2222);
    let mut px = vec![0; 6 * 4];
    let mut c = canvas(&mut px, 6, 4);
    c.checker(IRect::new(-1, 0, 7, 4), 2, (a, b), IRect::new(0, 0, 5, 4));
    // Cells start at x = -1, so column 0 is the second half of a first-color cell.
    let row = |y: usize| px[y * 6..y * 6 + 6].to_vec();
    assert_eq!(row(0), [a, b, b, a, a, 0]);
    assert_eq!(row(1), [a, b, b, a, a, 0]);
    assert_eq!(row(2), [b, a, a, b, b, 0]);
    assert_eq!(row(3), [b, a, a, b, b, 0]);
}

#[test]
fn a_checker_cell_wider_than_any_canvas_fills_what_shows_of_it() {
    let first = 0xff11_1111;
    let clip = IRect::new(2, 1, 5, 4);
    for cell in [1 << 31, usize::MAX] {
        let mut pixels = vec![0; 8 * 6];
        let area = IRect::new(-9, -9, 24, 24);
        canvas(&mut pixels, 8, 6).checker(area, cell, (first, 0xff22_2222), clip);
        for (i, &pixel) in pixels.iter().enumerate() {
            let (x, y) = ((i % 8) as i32, (i / 8) as i32);
            let shown = (clip.x0..clip.x1).contains(&x) && (clip.y0..clip.y1).contains(&y);
            assert_eq!(
                pixel,
                if shown { first } else { 0 },
                "cell {cell}, ({x}, {y})"
            );
        }
    }
}
