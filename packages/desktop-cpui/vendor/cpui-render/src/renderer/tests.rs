//! Tests of `Renderer`.

use std::path::PathBuf;

use super::*;
use crate::text::{self, FontStyle};
use crate::{Capture, ColorStop, FillRule, FontSpec, FontWeight, FontWeights, GradientShape};
use crate::{DesktopAntialias, DesktopTextSettings};
#[cfg(target_os = "macos")]
use crate::{FontKind, FontStack};
use crate::{LineCap, Path, Stroke};
use crate::{StrokeStyle, SubpixelOrder};

/// Returns the default fonts with `ui` and `mono` set.
fn fonts(ui: &[FontSpec], mono: &[FontSpec]) -> FontSet {
    FontSet {
        ui: ui.to_vec(),
        mono: mono.to_vec(),
        ..FontSet::default()
    }
}

/// Draws `c` in `font` and returns the mean ink x of its upper and lower halves.
#[cfg(target_os = "macos")]
fn lean(font: &str, italic: bool, c: char) -> (f32, f32) {
    let spec = FontSpec::Path(font.into());
    let black = Color::hex(0x000000);
    let mono = std::slice::from_ref(&spec);
    let mut renderer = Renderer::offscreen_with(40.0, 40.0, 1.0, black, &fonts(&[], mono)).unwrap();
    renderer.draw(|frame| {
        let all = frame.bounds();
        let style = FontStyle {
            step: 0,
            italic,
            tabular: false,
            spacing: 0,
        };
        let text = c.to_string();
        frame.text(
            Font {
                weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                italic: style.italic,
                ..Font::mono(30.0)
            },
            (5.0, 32.0),
            &text,
            Color::hex(0xffffff),
            all,
        );
    });
    let image = renderer.snapshot().unwrap();
    let w = image.width as usize;
    let mean_x = |rows: std::ops::Range<usize>| {
        let (mut sum, mut n) = (0.0, 0.0);
        for y in rows {
            for x in 0..w {
                let ink = (image.pixels[y * w + x] & 0xff) as f32;
                sum += ink * x as f32;
                n += ink;
            }
        }
        sum / n
    };
    (mean_x(6..18), mean_x(18..30))
}

#[test]
fn zooming_and_back_restores_the_scale_exactly() {
    let mut renderer = Renderer::offscreen(20.0, 10.0, 1.5, Color::hex(0x000000)).unwrap();
    renderer.set_zoom(0.9);
    renderer.set_zoom(1.0);
    assert_eq!(renderer.scale(), 1.5);
}

#[test]
fn opacity_fades_everything_drawn_inside_it() {
    let mut renderer = Renderer::offscreen(20.0, 10.0, 1.0, Color::hex(0x000000)).unwrap();
    renderer.draw(|frame| {
        frame.with_opacity(0.5, |frame| {
            frame.rect(Rect::new(0.0, 0.0, 10.0, 10.0), Color::hex(0xffffff));
            // Nested opacities multiply.
            frame.with_opacity(0.5, |frame| {
                frame.rect(Rect::new(10.0, 0.0, 10.0, 10.0), Color::hex(0xffffff));
            });
        });
    });
    let image = renderer.snapshot().unwrap();
    let red = |x: usize| image.pixels[5 * 20 + x] & 0xff;
    assert!((126..=129).contains(&red(5)), "{}", red(5));
    assert!((62..=66).contains(&red(15)), "{}", red(15));
}

#[test]
fn gradients_follow_their_shape_blend_premultiplied_and_dither() {
    let stop = |hex: u32, alpha: f32, at: f32| ColorStop::new(Color::hex(hex).alpha(alpha), at);
    let draw = |path: bool| {
        let mut renderer = Renderer::offscreen(100.0, 60.0, 1.0, Color::hex(0x000000)).unwrap();
        renderer.draw(|frame| {
            let all = frame.bounds();
            let across = GradientShape::Linear(90.0);
            // Toward a transparent blue: the middle is half red, with no blue.
            let fade = [stop(0xff0000, 1.0, 0.0), stop(0x0000ff, 0.0, 1.0)];
            let top = Rect::new(0.0, 0.0, 100.0, 20.0);
            if path {
                let mut square = Path::new();
                square.move_to(0.0, 0.0).line_to(100.0, 0.0).line_to(100.0, 20.0);
                square.line_to(0.0, 20.0).close();
                frame.fill_path_gradient(&square, FillRule::NonZero, across, &fade, top, all);
            } else {
                frame.fill_gradient(top, 0.0, across, &fade, all);
            }
            let glow = [stop(0xffffff, 1.0, 0.0), stop(0x000000, 1.0, 1.0)];
            let middle = Rect::new(0.0, 20.0, 100.0, 20.0);
            frame.fill_gradient(middle, 0.0, GradientShape::Radial, &glow, all);
            // Up two levels and back down: in between, neighbors differ by a level.
            let faint = [
                stop(0, 1.0, 0.0),
                stop(0x020202, 1.0, 0.5),
                stop(0, 1.0, 1.0),
            ];
            let bottom = Rect::new(0.0, 40.0, 100.0, 20.0);
            frame.fill_gradient(bottom, 0.0, across, &faint, all);
        });
        renderer.snapshot().unwrap().pixels.clone()
    };
    let px = draw(false);
    let (red, blue) = (|p: u32| (p >> 16) & 0xff, |p: u32| p & 0xff);
    assert!(red(px[10 * 100]) > 250 && red(px[10 * 100 + 99]) < 5);
    assert!((120..=135).contains(&red(px[10 * 100 + 50])) && blue(px[10 * 100 + 50]) == 0);
    // Brightest at the center, darkest toward the corners (linear sRGB keeps the low-end falloff
    // lifted compared to raw sRGB interpolation).
    assert!(blue(px[30 * 100 + 50]) > 240 && blue(px[20 * 100]) < 60);
    assert_eq!(blue(px[50 * 100 + 50]), 2);
    let block: Vec<u32> = (44..48)
        .flat_map(|y| (10..14).map(move |x| y * 100 + x))
        .map(|i| blue(px[i]))
        .collect();
    assert!(block.contains(&0) && block.contains(&1));
    // A path filled with a gradient matches the rectangle.
    assert_eq!(draw(true), px);
}

#[test]
fn a_blended_capture_matches_on_a_canvas_that_keeps_alpha() {
    let background = 0xf4f4f5;
    let paint = |renderer: &mut Renderer| {
        renderer.draw(|frame| {
            let card = Rect::new(8.0, 8.0, 60.0, 30.0);
            frame.rounded(card, 8.0, Color::hex(0x2563eb));
            let mut saved = Capture::default();
            frame.capture_into(card, &mut saved);
            frame.blend(&saved, 8.0, 0.5, 0.9);
        });
    };
    let mut opaque = Renderer::offscreen(80.0, 50.0, 1.0, Color::hex(background)).unwrap();
    paint(&mut opaque);
    let mut clear = Renderer::offscreen(80.0, 50.0, 1.0, Color::hex(background)).unwrap();
    clear.set_transparent(true);
    paint(&mut clear);

    // What the premultiplied pixel shows over the background.
    let composited = |pm: u32, shift: u32| {
        let (alpha, color) = (pm >> 24, (pm >> shift) & 0xff);
        color + ((255 - alpha) * ((background >> shift) & 0xff) + 127) / 255
    };
    let (kept, drawn) = (clear.snapshot().unwrap(), opaque.snapshot().unwrap());
    for (i, (&pm, &drawn)) in kept.pixels.iter().zip(&drawn.pixels).enumerate() {
        for shift in [0, 8, 16] {
            // Off by up to 3 at the edges: each interpolation rounds, and the premultiplied
            // result rounds again when composited.
            assert!(
                composited(pm, shift).abs_diff((drawn >> shift) & 0xff) <= 3,
                "pixel {i}: {pm:08x} over the background, not {drawn:08x}"
            );
        }
    }
}

#[test]
fn bold_is_heavier_and_not_narrower() {
    // Both the Latin UI font and the CJK fallback get heavier; Latin also gets wider.
    for c in ['H', '中'] {
        let ink = |bold: bool| {
            let mut renderer = Renderer::offscreen(60.0, 40.0, 1.0, Color::hex(0x000000)).unwrap();
            let mut advance = 0.0;
            renderer.draw(|frame| {
                let all = frame.bounds();
                let style = FontStyle {
                    step: if bold { 3 } else { 0 },
                    italic: false,
                    tabular: false,
                    spacing: 0,
                };
                advance = frame.advance(
                    Font {
                        weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                        italic: style.italic,
                        ..Font::ui(30.0)
                    },
                    c,
                );
                let text = c.to_string();
                frame.text(
                    Font {
                        weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                        italic: style.italic,
                        ..Font::ui(30.0)
                    },
                    (5.0, 32.0),
                    &text,
                    Color::hex(0xffffff),
                    all,
                );
            });
            let image = renderer.snapshot().unwrap();
            let sum: u32 = image.pixels.iter().map(|p| p & 0xff).sum();
            (sum, advance)
        };
        let (regular, regular_advance) = ink(false);
        let (bold, bold_advance) = ink(true);
        assert!(
            bold as f32 > regular as f32 * 1.15,
            "{c}：{regular} → {bold}"
        );
        assert!(bold_advance >= regular_advance, "{c}");
        if c.is_ascii() {
            assert!(bold_advance > regular_advance, "{c}");
        }
    }
}

/// Includes composite glyphs such as `i` and `j`. `JetBrains Mono` is checked only if installed.
#[test]
fn faux_bold_thickens_every_letter() {
    let black = Color::hex(0x000000);
    let check = |ui: &[FontSpec]| {
        for c in ('a'..='z').chain('A'..='Z').chain('0'..='9') {
            let ink = |bold: bool| {
                let mut renderer =
                    Renderer::offscreen_with(60.0, 50.0, 2.0, black, &fonts(ui, &[])).unwrap();
                renderer.draw(|frame| {
                    let all = frame.bounds();
                    let style = FontStyle {
                        step: if bold { 3 } else { 0 },
                        italic: false,
                        tabular: false,
                        spacing: 0,
                    };
                    let text = c.to_string();
                    let white = Color::hex(0xffffff);
                    frame.text(
                        Font {
                            weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                            italic: style.italic,
                            ..Font::ui(30.0)
                        },
                        (5.0, 35.0),
                        &text,
                        white,
                        all,
                    );
                });
                let image = renderer.snapshot().unwrap();
                image.pixels.iter().map(|p| p & 0xff).sum::<u32>()
            };
            let (regular, bold) = (ink(false), ink(true));
            assert!(
                bold as f32 > regular as f32 * 1.1,
                "{ui:?} {c}：{regular} → {bold}"
            );
        }
    };
    check(&[]);
    let jetbrains = FontSpec::Name("JetBrains Mono".into());
    if jetbrains.resolve().is_some() {
        check(std::slice::from_ref(&jetbrains));
    }
}

#[test]
#[cfg(target_os = "macos")]
fn fonts_without_italics_are_slanted_to_the_right() {
    let monaco = "/System/Library/Fonts/Monaco.ttf";
    let (top, bottom) = lean(monaco, false, '|');
    assert!(
        (top - bottom).abs() < 0.5,
        "upright is vertical: {top} {bottom}"
    );
    let (top, bottom) = lean(monaco, true, '|');
    assert!(top > bottom + 1.0, "italic slants right: {top} {bottom}");
    // CJK from the fallback font slants too.
    let (upright_top, upright_bottom) = lean(monaco, false, '中');
    let (top, bottom) = lean(monaco, true, '中');
    assert!(
        top - bottom > upright_top - upright_bottom + 1.0,
        "Chinese slants right too: {top} {bottom}"
    );
}

#[test]
fn cached_strokes_look_the_same_as_direct_ones() {
    use std::f32::consts::PI;
    // Icons whole pixels apart share a mask and match direct stroking.
    let icon = |x: f32| {
        [
            Stroke::Circle(x + 6.0, 7.3, 4.5),
            Stroke::Arc(x + 6.0, 7.3, 2.0, 0.0, 1.75 * PI),
            Stroke::Line(x + 1.0, 13.3, x + 11.0, 13.3),
        ]
    };
    let color = Color::hex(0xffcc00).alpha(0.8);
    let background = Color::hex(0x202020);
    let mut renderer = Renderer::offscreen(40.0, 20.0, 2.0, background).unwrap();
    for _ in 0..2 {
        renderer.draw(|frame| {
            let all = frame.bounds();
            frame.stroke(&icon(2.25), 1.25, color, all);
            frame.stroke(&icon(22.25), 1.25, color, all);
        });
    }
    let image = renderer.snapshot().unwrap();

    let (w, h) = (image.width as usize, image.height as usize);
    let mut px = vec![0; w * h];
    let mut canvas = Canvas::new(&mut px, w, h, w);
    canvas.fill(background.argb());
    let all = IRect::new(0, 0, w as i32, h as i32);
    let mut scratch = crate::vector::VectorScratch::default();
    for x in [2.25, 22.25] {
        canvas.stroke(&icon(x), 1.25, 2.0, (0, 0), color.argb(), all, &mut scratch);
    }
    assert!(image.pixels == px);
}

#[test]
fn paths_too_long_to_dash_stroke_solid() {
    let mut renderer = Renderer::offscreen(20.0, 20.0, 1.0, Color::hex(0x000000)).unwrap();
    renderer.draw(|frame| {
        let clip = frame.bounds();
        let dashes = [4.0, 4.0];
        for (y, end) in [(5.0, 20.0), (15.0, 1e6)] {
            let mut path = Path::new();
            path.move_to(0.0, y).line_to(end, y);
            let style = StrokeStyle::new(2.0).dash(&dashes, 0.0);
            frame.stroke_path(&path, style, Color::hex(0xffffff), clip);
        }
    });
    let image = renderer.snapshot().unwrap();
    // The first gap, x 4–8.
    assert_eq!(image.pixels[5 * 20 + 6], 0xff00_0000);
    assert_eq!(image.pixels[15 * 20 + 6], 0xffff_ffff);
}

#[test]
fn paths_of_no_length_draw_their_caps() {
    let mut renderer = Renderer::offscreen(30.0, 20.0, 1.0, Color::hex(0x000000)).unwrap();
    renderer.draw(|frame| {
        let clip = frame.bounds();
        let dashes = [4.0, 4.0];
        let round = StrokeStyle::new(4.0).cap(LineCap::Round);
        let styles = [round, StrokeStyle::new(4.0), round.dash(&dashes, 0.0)];
        for (x, style) in [5.0, 15.0, 25.0].into_iter().zip(styles) {
            let mut path = Path::new();
            path.move_to(x, 5.0).line_to(x, 5.0);
            // A subpath beside the point, which stays as it is.
            path.move_to(x - 2.0, 15.0).line_to(x + 2.0, 15.0);
            frame.stroke_path(&path, style, Color::hex(0xffffff), clip);
        }
    });
    let image = renderer.snapshot().unwrap();
    let at = |x: usize, y: usize| image.pixels[y * 30 + x];
    // Round caps make a dot, solid or dashed; butt caps nothing.
    assert_eq!(
        [at(5, 5), at(15, 5), at(25, 5)],
        [0xffff_ffff, 0xff00_0000, 0xffff_ffff]
    );
    assert_eq!(at(5, 15), 0xffff_ffff);
}

#[test]
fn nothing_is_drawn_outside_within() {
    let mut renderer = Renderer::offscreen(40.0, 40.0, 1.0, Color::hex(0x000000))
        .expect("the test machine has system fonts");
    let clip = Rect::new(10.0, 10.0, 20.0, 20.0);
    renderer.draw(|frame| {
        frame.within(clip, |frame| {
            // Every call passes a clip larger than the `within` area.
            let all = frame.bounds();
            frame.rect_clipped(all, 0.0, Color::hex(0xffffff), all);
            frame.rect_clipped(all, 4.0, Color::hex(0xffffff), all);
            let line = [Stroke::Line(0.0, 20.0, 40.0, 20.0)];
            frame.stroke(&line, 2.0, Color::hex(0xffffff), all);
            frame.text(
                Font::ui(30.0),
                (0.0, 35.0),
                "WWW",
                Color::hex(0xffffff),
                all,
            );
            // A nested `within` cannot grow.
            frame.within(all, |frame| frame.rect(all, Color::hex(0xffffff)));
        });
        frame.rect(Rect::new(0.0, 0.0, 2.0, 2.0), Color::hex(0xff0000));
    });

    let image = renderer.snapshot().unwrap();
    let at = |x: u32, y: u32| image.pixels[(y * image.width + x) as usize] & 0xff_ffff;
    assert_eq!(at(0, 0), 0xff0000);
    for (x, y) in [(5, 20), (35, 20), (20, 5), (20, 35), (9, 9), (30, 30)] {
        assert_eq!(at(x, y), 0, "({x}, {y}) is outside the clip");
    }
    assert_eq!(at(20, 20), 0xffffff);
}

#[cfg(target_os = "macos")]
#[test]
fn system_outline_glyphs_sit_on_the_baseline() {
    // `中` spans about 0.82 em above to 0.11 em below the baseline, `一` 0.33 to 0.40 em above.
    let file = FontSpec::Name("苹方-简".into()).resolve().unwrap();
    let face = text::font::Face::open(&file).unwrap();
    let Some(system) = &face.system else {
        return; // Older macOS PingFang is read here.
    };
    let zhong = system.fill(face.glyph('中'), 100.0, 0.0, (0.0, 1.0), 0.0).unwrap();
    assert!((80..=84).contains(&zhong.top), "{}", zhong.top);
    assert!((92..=96).contains(&zhong.height), "{}", zhong.height);
    let yi = system.fill(face.glyph('一'), 100.0, 0.0, (0.0, 1.0), 0.0).unwrap();
    assert!((40..=41).contains(&yi.top), "{}", yi.top);
    assert!(system.fill(face.glyph(' '), 100.0, 0.0, (0.0, 1.0), 0.0).is_none());
    // Stroke interiors are solid.
    assert!(zhong.data.iter().any(|&a| a > 250));
}

#[cfg(target_os = "macos")]
#[test]
fn pingfang_draws_as_the_ui_font() {
    // PingFang draws even though its glyphs are only in `hvgl`.
    let ui = FontSpec::Name("苹方-简".into());
    assert_eq!(ui.check(), Ok(()));
    let mut renderer = Renderer::offscreen_with(80.0, 40.0, 1.0, Color::hex(0), &fonts(&[ui], &[]))
        .expect("the test machine has system fonts");
    renderer.draw(|frame| {
        let all = frame.bounds();
        frame.text(
            Font::ui(24.0),
            (4.0, 30.0),
            "中文",
            Color::hex(0xffffff),
            all,
        );
    });
    let image = renderer.snapshot().unwrap();
    let lit = image.pixels.iter().filter(|&&p| p & 0xff_ffff != 0).count();
    assert!(lit > 100, "only {lit} pixels are colored");
}

/// CJK is rasterized once across subpixel positions, Latin once per position.
#[test]
fn cjk_glyphs_are_rasterized_once_across_subpixel_positions() {
    let mut renderer = Renderer::offscreen(80.0, 30.0, 2.0, Color::hex(0)).unwrap();
    let mut cached_after = |text: &str| {
        renderer.draw(|frame| {
            let all = frame.bounds();
            for k in 0..4 {
                let x = 2.0 + k as f32 * 10.0 + k as f32 * 0.125;
                frame.text(Font::ui(16.0), (x, 20.0), text, Color::hex(0xffffff), all);
            }
        });
        renderer.fonts.0.borrow().cached()
    };
    let before = cached_after("");
    assert_eq!(cached_after("中") - before, 1);
    assert!(cached_after("W") - before > 2);
}

#[test]
fn base_rects_look_the_same_declared_or_not() {
    let new = || Renderer::offscreen(20.0, 10.0, 2.0, Color::hex(0x101010)).unwrap();
    // Draws `base` plus a rectangle on top, declaring `declared` if given.
    let draw = |declared: Option<&[(Rect, Color)]>, base: &[(Rect, Color)]| {
        let mut renderer = new();
        if let Some(rects) = declared {
            renderer.base_next_frame(rects);
        }
        renderer.draw(|frame| {
            frame.base(base);
            frame.rect(Rect::new(4.0, 4.0, 8.0, 2.0), Color::hex(0xffffff));
        });
        renderer.snapshot().unwrap().pixels.clone()
    };
    let base = [
        (Rect::new(0.0, 0.0, 6.5, 10.0), Color::hex(0x112233)),
        (Rect::new(5.0, 2.0, 15.0, 6.0), Color::hex(0x445566)),
    ];
    let plain = draw(None, &base);
    assert_eq!(plain[0] & 0xff_ffff, 0x112233);
    assert_eq!(plain[2 * 40 + 39] & 0xff_ffff, 0x101010);
    assert_eq!(plain[5 * 40 + 39] & 0xff_ffff, 0x445566);
    assert_eq!(draw(Some(&base), &base), plain);
    // A mismatch leaves no trace of the declared rectangles.
    let other = [(Rect::new(0.0, 0.0, 20.0, 10.0), Color::hex(0xff0000))];
    assert_eq!(draw(Some(&other), &base), plain);
    // Translucent colors are not declared.
    let sheer = [base[0], (base[1].0, base[1].1.alpha(0.5))];
    assert_eq!(draw(Some(&sheer), &sheer), draw(None, &sheer));
}

#[test]
fn declared_base_rects_are_painted_for_one_frame_only() {
    let mut renderer = Renderer::offscreen(20.0, 10.0, 2.0, Color::hex(0x101010)).unwrap();
    let colors = |renderer: &Renderer| {
        let px = &renderer.snapshot().unwrap().pixels;
        (px[0] & 0xff_ffff, px[px.len() - 1] & 0xff_ffff)
    };
    // Declared rectangles are drawn even if `paint` draws nothing.
    renderer.base_next_frame(&[(Rect::new(0.0, 0.0, 6.0, 10.0), Color::hex(0x112233))]);
    renderer.draw(|_| {});
    assert_eq!(colors(&renderer), (0x112233, 0x101010));
    // A declaration lasts one frame.
    renderer.draw(|_| {});
    assert_eq!(colors(&renderer), (0x101010, 0x101010));
}

#[test]
fn scaled_pixels_take_the_nearest_source_pixel() {
    // Red, green, blue and white, scaled to 8 × 8.
    let rgba = [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 0, 255, 255, 255, 255, 255, 255,
    ];
    let mut renderer = Renderer::offscreen(12.0, 12.0, 1.0, Color::hex(0x000000)).unwrap();
    renderer.draw(|frame| {
        let clip = Rect::new(0.0, 0.0, 12.0, 9.0);
        frame.pixels_scaled(Rect::new(2.0, 2.0, 8.0, 8.0), 2, 2, &rgba, clip);
    });
    let image = renderer.snapshot().unwrap();
    let at = |x: usize, y: usize| image.pixels[y * image.width as usize + x] & 0xff_ffff;
    assert_eq!((at(2, 2), at(5, 5)), (0xff0000, 0xff0000));
    assert_eq!((at(6, 2), at(9, 5)), (0x00ff00, 0x00ff00));
    assert_eq!((at(2, 6), at(5, 8)), (0x0000ff, 0x0000ff));
    assert_eq!(at(9, 8), 0xffffff);
    assert_eq!((at(1, 2), at(10, 2), at(5, 9)), (0, 0, 0));
}

/// Boundaries stay exact when scaling tens of thousands of pixels wide.
#[test]
fn scaled_pixels_stay_aligned_far_from_the_left_edge() {
    // The green to blue boundary falls at pixel 60000.
    let rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255];
    let mut renderer = Renderer::offscreen(8.0, 1.0, 1.0, Color::hex(0x000000)).unwrap();
    renderer.draw(|frame| {
        let rect = Rect::new(-59_996.0, 0.0, 90_000.0, 1.0);
        frame.pixels_scaled(rect, 3, 1, &rgba, Rect::new(0.0, 0.0, 8.0, 1.0));
    });
    let image = renderer.snapshot().unwrap();
    let row: Vec<u32> = image.pixels[..8].iter().map(|p| p & 0xff_ffff).collect();
    assert_eq!(row[..4], [0x00ff00; 4]);
    assert_eq!(row[4..], [0x0000ff; 4]);
}

/// A hinted monospaced font of this platform, if present.
fn hinted_font() -> Option<FontSpec> {
    let path = if cfg!(target_os = "macos") {
        PathBuf::from("/System/Library/Fonts/Supplemental/Andale Mono.ttf")
    } else if cfg!(windows) {
        text::font_path::windows_fonts().join("consola.ttf")
    } else {
        PathBuf::from("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf")
    };
    path.is_file().then_some(FontSpec::Path(path))
}

/// Hinting leaves fewer partial pixels at whole and fractional sizes while keeping advances.
#[test]
fn hinting_sharpens_horizontal_stems_and_keeps_advances() {
    let Some(font) = hinted_font() else {
        return;
    };
    // Returns the end x, the ink's total distance from empty or full (lower is sharper) and the
    // pixels.
    let draw = |hinting: bool, size: f32| {
        let black = Color::hex(0x000000);
        let mut renderer = Renderer::offscreen_with(
            160.0,
            32.0,
            1.0,
            black,
            &fonts(&[], std::slice::from_ref(&font)),
        )
        .unwrap()
        .with_hinting(hinting);
        let mut end = 0.0;
        renderer.draw(|frame| {
            let (all, white) = (frame.bounds(), Color::hex(0xffffff));
            end = frame.text(Font::mono(size), (4.0, 22.0), "EFHLTZ=_-+", white, all);
        });
        let image = renderer.snapshot().unwrap();
        let ink = |p: &u32| (p & 0xff).min(255 - (p & 0xff));
        (
            end,
            image.pixels.iter().map(ink).sum::<u32>(),
            image.pixels.clone(),
        )
    };
    // Whole pixel sizes run font instructions to sharpen stems while keeping advances; fractional
    // physical sizes stay unhinted so autohinter rounding does not soften stems or distort CJK.
    let (plain_end, plain, _) = draw(false, 13.0);
    let (hinted_end, hinted, _) = draw(true, 13.0);
    assert_eq!(hinted_end, plain_end);
    assert!(
        (hinted as f32) < plain as f32 * 0.9,
        "unhinted {plain}, hinted {hinted}"
    );

    let (frac_plain_end, _, frac_plain_px) = draw(false, 17.5);
    let (frac_hinted_end, _, frac_hinted_px) = draw(true, 17.5);
    assert_eq!(frac_hinted_end, frac_plain_end);
    assert_eq!(frac_hinted_px, frac_plain_px);
}

#[test]
fn text_contrast_adjusts_ink_weight_and_updates_cached_glyphs() {
    let mut renderer = Renderer::offscreen(120.0, 28.0, 1.0, Color::hex(0x000000)).unwrap();
    let mut ink = |contrast| {
        renderer.font_system().set_text_contrast(contrast);
        renderer.draw(|frame| {
            let (all, white) = (frame.bounds(), Color::hex(0xffffff));
            frame.text(Font::ui(14.0), (4.0, 20.0), "Handgloves", white, all);
        });
        renderer
            .snapshot()
            .unwrap()
            .pixels
            .iter()
            .map(|p| u64::from(p & 0xff))
            .sum::<u64>()
    };
    let light = ink(Some(1000));
    let default = ink(None);
    let stock_windows = ink(Some(1400));
    let bold = ink(Some(2000));
    assert_eq!(
        stock_windows, default,
        "stock Windows ClearType contrast (1400) must match default weight"
    );
    assert!(
        light < default && default < bold,
        "expected light ({light}) < default ({default}) < bold ({bold})"
    );
    // Light ink gets the stronger coverage curve even inside a light-background window (such as
    // white text on a dark tooltip or primary button).
    let mut on_light = Renderer::offscreen(120.0, 28.0, 1.0, Color::hex(0xffffff)).unwrap();
    let mut on_dark = Renderer::offscreen(120.0, 28.0, 1.0, Color::hex(0x000000)).unwrap();
    for renderer in [&mut on_light, &mut on_dark] {
        renderer.draw(|frame| {
            let all = frame.bounds();
            frame.rect(all, Color::hex(0x000000));
            frame.text(
                Font::ui(14.0),
                (4.0, 20.0),
                "Handgloves",
                Color::hex(0xffffff),
                all,
            );
        });
    }
    assert_eq!(
        on_light.snapshot().unwrap().pixels,
        on_dark.snapshot().unwrap().pixels
    );

    // At 1× scale, dark ink on a light background and light ink on a dark background stay closely
    // balanced in total ink and solid (>80% covered) pixels in both grayscale and subpixel (#578).
    let weight_of = |bg: u32, fg: u32, antialias: TextAntialias| {
        let mut r = Renderer::offscreen(220.0, 24.0, 1.0, Color::hex(bg)).unwrap();
        r.set_text_antialias(antialias);
        r.draw(|frame| {
            frame.text(
                Font::mono(13.0),
                (4.0, 17.0),
                "\"copyFormatting\": none,",
                Color::hex(fg),
                frame.bounds(),
            );
        });
        let snap = r.snapshot().unwrap();
        let channel = |p: u32, s: u32| ((p >> s) & 0xff) as f32;
        let mut ink = 0.0f32;
        let mut solid = 0u32;
        for &p in &snap.pixels {
            let cov = [16, 8, 0]
                .into_iter()
                .filter_map(|s| {
                    let span = (channel(fg, s) - channel(bg, s)).abs();
                    (span > 16.0).then(|| (channel(p, s) - channel(bg, s)).abs() / span)
                })
                .sum::<f32>()
                / 3.0;
            ink += cov;
            if cov > 0.8 {
                solid += 1;
            }
        }
        (ink, solid)
    };
    for aa in [
        TextAntialias::Grayscale,
        TextAntialias::Subpixel(SubpixelOrder::Rgb),
    ] {
        let (dark_ink, dark_solid) = weight_of(0xfbfbfb, 0x7a1f6b, aa);
        let (light_ink, light_solid) = weight_of(0x1e1f24, 0xd0d0d0, aa);
        let ratio = light_ink / dark_ink;
        assert!(
            (0.90..=1.15).contains(&ratio),
            "{aa:?}: dark_ink={dark_ink:.1}/{dark_solid}, light_ink={light_ink:.1}/{light_solid}"
        );
        assert!(
            dark_solid * 10 >= light_solid * 7,
            "{aa:?}: dark_solid={dark_solid} too thin vs light_solid={light_solid}"
        );
    }
}

#[test]
fn emoji_are_rasterized_once_whatever_the_pen_position() {
    let mut renderer = Renderer::offscreen(200.0, 60.0, 1.0, Color::hex(0xffffff)).unwrap();
    // Skip without a color emoji font; fontconfig may substitute one lacking emoji.
    let has_emoji = (renderer.fonts.0.borrow_mut().fonts.emoji_face("😀"))
        .is_some_and(|(_, face)| face.glyph('😀') != 0);
    if !has_emoji {
        return;
    }
    let draw = |renderer: &mut Renderer, text: &str| {
        let before = renderer.fonts.0.borrow().cached();
        renderer.draw(|frame| {
            let all = frame.bounds();
            for step in 0..4 {
                let x = 10.0 + 40.0 * step as f32 + 0.25 * step as f32;
                frame.text(Font::ui(20.0), (x, 30.0), text, Color::hex(0x000000), all);
            }
        });
        renderer.fonts.0.borrow().cached() - before
    };
    // Letters cache per quarter pixel; emoji snap to whole pixels.
    assert_eq!(draw(&mut renderer, "a"), 4);
    assert_eq!(draw(&mut renderer, "😀"), 1);
    assert_eq!(draw(&mut renderer, "👍\u{1f3fd}"), 1);
}

/// No interface or fallback font of Windows has Hangul: it comes from the font named for its
/// blocks, in text of either kind and weight and in outlines.
#[cfg(windows)]
#[test]
fn hangul_shows_on_windows_in_text_and_outlines() {
    // Skip where the font is not installed.
    if !text::font_path::windows_fonts().join("malgun.ttf").is_file() {
        return;
    }
    let renderer = Renderer::offscreen(10.0, 10.0, 1.0, Color::hex(0)).unwrap();
    let fonts = &mut renderer.fonts.0.borrow_mut().fonts;
    // Syllables, compatibility jamo and conjoining jamo.
    for c in ['가', '힣', '\u{3131}', '\u{1100}'] {
        for kind in [crate::FontKind::Ui, crate::FontKind::Mono] {
            let regular = fonts.resolve(kind, false, c).1;
            // Bold is 3 hundreds above regular.
            let bold = fonts.resolve_weighted(kind, 3, false, c).1;
            assert!(regular != 0 && bold != 0, "{kind:?} {c}");
        }
    }
    let sans = [FontSpec::Generic(crate::GenericFamily::SansSerif)];
    let outlines = crate::OutlineFonts::new();
    assert!(outlines.glyph(crate::OutlineFont::new(&sans), '가').is_some());
}

/// Results for a size do not depend on which nearby size came first.
#[test]
fn nearby_sizes_measure_the_same_whatever_came_first() {
    let text = "Measure this sentence";
    let fresh = Renderer::offscreen(200.0, 40.0, 1.0, Color::hex(0)).unwrap();
    let alone = fresh.font_system().measure(Font::ui(14.2), text);
    let warmed = Renderer::offscreen(200.0, 40.0, 1.0, Color::hex(0)).unwrap();
    let _ = warmed.font_system().measure(Font::ui(14.0), text);
    assert_eq!(warmed.font_system().measure(Font::ui(14.2), text), alone);

    let draw = |renderer: &mut Renderer| {
        renderer.draw(|frame| {
            let all = frame.bounds();
            frame.text(Font::ui(14.2), (2.0, 20.0), text, Color::hex(0xffffff), all);
        });
        renderer.snapshot().unwrap().pixels.clone()
    };
    let mut first = Renderer::offscreen(200.0, 40.0, 1.0, Color::hex(0)).unwrap();
    let mut second = Renderer::offscreen(200.0, 40.0, 1.0, Color::hex(0)).unwrap();
    second.draw(|frame| {
        let all = frame.bounds();
        frame.text(Font::ui(14.0), (2.0, 20.0), text, Color::hex(0xffffff), all);
    });
    assert_eq!(draw(&mut first), draw(&mut second));
}

#[test]
fn extreme_input_draws_nothing_wrong_and_never_panics() {
    let mut renderer = Renderer::offscreen(40.0, 20.0, 1.5, Color::hex(0)).unwrap();
    renderer.draw(|frame| {
        let all = frame.bounds();
        let white = Color::hex(0xffffff);
        frame.rounded(Rect::new(-2e9, 0.0, 4e9, 10.0), 4.0, white);
        frame.shadow(Rect::new(-3e9, -3e9, 6e9, 6e9), 4.0, 8.0, 0.0, white, None);
        frame.rect(Rect::new(f32::NAN, 0.0, 10.0, 10.0), white);
        frame.stroke(&[Stroke::Line(0.0, 10.0, 40.0, 10.0)], -4.0, white, all);
        frame.stroke(&[Stroke::Line(0.0, 10.0, 40.0, 10.0)], f32::NAN, white, all);
        let face = Font::ui(14.0);
        let mut spans = 0;
        frame.selection_spans(face, "abc", Direction::Ltr, 5..7, |_, _| spans += 1);
        assert_eq!(spans, 0, "selection entirely past the text: no spans");
        frame.selection_spans(face, "中文", Direction::Ltr, 1..9, |_, _| spans += 1);
        assert_eq!(spans, 1, "selection snaps back to a char boundary");
    });
    let image = renderer.snapshot().unwrap();
    assert_eq!(
        image.pixels[(image.width * 2 + 30) as usize] & 0xffffff,
        0xffffff
    );
}

/// Draws `c` with `fonts` at 30 logical pixels and returns its total ink and advance.
#[cfg(target_os = "macos")]
fn ink_of(fonts: &FontSet, kind: FontKind, style: FontStyle, c: char) -> (u32, f32) {
    let black = Color::hex(0x000000);
    let mut renderer = Renderer::offscreen_with(60.0, 40.0, 1.0, black, fonts).unwrap();
    let mut advance = 0.0;
    renderer.draw(|frame| {
        let all = frame.bounds();
        let text = c.to_string();
        let white = Color::hex(0xffffff);
        advance = frame.text(
            Font {
                weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                italic: style.italic,
                ..Font::new(kind, 30.0)
            },
            (5.0, 32.0),
            &text,
            white,
            all,
        ) - 5.0;
    });
    let image = renderer.snapshot().unwrap();
    (image.pixels.iter().map(|p| p & 0xff).sum(), advance)
}

/// A font that cannot get heavier is widened: more ink, and the advance grows by the widening.
#[cfg(target_os = "macos")]
#[test]
fn faux_bold_is_heavier_and_wider() {
    let monaco = fonts(
        &[FontSpec::Path("/System/Library/Fonts/Monaco.ttf".into())],
        &[],
    );
    let bold = FontStyle {
        step: 3,
        italic: false,
        tabular: false,
        spacing: 0,
    };
    let (regular, regular_advance) = ink_of(&monaco, FontKind::Ui, FontStyle::default(), 'H');
    let (heavy, heavy_advance) = ink_of(&monaco, FontKind::Ui, bold, 'H');
    assert!(heavy as f32 > regular as f32 * 1.15, "{regular} → {heavy}");
    let widened = heavy_advance - regular_advance;
    assert!(
        (widened - 30.0 * text::BOLD_RATIO).abs() < 1e-3,
        "{widened}"
    );
}

/// Every weight step is its own weight: ink grows from thin to black on a font with a weight
/// axis, and on one without, where widened strokes stand in.
#[cfg(target_os = "macos")]
#[test]
fn ink_grows_with_each_weight() {
    for path in [
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Monaco.ttf",
    ] {
        let set = fonts(&[FontSpec::Path(path.into())], &[]);
        let ink = |step: i8| {
            let style = FontStyle {
                step,
                italic: false,
                tabular: false,
                spacing: 0,
            };
            ink_of(&set, FontKind::Ui, style, 'H').0
        };
        let (regular, medium, bold, black) = (ink(0), ink(1), ink(3), ink(5));
        assert!(regular < medium && medium < bold && bold < black, "{path}");
        // Strokes are never thinned: a font without lighter weights stays as it is.
        assert!(ink(-3) <= regular, "{path}");
    }
}

/// Fonts given as bytes take another weight from the others given so, and widen for the rest.
#[test]
fn built_in_fonts_reach_other_weights() {
    const INTER: &[u8] = include_bytes!("../../../../assets/fonts/Inter-Regular.ttf");
    const SEMIBOLD: &[u8] = include_bytes!("../../../../assets/fonts/Inter-SemiBold.ttf");
    let set = fonts(&[FontSpec::Bytes(INTER), FontSpec::Bytes(SEMIBOLD)], &[]);
    let renderer = Renderer::offscreen_with(40.0, 40.0, 1.0, Color::hex(0), &set).unwrap();
    let width =
        |weight: FontWeight| renderer.font_system().measure(Font::ui(30.0).weight(weight), "H");
    let regular = width(FontWeight::NORMAL);
    // Semibold is the other font: its own advance, nothing added.
    let semibold = width(FontWeight::SEMIBOLD);
    assert!(semibold > regular, "{regular} {semibold}");
    // No font lies at medium: the regular one, a hundred units wider.
    let medium = width(FontWeight::MEDIUM) - regular;
    assert!(
        (medium - 30.0 * text::BOLD_RATIO / 3.0).abs() < 1e-3,
        "{medium}"
    );
    // Nothing is lighter than regular.
    assert_eq!(width(FontWeight::LIGHT), regular);
    // Weights are rounded to a hundred.
    assert_eq!(width(FontWeight(640)), semibold);
}

/// Monospaced italics without an italic face slant the upright glyphs, fallback CJK included.
#[cfg(target_os = "macos")]
#[test]
fn monospaced_italics_slant_without_an_italic_face() {
    let monaco = fonts(
        &[],
        &[FontSpec::Path("/System/Library/Fonts/Monaco.ttf".into())],
    );
    let lean = |italic: bool, c: char| {
        let black = Color::hex(0x000000);
        let mut renderer = Renderer::offscreen_with(40.0, 40.0, 1.0, black, &monaco).unwrap();
        renderer.draw(|frame| {
            let (all, white) = (frame.bounds(), Color::hex(0xffffff));
            let style = FontStyle {
                step: 0,
                italic,
                tabular: false,
                spacing: 0,
            };
            let at = (5.0, 32.0);
            frame.cell_char(
                Font {
                    weight: FontWeight((400 + i16::from(style.step) * 100) as u16),
                    italic: style.italic,
                    ..Font::mono(30.0)
                },
                at,
                30.0,
                1,
                c,
                white,
                all,
            );
        });
        let image = renderer.snapshot().unwrap();
        let w = image.width as usize;
        let mean_x = |rows: std::ops::Range<usize>| {
            let (mut sum, mut n) = (0.0, 0.0);
            for y in rows {
                for x in 0..w {
                    let ink = (image.pixels[y * w + x] & 0xff) as f32;
                    sum += ink * x as f32;
                    n += ink;
                }
            }
            sum / n
        };
        (mean_x(6..18), mean_x(18..30))
    };
    let (top, bottom) = lean(false, '|');
    assert!(
        (top - bottom).abs() < 0.5,
        "upright is vertical: {top} {bottom}"
    );
    let (top, bottom) = lean(true, '|');
    assert!(top > bottom + 1.0, "italic slants right: {top} {bottom}");
    let (upright_top, upright_bottom) = lean(false, '中');
    let (top, bottom) = lean(true, '中');
    assert!(
        top - bottom > upright_top - upright_bottom + 1.0,
        "Chinese slants right too: {top} {bottom}"
    );
}

/// The weight applies to fonts with an axis, without one and with system outlines, keeping
/// advances; an axis or named instances also make text lighter.
#[cfg(target_os = "macos")]
#[test]
fn font_weight_changes_the_ink_of_every_kind_of_font() {
    let sf = FontSpec::Path("/System/Library/Fonts/SFNSMono.ttf".into());
    let monaco = FontSpec::Path("/System/Library/Fonts/Monaco.ttf".into());
    let ink = |spec: &FontSpec, weight: u16, c: char| {
        let mut set = fonts(&[], std::slice::from_ref(spec));
        set.weights = FontWeights::uniform(FontWeight(weight));
        let mut renderer = Renderer::offscreen(60.0, 40.0, 1.0, Color::hex(0)).unwrap();
        renderer.set_fonts(&set).unwrap();
        let mut advance = 0.0;
        renderer.draw(|frame| {
            let all = frame.bounds();
            let text = c.to_string();
            let white = Color::hex(0xffffff);
            advance = frame.text(Font::mono(30.0), (5.0, 32.0), &text, white, all);
        });
        let image = renderer.snapshot().unwrap();
        let sum: u32 = image.pixels.iter().map(|p| p & 0xff).sum();
        (sum, advance)
    };
    // Chinese falls on PingFang, outlined by the system, which takes named instances.
    for (spec, c, thinner) in [(&sf, 'H', true), (&monaco, 'H', false), (&sf, '中', true)] {
        let (regular, width) = ink(spec, 400, c);
        let (bold, bold_width) = ink(spec, 700, c);
        let (light, light_width) = ink(spec, 300, c);
        assert!(
            bold as f32 > regular as f32 * 1.15,
            "{c}：{regular} → {bold}"
        );
        assert_eq!((bold_width, light_width), (width, width), "{c}");
        if thinner {
            assert!(
                (light as f32) < regular as f32 * 0.95,
                "{c}：{regular} → {light}"
            );
        } else {
            assert_eq!(light, regular, "{c}");
        }
    }
}

/// The weights of interface text, monospaced text and a stack are independent, fallback CJK
/// included; at equal weights the stack draws as monospaced text.
#[cfg(target_os = "macos")]
#[test]
fn each_kind_of_text_keeps_its_own_weight() {
    const TERMINAL: FontKind = FontKind::Custom(0);
    let sf = FontSpec::Path("/System/Library/Fonts/SFNSMono.ttf".into());
    let ink = |(ui, mono, terminal): (u16, u16, u16), kind: FontKind, c: char| {
        let mut set = fonts(&[], std::slice::from_ref(&sf));
        set.weights = FontWeights {
            ui: FontWeight(ui),
            mono: FontWeight(mono),
        };
        assert_eq!(
            set.add(FontStack::monospaced(Vec::new()).weight(FontWeight(terminal))),
            TERMINAL
        );
        ink_of(&set, kind, FontStyle::default(), c).0
    };
    let bolder = |bold: u32, regular: u32| bold as f32 > regular as f32 * 1.15;
    for c in ['H', '中'] {
        let regular = |kind| ink((400, 400, 400), kind, c);
        let (mono, ui, terminal) = (
            regular(FontKind::Mono),
            regular(FontKind::Ui),
            regular(TERMINAL),
        );
        assert_eq!(terminal, mono, "{c}");
        // Only the terminal is heavier.
        assert!(bolder(ink((400, 400, 700), TERMINAL, c), terminal), "{c}");
        assert_eq!(ink((400, 400, 700), FontKind::Mono, c), mono, "{c}");
        // Only monospaced text is heavier.
        assert!(bolder(ink((400, 700, 400), FontKind::Mono, c), mono), "{c}");
        assert_eq!(ink((400, 700, 400), FontKind::Ui, c), ui, "{c}");
        assert_eq!(ink((400, 700, 400), TERMINAL, c), terminal, "{c}");
        // Only interface text is heavier.
        assert!(bolder(ink((700, 400, 400), FontKind::Ui, c), ui), "{c}");
        assert_eq!(ink((700, 400, 400), FontKind::Mono, c), mono, "{c}");
        assert_eq!(ink((700, 400, 400), TERMINAL, c), terminal, "{c}");
    }
}

/// Replacing fonts takes effect at once and for every renderer sharing them.
#[test]
fn set_fonts_changes_shared_renderers_too() {
    let black = Color::hex(0);
    let mut first = Renderer::offscreen(80.0, 40.0, 1.0, black).unwrap();
    let mut second = Renderer::offscreen(80.0, 40.0, 1.0, black).unwrap();
    second.set_font_system(first.font_system().clone());
    let regular = second.font_system().measure(Font::ui(20.0), "Hello");
    let set = FontSet {
        weights: FontWeights::uniform(FontWeight::BLACK),
        ..FontSet::default()
    };
    first.set_fonts(&set).unwrap();
    let heavy = second.font_system().measure(Font::ui(20.0), "Hello");
    // Heavier glyphs are never narrower; widened ones are wider.
    assert!(heavy >= regular, "{regular} {heavy}");
    let ink = |renderer: &mut Renderer| {
        renderer.draw(|frame| {
            let all = frame.bounds();
            frame.text(
                Font::ui(20.0),
                (4.0, 28.0),
                "Hello",
                Color::hex(0xffffff),
                all,
            );
        });
        renderer.snapshot().unwrap().pixels.iter().map(|p| p & 0xff).sum::<u32>()
    };
    let heavier = ink(&mut second);
    first.set_fonts(&FontSet::default()).unwrap();
    assert!(
        heavier > ink(&mut second),
        "the default weight has less ink"
    );
}

/// Clusters follow the script: a letter with its marks, a conjunct and a kinzi with its
/// consonant are one each, cover the text without gaps, and lie left to right.
#[cfg(target_os = "macos")]
#[test]
fn clusters_keep_what_a_script_joins() {
    let renderer = Renderer::offscreen(10.0, 10.0, 1.0, Color::hex(0xffffff)).unwrap();
    let font = Font::mono(20.0);
    let clusters = |text: &str| {
        let mut found = Vec::new();
        renderer.font_system().clusters(font, text, Direction::of(text), |cluster| {
            found.push(cluster)
        });
        found
    };
    for whole in ["ที่", "क्ष", "င်္က", "ខ្ម"] {
        let found = clusters(whole);
        assert_eq!(found.len(), 1, "{whole}: {found:?}");
        assert_eq!(found[0].range, 0..whole.len(), "{whole}");
        assert!(found[0].width > 0.0, "{whole}");
    }
    let line = "ab ที่นี่ हिन्दी";
    let found = clusters(line);
    let mut end = 0;
    for pair in found.windows(2) {
        assert!(pair[1].x >= pair[0].x, "{pair:?}");
    }
    for cluster in &found {
        assert_eq!(cluster.range.start, end, "{found:?}");
        assert!(line.is_char_boundary(cluster.range.end));
        end = cluster.range.end;
    }
    assert_eq!(end, line.len());
    // The same from the fonts alone, before any renderer exists.
    let fonts = renderer.font_system().clone();
    let mut count = 0;
    fonts.clusters(font, line, Direction::Ltr, |_| count += 1);
    assert_eq!(count, found.len());
}

/// A shaped cluster is drawn inside its cells, centered when narrower.
#[test]
fn cell_text_stays_in_its_cells() {
    let mut renderer = Renderer::offscreen(120.0, 40.0, 1.0, Color::hex(0xffffff)).unwrap();
    let font = Font::mono(20.0);
    let cell = renderer.font_system().metrics(font).cell;
    renderer.draw(|frame| {
        let clip = frame.bounds();
        frame.cell_text(font, (40.0, 28.0), cell, 3, "i", Color::hex(0x000000), clip);
    });
    let snapshot = renderer.snapshot().unwrap();
    let inked: Vec<usize> = (0..snapshot.width as usize)
        .filter(|&x| {
            (0..snapshot.height as usize)
                .any(|y| snapshot.pixels[y * snapshot.width as usize + x] & 0xff < 0x80)
        })
        .collect();
    let (left, right) = (*inked.first().expect("ink"), *inked.last().expect("ink"));
    let middle = 40.0 + 1.5 * cell;
    assert!(
        left as f32 >= 40.0 + cell && (right as f32) < 40.0 + 2.0 * cell,
        "{left} {right}"
    );
    assert!(
        ((left + right) as f32 / 2.0 - middle).abs() < 2.0,
        "{left} {right} {middle}"
    );
}

#[test]
fn moves_missed_by_a_buffer_add_up_to_one() {
    let all = IRect::new(0, 0, 200, 400);
    let list = IRect::new(0, 40, 200, 360);
    let strip = |y, h| {
        let mut region = Region::EMPTY;
        region.add(IRect::new(0, y, 200, h));
        region
    };
    let history = [
        Some(Change {
            damage: strip(385, 15),
            moved: Some((list, (0, -15))),
        }),
        Some(Change {
            damage: strip(380, 20),
            moved: Some((list, (0, -20))),
        }),
        None,
        None,
    ];
    let plan = |damage, moved, age| plan(damage, moved, Some(age), false, all, &history).unwrap();

    // Three frames old: one move by 45 rows, and the 45 rows they brought into view.
    let (region, moved) = plan(strip(390, 10), Some((list, (0, -10))), 3);
    assert_eq!(moved, Some((list, (0, -45))));
    let bottom = IRect::new(0, 355, 200, 45);
    assert!(region.iter().all(|r| r.intersect(bottom) == *r));
    assert_eq!(region.area(), bottom.pixels() as i64);

    // A frame that moves nothing still moves an older buffer.
    let mut thumb = Region::EMPTY;
    thumb.add(IRect::new(190, 80, 8, 40));
    let (region, moved) = plan(thumb, None, 2);
    assert_eq!(moved, Some((list, (0, -15))));
    assert_eq!(region.area(), 200 * 15 + 8 * 40);

    // Moving back cancels out: nothing moves, and only the strip in view is redrawn.
    let (region, moved) = plan(strip(40, 15), Some((list, (0, 15))), 2);
    assert_eq!(moved, None);
    assert_eq!(
        region.iter().copied().collect::<Vec<_>>(),
        [IRect::new(0, 40, 200, 15)]
    );

    // Another rectangle moving redraws both instead.
    let inner = IRect::new(10, 100, 180, 120);
    let (region, moved) = plan(strip(390, 10), Some((inner, (0, -10))), 2);
    assert_eq!(moved, None);
    assert!(region.area() >= list.pixels() as i64);
}

#[test]
fn subpixel_text_colors_edges_in_the_stripe_order_except_on_transparent_images() {
    let text = |frame: &mut Frame<'_>, color: u32| {
        let clip = frame.bounds();
        frame.text(
            Font::ui(16.0),
            (4.0, 22.0),
            "Hello",
            Color::hex(color),
            clip,
        );
    };
    let draw_with = |antialias, desktop| {
        let mut renderer = Renderer::offscreen(60.0, 30.0, 1.0, Color::hex(0xffffff)).unwrap();
        renderer.set_text_antialias(antialias);
        renderer.font_system().set_desktop_settings(desktop);
        renderer.draw(|frame| text(frame, 0x000000));
        renderer.snapshot().unwrap().pixels.clone()
    };
    let draw = |antialias| draw_with(antialias, DesktopTextSettings::default());
    let neutral = |&p: &u32| (p >> 16) & 0xff == p & 0xff && (p >> 8) & 0xff == p & 0xff;
    assert!(draw(TextAntialias::Grayscale).iter().all(neutral));
    // Following the system, text takes the desktop's subpixel antialiasing.
    let desktop = DesktopTextSettings {
        antialias: Some(DesktopAntialias::Subpixel(SubpixelOrder::Rgb)),
        hinting: None,
    };
    assert!(!draw_with(TextAntialias::System, desktop).iter().all(neutral));
    let rgb = draw(TextAntialias::Subpixel(SubpixelOrder::Rgb));
    assert!(!rgb.iter().all(neutral));
    // The same coverage, with red and blue stripes swapped.
    let swapped: Vec<u32> = rgb
        .iter()
        .map(|&p| p & 0xff00_ff00 | (p >> 16) & 0xff | (p & 0xff) << 16)
        .collect();
    assert_eq!(draw(TextAntialias::Subpixel(SubpixelOrder::Bgr)), swapped);

    // Without a backdrop, coverage per channel would tint the edges.
    let mut renderer = Renderer::offscreen(60.0, 30.0, 1.0, Color::hex(0xffffff)).unwrap();
    renderer.set_text_antialias(TextAntialias::Subpixel(SubpixelOrder::Rgb));
    let image = renderer.draw_transparent(60.0, 30.0, |frame| text(frame, 0xffffff));
    assert!(image.pixels.iter().any(|&p| p >> 24 > 0));
    assert!(image.pixels.iter().all(neutral));
}

#[test]
fn within_rounded_nests_clips_text_images_paths_and_matches_partial_redraws() {
    let all = (0, 0, i32::MAX, i32::MAX);
    let outer = Rect::new(4.0, 4.0, 72.0, 52.0);
    let inner = Rect::new(4.0, 4.0, 40.0, 32.0);
    let red_img = [255_u8, 0, 0, 255].repeat(4);
    let mut path = crate::Path::new();
    path.move_to(0.0, 0.0)
        .line_to(80.0, 0.0)
        .line_to(80.0, 60.0)
        .line_to(0.0, 60.0)
        .close();

    let scene = |frame: &mut Frame<'_>| {
        let bounds = frame.bounds();
        // Text behind the container tests settling pending glyphs before saving corners.
        frame.text(
            Font::ui(16.0),
            (2.0, 18.0),
            "BG",
            Color::hex(0x111111),
            bounds,
        );
        frame.within_rounded(outer, 14.0, (0, 0), all, |frame| {
            frame.rect(outer, Color::hex(0x2563eb));
            frame.within_rounded(inner, 8.0, (0, 0), all, |frame| {
                frame.pixels_scaled(inner, 2, 2, &red_img, bounds);
                frame.fill_path(
                    &path,
                    crate::FillRule::NonZero,
                    Color::hex(0x16a34a).alpha(0.5),
                    bounds,
                );
                frame.text(
                    Font::ui(20.0),
                    (4.0, 20.0),
                    "WWWW",
                    Color::hex(0xffffff),
                    bounds,
                );
            });
        });
    };

    for transparent in [false, true] {
        let make = || {
            let mut r = Renderer::offscreen(80.0, 60.0, 2.0, Color::hex(0xffffff))
                .unwrap()
                .with_threads(4);
            r.set_transparent(transparent);
            if !transparent {
                r.set_text_antialias(TextAntialias::Subpixel(SubpixelOrder::Rgb));
            }
            r
        };
        let mut full = make();
        full.draw(scene);
        let expected = full.snapshot().unwrap().pixels.clone();

        // Corner pixels outside the rounded arc keep the backdrop (no red/blue/white child leak).
        let at = |x: u32, y: u32| expected[(y * 160 + x) as usize];
        let corner_bg = at(0, 0);
        assert_eq!(
            at(8, 8),
            corner_bg,
            "outer top-left corner clipped (transparent={transparent})"
        );
        assert_eq!(at(151, 111), corner_bg, "outer bottom-right corner clipped");

        // Partial redraw cutting straight through a rounded corner matches the full frame.
        let mut partial = make();
        partial.draw(scene);
        partial.damage_next_frame(Rect::new(8.0, 4.0, 30.0, 26.0));
        partial.draw(scene);
        assert_eq!(
            partial.snapshot().unwrap().pixels,
            expected,
            "partial corner damage matches full frame (transparent={transparent})"
        );
    }
}

#[test]
fn tabular_figures_give_digits_one_width() {
    let inter = FontSpec::Bytes(include_bytes!("../../../../assets/fonts/Inter-Regular.ttf"));
    let set = fonts(&[inter], &[]);
    let renderer = Renderer::offscreen_with(40.0, 40.0, 1.0, Color::hex(0), &set).unwrap();
    let fs = renderer.font_system();
    let font = Font::ui(20.0);
    assert!(fs.measure(font, "1111") < fs.measure(font, "8888"));
    let tabular = font.tabular_nums();
    assert_eq!(fs.measure(tabular, "1111"), fs.measure(tabular, "8888"));
    let caret = fs.caret_x(tabular, "18", crate::Direction::Ltr, 1);
    assert_eq!(caret * 2.0, fs.measure(tabular, "18"), "carets follow");
}

#[test]
fn preloaded_fonts_load_on_a_worker_thread() {
    fn assert_send<T: Send>() {}
    assert_send::<FontPreload>();

    let preload = std::thread::spawn(|| FontPreload::new(&FontSet::default()))
        .join()
        .expect("preload thread panicked")
        .expect("system fonts");
    let mut renderer = Renderer::offscreen_with_preload(80.0, 30.0, 1.0, Color::hex(0), preload);
    let mut direct = Renderer::offscreen(80.0, 30.0, 1.0, Color::hex(0)).unwrap();
    let font = Font::mono(14.0);
    assert_eq!(
        renderer.font_system().metrics(font).cell,
        direct.font_system().metrics(font).cell
    );
    assert_eq!(
        renderer.font_system().measure(font, "hello"),
        direct.font_system().measure(font, "hello")
    );
    let paint = |frame: &mut Frame<'_>| {
        let clip = frame.bounds();
        let cell = frame.metrics(font).cell;
        frame.cell_ascii_run(
            font,
            (4.0, 22.0),
            cell,
            "hello 123",
            Color::hex(0xffffff),
            clip,
        );
    };
    renderer.draw(paint);
    direct.draw(paint);
    assert_eq!(
        renderer.snapshot().unwrap().pixels,
        direct.snapshot().unwrap().pixels
    );
}
