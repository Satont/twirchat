//! Tests of drawing in cells: glyphs stay on their cells, and ligatures need one font.

use std::sync::OnceLock;

use crate::text::test_font::font_with_glyphs;
use crate::{CellSpan, Color, Font, FontSet, FontSpec, Rect, Renderer, Snapshot};

/// Returns the rendered snapshot after `paint` on a 120 × 40 black canvas at `scale`.
fn render(scale: f32, mono: &[FontSpec], paint: impl FnMut(&mut crate::Frame<'_>)) -> Snapshot {
    let fonts = FontSet {
        mono: mono.to_vec(),
        ..FontSet::default()
    };
    let mut renderer =
        Renderer::offscreen_with(120.0, 40.0, scale, Color::hex(0), &fonts).expect("system fonts");
    renderer.draw(paint);
    let image = renderer.snapshot().unwrap();
    Snapshot {
        pixels: image.pixels.clone(),
        width: image.width,
        height: image.height,
    }
}

/// Returns the physical x columns with ink in `image`.
fn columns_of(image: &Snapshot) -> Vec<usize> {
    let w = image.width as usize;
    (0..w)
        .filter(|&x| (0..image.height as usize).any(|y| image.pixels[y * w + x] & 0xff > 0))
        .collect()
}

/// Returns the physical y rows with ink in `image`.
fn rows_of(image: &Snapshot) -> Vec<usize> {
    let w = image.width as usize;
    (0..image.height as usize)
        .filter(|&y| (0..w).any(|x| image.pixels[y * w + x] & 0xff > 0))
        .collect()
}

/// Returns the columns with ink after `paint`, on a 120 × 40 black canvas.
fn inked(mono: &[FontSpec], paint: impl FnMut(&mut crate::Frame<'_>)) -> Vec<usize> {
    columns_of(&render(1.0, mono, paint))
}

/// Monospaced test font where ASCII takes one cell (500 units) and ambiguous symbols take two.
fn wide_mono_font() -> FontSpec {
    static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
    let bytes = BYTES.get_or_init(|| {
        font_with_glyphs(
            "TestWideMono",
            &[
                ('0', 500, [100, 0, 400, 700]),
                ('[', 500, [150, 0, 350, 700]),
                ('_', 500, [0, -100, 500, 0]),
                ('a', 500, [50, 0, 450, 500]),
                // A letter a little wider than a cell, as proportional fonts have.
                ('m', 600, [20, 0, 580, 500]),
                // The same shape enclosed, which is scaled down: a narrowed circle is an oval.
                ('①', 600, [20, 0, 580, 500]),
                ('─', 500, [0, 300, 500, 400]),
                // A dash as long as two cells, which a one-cell dash is scaled down from.
                ('—', 1000, [0, 300, 1000, 400]),
                ('中', 1000, [100, 0, 900, 750]),
                // Two-cell advance with narrow ink that spills past cell 0 unless shifted.
                ('±', 1000, [300, 100, 700, 600]),
                ('“', 1000, [600, 400, 900, 700]),
                // Two-cell advance with ink wider than one cell, resting on the baseline (y = 0).
                ('W', 1000, [0, 0, 1000, 700]),
                ('★', 1000, [100, 0, 900, 700]),
                // Two-cell joining glyphs whose ink reaches the right edge of the advance.
                ('┌', 1000, [450, 0, 1000, 400]),
                ('━', 1000, [0, 300, 1000, 400]),
                ('█', 1000, [0, 0, 1000, 700]),
                ('\u{e0b0}', 1000, [0, 0, 1000, 700]),
                // Wide symbol with negative left bearing (ink width 800 <= 2 cells, spills left).
                ('◆', 800, [-100, 0, 700, 700]),
                // Overwide symbol exceeding two cells (1400 > 1000).
                ('❖', 1400, [0, 0, 1400, 700]),
            ],
        )
    });
    FontSpec::Bytes(bytes.as_slice())
}

/// Renders `c` in `wide_mono_font()` with `cell_char` at `(x, 30.0)`.
fn render_wide_cell(scale: f32, font: Font, x: f32, cells: usize, c: char) -> Snapshot {
    render(scale, &[wide_mono_font()], |frame| {
        let all = frame.bounds();
        let cell = frame.metrics(font).cell;
        frame.cell_char(font, (x, 30.0), cell, cells, c, Color::hex(0xffffff), all);
    })
}

/// Asserts that `image` has ink strictly inside `x0..x1` and centered there.
fn assert_centered(image: &Snapshot, x0: usize, x1: usize, label: &str) {
    let cols = columns_of(image);
    let (&left, &right) = (cols.first().expect("ink"), cols.last().expect("ink"));
    assert!(
        left >= x0 && right < x1,
        "{label}: {left}..={right} outside {x0}..{x1}"
    );
    let middle = (left + right) as f32 / 2.0;
    let center = (x0 + x1 - 1) as f32 / 2.0;
    assert!(
        (middle - center).abs() <= 1.0,
        "{label}: middle {middle} vs center {center}"
    );
}

#[test]
fn ligatures_need_one_font_for_the_whole_run() {
    let mut renderer = Renderer::offscreen(60.0, 30.0, 1.0, Color::hex(0)).unwrap();
    renderer.draw(|frame| {
        let all = frame.bounds();
        let white = Color::hex(0xffffff);
        let at = (2.0, 20.0);
        // A fallback character, and letters without a ligature, draw per character.
        assert!(!frame.cell_ligatures(Font::mono(14.0), at, 8.0, "=中", white, all));
        assert!(!frame.cell_ligatures(Font::mono(14.0), at, 8.0, "ab", white, all));
    });
}

/// A font with programming ligatures draws `=>` as one; only checked when one is installed.
#[test]
fn ligature_runs_stay_on_their_cells() {
    let font = FontSpec::Name("JetBrains Mono".into());
    if font.check().is_err() {
        return;
    }
    let white = Color::hex(0xffffff);
    let mut drawn = false;
    let columns = inked(std::slice::from_ref(&font), |frame| {
        let all = frame.bounds();
        let cell = frame.metrics(Font::mono(16.0)).cell;
        let at = (10.0, 30.0);
        // The second is found as the first was shaped.
        drawn = frame.cell_ligatures(Font::mono(16.0), at, cell, "=>", white, all)
            && frame.cell_ligatures(Font::mono(16.0), at, cell, "=>", white, all);
        assert!(frame.metrics(Font::mono(16.0)).cell * 2.0 + 10.0 < 120.0);
    });
    assert!(drawn);
    let right = columns.last().copied().unwrap_or(0);
    assert!(right < 40, "{right}");
}

#[test]
fn wide_glyph_whose_ink_fits_is_shifted_into_its_cell() {
    let styles = [
        Font::mono(20.0),
        Font::mono(20.0).italic(),
        Font::mono(20.0).bold(),
    ];
    for scale in [1.0, 2.0] {
        let (x0, x1) = ((20.0 * scale) as usize, (30.0 * scale) as usize);
        for font in styles {
            for (c, unscaled_h) in [('“', 6.0), ('±', 10.0)] {
                let image = render_wide_cell(scale, font, 20.0, 1, c);
                assert_centered(&image, x0, x1, &format!("scale={scale} {font:?} {c:?}"));
                let rows = rows_of(&image);
                let height = rows.last().unwrap() - rows.first().unwrap() + 1;
                assert!(
                    height as f32 >= unscaled_h * scale - 1.0,
                    "scale={scale} {font:?} {c:?}: shrunk ({height})"
                );
            }
        }
    }
}

#[test]
fn wide_letter_wider_than_cell_is_scaled_on_the_baseline() {
    let styles = [
        Font::mono(20.0),
        Font::mono(20.0).italic(),
        Font::mono(20.0).bold(),
    ];
    for scale in [1.0, 2.0] {
        let (x0, x1) = ((20.0 * scale) as usize, (30.0 * scale) as usize);
        for font in styles {
            let reference = render_wide_cell(scale, font, 20.0, 1, 'a');
            let scaled = render_wide_cell(scale, font, 20.0, 1, 'W');
            assert_centered(&scaled, x0, x1, &format!("scale={scale} {font:?}"));
            // Both glyphs sit on y = 0 in font units, so their lowest inked rows match on baseline.
            let ref_bottom = *rows_of(&reference).last().expect("reference ink");
            let scaled_bottom = *rows_of(&scaled).last().expect("scaled ink");
            assert!(
                ref_bottom.abs_diff(scaled_bottom) <= 1,
                "scale={scale} {font:?}: baseline bottom {scaled_bottom} vs {ref_bottom}"
            );
        }
    }
}

#[test]
fn a_letter_a_little_wider_than_its_cell_is_narrowed_but_an_enclosed_one_is_scaled() {
    let styles = [
        Font::mono(20.0),
        Font::mono(20.0).italic(),
        Font::mono(20.0).bold(),
    ];
    for scale in [1.0, 2.0] {
        let (x0, x1) = ((20.0 * scale) as usize, (30.0 * scale) as usize);
        for font in styles {
            let reference = render_wide_cell(scale, font, 20.0, 1, 'a');
            let narrowed = render_wide_cell(scale, font, 20.0, 1, 'm');
            assert_centered(&narrowed, x0, x1, &format!("scale={scale} {font:?}"));
            // Both letters are 500 units tall on the baseline: shrinking `m` would shorten it.
            assert_eq!(
                rows_of(&narrowed),
                rows_of(&reference),
                "scale={scale} {font:?}"
            );
            let enclosed = render_wide_cell(scale, font, 20.0, 1, '①');
            assert!(
                rows_of(&enclosed).len() < rows_of(&reference).len(),
                "scale={scale} {font:?}: scaled, not narrowed"
            );
        }
    }
}

#[test]
fn wide_symbol_wider_than_cell_is_scaled_around_its_center() {
    let font_spec = [wide_mono_font()];
    let white = Color::hex(0xffffff);
    let styles = [
        Font::mono(20.0),
        Font::mono(20.0).italic(),
        Font::mono(20.0).bold(),
    ];
    let vertical_middle = |image: &Snapshot| {
        let rows = rows_of(image);
        (rows.first().expect("ink") + rows.last().expect("ink")) as f32 / 2.0
    };
    for scale in [1.0, 2.0] {
        let (x0, x1) = ((20.0 * scale) as usize, (30.0 * scale) as usize);
        for font in styles {
            let unscaled = render(scale, &font_spec, |frame| {
                let all = frame.bounds();
                frame.text(font, (20.0, 30.0), "★", white, all);
            });
            let scaled = render_wide_cell(scale, font, 20.0, 1, '★');
            assert_centered(&scaled, x0, x1, &format!("scale={scale} {font:?}"));
            let unscaled_mid = vertical_middle(&unscaled);
            let scaled_mid = vertical_middle(&scaled);
            assert!(
                (scaled_mid - unscaled_mid).abs() <= 1.0,
                "scale={scale} {font:?}: vertical middle {scaled_mid} vs {unscaled_mid}"
            );
        }
    }
}

/// A repeated character looks the same in every cell, and with a cell of whole pixels a run of a
/// line is as even as a drawn one: no column differs from the next and none is missing. A cell is
/// a whole number of pixels wide only by chance, so neighbors would differ by a pixel in the room
/// they have.
#[test]
fn a_repeated_character_is_drawn_alike_in_every_cell() {
    let font = Font::mono(20.0);
    // A dash wider than its cell, in cells of a fractional width, and a line as wide as its cell,
    // in cells of whole pixels.
    for (c, on_grid) in [('—', false), ('─', true)] {
        for scale in [1.15, 1.35, 1.65, 3.5] {
            let image = render(scale, &[wide_mono_font()], |frame| {
                let all = frame.bounds();
                let metrics = frame.metrics(font);
                let cell = if on_grid {
                    metrics.on_pixel_grid(scale).cell
                } else {
                    metrics.cell
                };
                for column in 0..6 {
                    let at = (4.0 + column as f32 * cell, 30.0);
                    frame.cell_char(font, at, cell, 1, c, Color::hex(0xffffff), all);
                }
            });
            let (w, h) = (image.width as usize, image.height as usize);
            let column =
                |x: usize| -> Vec<u32> { (0..h).map(|y| image.pixels[y * w + x] & 0xff).collect() };
            let cols = columns_of(&image);
            let inside = &cols[2..cols.len() - 2];
            assert_eq!(
                inside.last().unwrap() - inside[0] + 1,
                inside.len(),
                "gap in {c:?}"
            );
            for &x in inside {
                let (this, first) = (column(x), column(inside[0]));
                // Cells a fraction apart put the ink at different phases, so only where it is
                // compares; on whole pixels every column is the same.
                let alike = if on_grid {
                    this == first
                } else {
                    this.iter().map(|&v| v > 0).eq(first.iter().map(|&v| v > 0))
                };
                assert!(alike, "scale={scale} {c:?}: column {x}");
            }
        }
    }
}

#[test]
fn glyphs_that_fit_draw_same_pixels_as_plain_text() {
    let font_spec = [wide_mono_font()];
    let white = Color::hex(0xffffff);
    let cases = [
        (Font::mono(20.0), '0', 1, 0.0),
        (Font::mono(20.0), '[', 1, 0.0),
        (Font::mono(20.0).italic(), '[', 1, 0.0),
        (Font::mono(20.0).bold(), '[', 1, 0.0),
        (Font::mono(20.0).bold(), '_', 1, 0.0),
        (Font::mono(20.0), '中', 2, 0.0),
        (Font::mono(20.0).italic(), '中', 2, 0.0),
        (Font::mono(20.0).bold(), '中', 2, 0.0),
        (Font::mono(20.0), '0', 2, 5.0),
    ];
    for scale in [1.0, 2.0] {
        for x in [20.0, 20.25] {
            for (font, c, cells, expected_offset) in cases {
                let mut s = [0u8; 4];
                let text = c.encode_utf8(&mut s);
                let from_cell = render_wide_cell(scale, font, x, cells, c);
                let from_text = render(scale, &font_spec, |frame| {
                    let all = frame.bounds();
                    frame.text(font, (x + expected_offset, 30.0), text, white, all);
                });
                assert_eq!(
                    from_cell.pixels, from_text.pixels,
                    "pixels changed for scale={scale} x={x} {font:?} {c:?} cells={cells}"
                );
            }
        }
    }
}

#[test]
fn wide_joining_glyphs_keep_full_size_and_reach_next_cell() {
    let font_spec = [wide_mono_font()];
    let font = Font::mono(20.0);
    let white = Color::hex(0xffffff);
    for scale in [1.0, 2.0] {
        let next_cell = (30.0 * scale) as usize;
        for c in ['┌', '━', '█', '\u{e0b0}'] {
            let mut s = [0u8; 4];
            let text = c.encode_utf8(&mut s);
            let from_cell = render_wide_cell(scale, font, 20.0, 1, c);
            let from_text = render(scale, &font_spec, |frame| {
                let all = frame.bounds();
                frame.text(font, (20.0, 30.0), text, white, all);
            });
            assert_eq!(
                from_cell.pixels, from_text.pixels,
                "joining glyph changed for scale={scale} {c:?}"
            );
            let right = *columns_of(&from_cell).last().expect("ink");
            assert!(
                right >= next_cell,
                "scale={scale} {c:?}: right edge {right} did not reach {next_cell}"
            );
        }
    }
}

#[test]
fn joins_neighbors_covers_exact_ranges() {
    for c in [
        '\u{2500}',
        '\u{257f}',
        '\u{2580}',
        '\u{259f}',
        '\u{e0a0}',
        '\u{e0d7}',
        '\u{1fb00}',
        '\u{1fbff}',
    ] {
        assert!(super::joins_neighbors(c), "{c:?}");
    }
    for c in [
        '\u{24ff}',
        '\u{25a0}',
        '\u{e09f}',
        '\u{e0d8}',
        '\u{1faff}',
        '\u{1fc00}',
        '★',
        '±',
        '“',
        'a',
    ] {
        assert!(!super::joins_neighbors(c), "{c:?}");
    }
}

#[test]
fn ascii_runs_draw_the_same_pixels_as_cell_char() {
    let font_spec = [wide_mono_font()];
    let white = Color::hex(0xffffff);
    let run = "z0a [W]中m";
    let cases = [(None, 1.0), (Some(Rect::new(15.0, 8.0, 55.0, 24.0)), 0.5)];
    for scale in [1.0, 1.5, 2.0] {
        for font in [
            Font::mono(20.0),
            Font::mono(20.0).italic(),
            Font::mono(20.0).bold(),
        ] {
            for x in [10.0, 10.25] {
                for (clip, opacity) in cases {
                    let paint = |run_fast: bool, frame: &mut crate::Frame<'_>| {
                        let clip = clip.unwrap_or_else(|| frame.bounds());
                        let cell = frame.metrics(font).cell;
                        frame.with_opacity(opacity, |frame| {
                            if run_fast {
                                frame.cell_ascii_run(font, (x, 30.0), cell, run, white, clip);
                            } else {
                                for (column, c) in run.chars().enumerate() {
                                    let at = (x + column as f32 * cell, 30.0);
                                    frame.cell_char(font, at, cell, 1, c, white, clip);
                                }
                            }
                        });
                    };
                    let from_run = render(scale, &font_spec, |frame| paint(true, frame));
                    let from_chars = render(scale, &font_spec, |frame| paint(false, frame));
                    assert_eq!(
                        from_run.pixels, from_chars.pixels,
                        "scale={scale} x={x} {font:?} {clip:?} opacity={opacity}"
                    );
                }
            }
        }
    }
}

#[test]
fn spare_cells_expand_wide_glyphs_without_shifting_narrow_ones() {
    let font = Font::mono(20.0);
    let draw = |span: CellSpan, c: char| {
        render(1.0, &[wide_mono_font()], |frame| {
            let all = frame.bounds();
            let cell = frame.metrics(font).cell;
            frame.cell_char_in(font, (10.0, 30.0), cell, span, c, Color::hex(0xffffff), all);
        })
    };
    let one = CellSpan::new(1);
    let borrow = CellSpan::new(1).with_spare(1);

    // 1. Narrow glyphs ignore spare cells completely (zero horizontal shift).
    assert_eq!(draw(borrow, 'a').pixels, draw(one, 'a').pixels);

    // 2. Wide glyphs fitting in cells + spare stay full size and anchored to the first cell.
    let star_one = columns_of(&draw(one, '★'));
    let star_borrow = columns_of(&draw(borrow, '★'));
    assert!(star_borrow.len() > star_one.len());
    assert!(*star_borrow.first().unwrap() >= 10 && *star_borrow.last().unwrap() < 30);

    // A 1.2-cell glyph stays near the first cell rather than centering across two cells.
    let circle_borrow = columns_of(&draw(borrow, '①'));
    assert!(*circle_borrow.first().unwrap() <= 12 && *circle_borrow.last().unwrap() < 24);

    // Negative left bearing clamps to cell 0's left edge without centering across two cells.
    let diamond = columns_of(&draw(borrow, '◆'));
    assert_eq!(*diamond.first().unwrap(), 10);
    assert!(*diamond.last().unwrap() < 30);

    // 3. Overwide glyphs (> cells + spare) still scale down inside cells + spare without leaking.
    let overwide = columns_of(&draw(borrow, '❖'));
    assert!(*overwide.first().unwrap() >= 10 && *overwide.last().unwrap() < 30);
    assert!(overwide.len() > columns_of(&draw(one, '❖')).len());
}
