//! Tests of `glyphs`, with a glyph count helper for cache reuse tests.

use super::*;
use crate::FontSet;

impl GlyphCache {
    pub(crate) fn cached(&self) -> usize {
        self.glyphs.len()
    }
}

#[test]
fn emoji_sequences_are_composed_by_the_emoji_font() {
    let fonts = Fonts::load(&FontSet::default()).expect("the system has a monospace font");
    let mut cache = GlyphCache::new(fonts);
    // Nothing to compare without a color emoji font.
    if cache.fonts.emoji_face("😀").is_none() || cache.shaped(14.0, "😀\u{fe0f}").is_none() {
        return;
    }
    let size = 20.0;
    let single = cache.lookup_styled(FontKind::Ui, FontStyle::default(), size, '😀').advance;
    assert!(single > 0.0);
    for unit in [
        "❤\u{fe0f}",
        "👍\u{1f3fd}",
        "👨\u{200d}👩\u{200d}👧",
        "🇨🇳",
        "1\u{fe0f}\u{20e3}",
    ] {
        let Some(shaped) = cache.shaped(14.0, unit) else {
            continue;
        };
        // Only these two compose in every emoji font; others may yield several glyphs.
        if matches!(unit, "❤\u{fe0f}" | "👍\u{1f3fd}") {
            assert_eq!(shaped.glyphs.len(), 1, "{unit:?}");
        }
        assert!(shaped.advance() > 0.0, "{unit:?}");
        let width = cache.measure(FontKind::Ui, FontStyle::default(), size, unit);
        assert!((width - shaped.advance() * size).abs() < 0.01);
        // Surrounding text adds linearly: measure and draw segment alike.
        let around = cache.measure(
            FontKind::Ui,
            FontStyle::default(),
            size,
            &format!("a{unit}b"),
        );
        let ends = cache.measure(FontKind::Ui, FontStyle::default(), size, "ab");
        assert!((around - ends - width).abs() < 0.01, "{unit:?}");
    }
    // Two layers, the second moving back, take one layer's width.
    let layered = Shaped {
        slot: 0,
        glyphs: vec![(1, 0.0, 0.0, 1.0), (2, -1.0, 0.0, 1.0)],
    };
    assert!((layered.advance() - 1.0).abs() < 1e-6);
    // Text presentation is not composed; its width is that of the visible characters.
    assert!(cache.shaped(14.0, "a\u{fe0f}").is_none());
    let plain = cache.measure(FontKind::Ui, FontStyle::default(), size, "a");
    let marked = cache.measure(FontKind::Ui, FontStyle::default(), size, "a\u{fe0f}");
    assert!((plain - marked).abs() < 0.01);
}

#[test]
fn the_sequence_cache_keeps_entries_in_use_across_generations() {
    let fonts = Fonts::load(&FontSet::default()).expect("the system has a monospace font");
    let mut cache = GlyphCache::new(fonts);
    let kept = "a\u{fe0f}";
    cache.shaped(14.0, kept);
    // `kept`, used while two generations fill, stays in the new one.
    for code in 0..2 * SEQUENCE_ENTRIES as u32 {
        let c = char::from_u32(0x4e00 + code).unwrap();
        cache.shaped(14.0, &format!("{c}\u{fe0f}"));
        cache.shaped(14.0, kept);
        assert!(cache.sequences[0].contains_key(kept));
    }
    assert!(cache.sequences[0].len() <= SEQUENCE_ENTRIES);
    assert!(cache.sequences[1].len() <= SEQUENCE_ENTRIES);
}

/// Per-character advances of shaped text come from the drawn line: they add up to the measured
/// width, and each running sum is where the next glyph is drawn.
#[test]
fn advances_of_shaped_text_follow_the_line() {
    let mut cache = GlyphCache::new(Fonts::load(&FontSet::default()).unwrap());
    let (kind, style, size) = (FontKind::Ui, FontStyle::default(), 24.0);
    let text = "AVATAR To";
    let chars: Vec<char> = text.chars().collect();
    let mut advances = Vec::new();
    cache.advances(kind, style, size, &chars, &mut advances);
    assert_eq!(advances.len(), chars.len());
    let sum: f32 = advances.iter().sum();
    let width = cache.measure(kind, style, size, text);
    assert!((sum - width).abs() < 1e-3, "{sum} {width}");

    let line = cache.line(kind, style, size, text, None);
    assert_eq!(line.glyphs.len(), chars.len(), "one glyph per letter");
    let mut pen = 0.0;
    for (glyph, advance) in line.glyphs.iter().zip(&advances) {
        assert!(
            (glyph.x - pen).abs() < 1e-3,
            "{} at {} not {pen}",
            glyph.base,
            glyph.x
        );
        pen += advance;
    }
    // System interface fonts kern these pairs, which per-character advances would miss.
    let plain: f32 = chars.iter().map(|&c| cache.lookup_styled(kind, style, size, c).advance).sum();
    if cfg!(target_vendor = "apple") {
        assert!(sum < plain - 1.0, "{sum} {plain}");
    }
}

/// Text laid out per character adds up to its measured width too, squeezed punctuation and
/// emoji sequences included.
#[test]
fn advances_of_unshaped_text_add_up_to_the_measured_width() {
    let mut cache = GlyphCache::new(Fonts::load(&FontSet::default()).unwrap());
    let (kind, style, size) = (FontKind::Ui, FontStyle::default(), 20.0);
    for text in ["你好，「世界」。", "1👍🏽2", "12:30"] {
        let chars: Vec<char> = text.chars().collect();
        let mut advances = Vec::new();
        cache.advances(kind, style, size, &chars, &mut advances);
        assert_eq!(advances.len(), chars.len(), "{text}");
        let sum: f32 = advances.iter().sum();
        let width = cache.measure(kind, style, size, text);
        assert!((sum - width).abs() < 1e-3, "{text}: {sum} {width}");
    }
}

fn contextual_fonts() -> FontSet {
    use std::sync::OnceLock;

    use crate::FontSpec;
    use crate::text::test_font::font_with_glyphs;

    const MARKS: &str = "‘’“”–—―‥…·‧※†‡•‰′″‵‾‐‖¡¿§¶․";
    static LATIN: OnceLock<Vec<u8>> = OnceLock::new();
    static CJK: OnceLock<Vec<u8>> = OnceLock::new();
    let latin = LATIN.get_or_init(|| {
        let glyphs: Vec<_> = (' '..='~')
            .chain(MARKS.chars())
            .chain("±≤★×".chars())
            .map(|c| (c, 500, [0, 0, 500, 700]))
            .collect();
        font_with_glyphs("TestContextLatin", &glyphs)
    });
    let cjk = CJK.get_or_init(|| {
        let glyphs: Vec<_> = "处不好仅你使用编写他说就走了中文的马丁路德01 ±≤★×。Ａ・ー￩"
            .chars()
            .chain(MARKS.chars())
            .map(|c| {
                let ink = match c {
                    '。' => [100, 0, 400, 300],
                    '“' => [600, 400, 900, 700],
                    '”' => [100, 400, 400, 700],
                    _ => [0, 0, 1000, 700],
                };
                (c, 1000, ink)
            })
            .collect();
        font_with_glyphs("TestContextCJK", &glyphs)
    });
    FontSet {
        ui: vec![FontSpec::Bytes(latin), FontSpec::Bytes(cjk)],
        mono: vec![FontSpec::Bytes(latin)],
        ..FontSet::default()
    }
}

fn check_run(text: &str, expected: &[f32]) {
    use crate::{Color, Font, Renderer};

    let font = Font::ui(20.0);
    let chars: Vec<_> = text.chars().collect();
    for scale in [1.0, 2.0] {
        let mut renderer =
            Renderer::offscreen_with(250.0, 40.0, scale, Color::hex(0), &contextual_fonts())
                .unwrap();
        renderer.draw(|frame| {
            let all = frame.bounds();
            let width = frame.measure(font, text);
            let advances = frame.advances(font, &chars);
            let pen = frame.text(font, (10.0, 30.0), text, Color::hex(0xffffff), all);
            let sum: f32 = advances.iter().sum();
            assert!(
                (width - sum).abs() < 0.01,
                "{text:?} at {scale}: {width} vs {sum}"
            );
            assert!(
                (width + 10.0 - pen).abs() < 0.01,
                "{text:?} at {scale}: pen {pen}"
            );
            assert_eq!(advances.len(), expected.len(), "{text:?} at {scale}");
            assert!(
                advances.iter().zip(expected).all(|(actual, want)| (actual - want).abs() < 0.01),
                "{text:?} at {scale}: {advances:?}, expected {expected:?}"
            );
            assert!((frame.advance(font, '—') - 10.0).abs() < 0.01);
        });
    }
}

fn check_contextual_marks(text: &str, expected: &[f32]) {
    use crate::text::line::is_complex;
    use crate::{Color, Font, Renderer};

    let font = Font::ui(20.0);
    let digits: String =
        text.chars().map(|c| if c.is_ascii_alphabetic() { '1' } else { c }).collect();
    let shaped = format!("a\n{text}");
    assert!(!is_complex(&digits), "{digits:?}");
    assert!(is_complex(&shaped), "{shaped:?}");
    for scale in [1.0, 2.0] {
        let mut renderer =
            Renderer::offscreen_with(400.0, 40.0, scale, Color::hex(0), &contextual_fonts())
                .unwrap();
        for run in [text, &digits, &shaped] {
            renderer.draw(|frame| {
                let all = frame.bounds();
                let width = frame.measure(font, run);
                let chars: Vec<_> = run.chars().collect();
                let advances = frame.advances(font, &chars);
                let pen = frame.text(font, (10.0, 30.0), run, Color::hex(0xffffff), all);
                assert!(
                    (width - advances.iter().sum::<f32>()).abs() < 0.01,
                    "{run:?}"
                );
                assert!((width + 10.0 - pen).abs() < 0.01, "{run:?}");
                let marks: Vec<_> = chars
                    .into_iter()
                    .zip(advances)
                    .filter_map(|(c, width)| contextual(c).then_some(width))
                    .collect();
                assert_eq!(marks.len(), expected.len(), "{run:?} at {scale}");
                assert!(
                    marks.iter().zip(expected).all(|(actual, want)| (actual - want).abs() < 0.01),
                    "{run:?} at {scale}: {marks:?}, expected {expected:?}"
                );
            });
            renderer.invalidate();
        }
    }
}

#[test]
fn contextual_quote_examples() {
    for (text, width) in [
        ("the word “你好” means", 10.0),
        ("使用“Rust”编写", 20.0),
        ("使用 “Rust” 编写", 20.0),
        ("他说“OK”就走了", 20.0),
        ("“Hello,” 他说", 20.0),
        ("“中文” is Chinese", 10.0),
        ("“你A”", 20.0),
        ("“A你”", 20.0),
        ("“Apple 的 iPhone”", 20.0),
        ("“Hello”", 10.0),
    ] {
        check_contextual_marks(text, &[width; 2]);
    }
}

#[test]
fn contextual_dash_and_other_mark_examples() {
    for (text, expected) in [
        ("处——不", &[20.0, 20.0][..]),
        ("处—不", &[20.0]),
        ("好…", &[20.0]),
        ("中文 — 中文", &[20.0]),
        ("中文—English", &[10.0]),
        ("English—中文", &[10.0]),
        ("wait…中文", &[10.0]),
        ("English——中文", &[20.0, 20.0]),
        ("English……中文", &[20.0, 20.0]),
        ("中文—–English", &[10.0, 10.0]),
        ("马丁·路德", &[20.0]),
        ("a·b", &[10.0]),
    ] {
        check_contextual_marks(text, expected);
    }
    for mark in "–—―‥…·‧※†‡•‰′″‵‾‐‖¡¿§¶․".chars() {
        check_contextual_marks(&format!("好 {mark} 不"), &[20.0]);
        let mixed = if matches!(mark, '·' | '‧') {
            20.0
        } else {
            10.0
        };
        check_contextual_marks(&format!("好 {mark} a"), &[mixed]);
    }
}

#[test]
fn contextual_nested_and_unpaired_quotes() {
    for (text, expected) in [
        ("好 “a “你” b” 不", &[20.0, 10.0, 10.0, 20.0][..]),
        ("a ‘好 ‘x’ 不’ b", &[10.0, 20.0, 20.0, 10.0]),
        ("“‘你好’”", &[20.0; 4]),
        ("“你好", &[20.0]),
        ("好“", &[20.0]),
        ("”好", &[20.0]),
        ("好”", &[20.0]),
        ("好“a", &[20.0]),
        ("好”a", &[10.0]),
        ("a“好", &[10.0]),
        ("a”好", &[20.0]),
    ] {
        check_contextual_marks(text, expected);
    }
}

#[test]
fn contextual_apostrophes() {
    for (text, expected) in [
        ("don’t", &[10.0][..]),
        ("中文’s", &[10.0]),
        ("你’好", &[20.0]),
        ("‘don’t’", &[10.0; 3]),
        ("好 ‘don’t’ 不", &[20.0, 10.0, 20.0]),
    ] {
        check_contextual_marks(text, expected);
    }
}

#[test]
fn contextual_search_stops_at_line_breaks_and_the_scan_limit() {
    for stop in ['\n', '\r', '\u{2028}', '\u{2029}'] {
        check_contextual_marks(&format!("好 “a{stop}a” b"), &[20.0, 10.0]);
        check_contextual_marks(&format!("好{stop} ——a"), &[10.0; 2]);
    }
    let edge = " ".repeat(255);
    check_contextual_marks(&format!("好 “{edge}” a"), &[20.0; 2]);
    check_contextual_marks(&format!("好{edge}——a"), &[20.0, 10.0]);
    check_contextual_marks(&format!("a——{edge}好"), &[10.0, 20.0]);
    let gap = " ".repeat(257);
    check_contextual_marks(&format!("好 “{gap}” a"), &[20.0, 10.0]);
    check_contextual_marks(&format!("好{gap}——"), &[10.0; 2]);
}

#[test]
fn contextual_punctuation_can_use_the_following_font() {
    check_run("——不仅", &[20.0; 4]);
    check_run("——不仅a", &[20.0, 20.0, 20.0, 20.0, 10.0]);
    for text in ["Ａ——", "・——", "ー——"] {
        check_run(text, &[20.0; 3]);
    }
    check_run("￩——a", &[20.0, 10.0, 10.0, 10.0]);
    check_run("好1—— 好", &[20.0, 10.0, 20.0, 20.0, 10.0, 20.0]);
}

#[test]
fn contextual_runs_keep_the_stack_order_for_other_neutral_characters() {
    check_run("好1 ±≤★×", &[20.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0]);
    check_run(
        "a好1 ±≤★×",
        &[10.0, 20.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0],
    );
    check_run("a好 不", &[10.0, 20.0, 10.0, 20.0]);
    check_run("aＡ1", &[10.0, 20.0, 10.0]);
}

#[test]
fn contextual_quotes_squeeze_using_the_drawn_glyph() {
    check_run("好。”a", &[20.0, 20.0, 10.0, 10.0]);
    check_run("好。”", &[20.0, 10.0, 20.0]);
}

#[test]
fn contextual_carets_use_the_full_run() {
    use crate::{Color, Direction, Font, Renderer};

    let renderer =
        Renderer::offscreen_with(250.0, 40.0, 1.0, Color::hex(0), &contextual_fonts()).unwrap();
    let fonts = renderer.font_system();
    let font = Font::ui(20.0);
    for (text, expected) in [("——好", [0.0, 20.0, 40.0]), ("好。”", [0.0, 20.0, 30.0])] {
        for ((at, _), x) in text.char_indices().zip(expected) {
            let actual = fonts.caret_x(font, text, Direction::Ltr, at);
            assert!(
                (actual - x).abs() < 0.01,
                "{text:?} at {at}: {actual} vs {x}"
            );
            assert_eq!(
                fonts.index_at(font, text, Direction::Ltr, x),
                at,
                "{text:?}"
            );
        }
    }
}

#[test]
fn contextual_ranges_keep_the_whole_run_decisions() {
    use crate::{Color, Font, Renderer};

    let font = Font::ui(20.0);
    let ink = Color::hex(0xffffff);
    for scale in [1.0, 2.0] {
        let mut renderer =
            Renderer::offscreen_with(250.0, 40.0, scale, Color::hex(0), &contextual_fonts())
                .unwrap();
        renderer.draw(|frame| {
            for (text, split, mark_width) in [
                ("好——a", "好—", 20.0),
                ("a好\n——a", "a好\n", 10.0),
                ("a “你好” b", "a “", 10.0),
                ("“你好”", "“你", 20.0),
                ("你—\u{2003}好", "你", 20.0),
                // `。` loses its right blank against the `”` after the range.
                ("好。”", "好。", 20.0),
                ("a好。”", "a好。", 20.0),
            ] {
                let all = frame.bounds();
                let chars: Vec<_> = text.chars().collect();
                let widths = frame.advances(font, &chars);
                for (&c, &width) in chars.iter().zip(&widths) {
                    if contextual(c) {
                        assert_eq!(width, mark_width, "{text:?}");
                    }
                }
                let width = frame.measure(font, text);
                let mut pen = 0.0;
                for range in [0..split.len(), split.len()..text.len()] {
                    let font = if range.start == 0 {
                        font
                    } else {
                        font.italic()
                    };
                    let start = text[..range.start].chars().count();
                    let end = text[..range.end].chars().count();
                    let advances = frame.advances_in(font, text, range.clone());
                    assert_eq!(advances, widths[start..end], "{text:?} {range:?}");
                    let measured = frame.measure_in(font, text, range.clone());
                    assert!((measured - advances.iter().sum::<f32>()).abs() < 0.01);
                    let next = frame.text_in(font, (pen, 30.0), text, range, ink, all);
                    assert!((next - pen - measured).abs() < 0.01, "{text:?}");
                    pen = next;
                }
                assert!((pen - width).abs() < 0.01, "{text:?}");
            }
        });
    }
}

#[test]
fn contextual_slices_do_not_share_a_line_with_different_fonts() {
    use crate::{Color, Font, Renderer};

    let font = Font::ui(20.0);
    let ink = Color::hex(0xffffff);
    let text = "好——a";
    let range = "好—".len()..text.len();
    for contextual_first in [false, true] {
        let mut renderer =
            Renderer::offscreen_with(250.0, 40.0, 1.0, Color::hex(0), &contextual_fonts()).unwrap();
        renderer.draw(|frame| {
            let all = frame.bounds();
            for use_context in [contextual_first, !contextual_first, contextual_first] {
                let (width, advances, pen, dash) = if use_context {
                    (
                        frame.measure_in(font, text, range.clone()),
                        frame.advances_in(font, text, range.clone()),
                        frame.text_in(font, (0.0, 30.0), text, range.clone(), ink, all),
                        20.0,
                    )
                } else {
                    let slice = &text[range.clone()];
                    (
                        frame.measure(font, slice),
                        frame.advances(font, &['—', 'a']),
                        frame.text(font, (0.0, 30.0), slice, ink, all),
                        10.0,
                    )
                };
                assert_eq!(advances, [dash, 10.0]);
                assert_eq!(width, dash + 10.0);
                assert_eq!(pen, width);
            }
        });
    }
}

#[test]
fn contextual_slices_reuse_their_line_where_the_context_agrees() {
    use std::rc::Rc;

    let mut cache = GlyphCache::new(Fonts::load(&contextual_fonts()).unwrap());
    let face = (FontKind::Ui, FontStyle::default(), 20.0);
    let (slice, text, other) = ("“OK”", "他说“OK”就走了", "他说“OK” then");
    let start = "他说".len();
    let first = cache.line_in(face, slice, (text, start), None);
    let again = cache.line_in(face, slice, (text, start), None);
    assert!(Rc::ptr_eq(&first, &again));
    // Still CJK quotes: `说` is outside the pair.
    let agreeing = cache.line_in(face, slice, (other, start), None);
    assert!(Rc::ptr_eq(&first, &agreeing));
    let alone = cache.line_in(face, slice, (slice, 0), None);
    assert!(!Rc::ptr_eq(&first, &alone));
    assert_eq!(first.width, 60.0);
    assert_eq!(alone.width, 40.0);
}

#[test]
fn monospaced_text_keeps_its_own_punctuation() {
    use crate::{Color, Font, Renderer};

    let fonts = FontSet {
        mono: contextual_fonts().ui,
        ..contextual_fonts()
    };
    let font = Font::mono(20.0);
    let mut renderer = Renderer::offscreen_with(250.0, 40.0, 1.0, Color::hex(0), &fonts).unwrap();
    renderer.draw(|frame| {
        for text in ["好—好“你”", "a\n好—好“你”"] {
            let chars: Vec<_> = text.chars().collect();
            let marks: Vec<_> = chars
                .iter()
                .zip(frame.advances(font, &chars))
                .filter_map(|(&c, width)| contextual(c).then_some(width))
                .collect();
            assert_eq!(marks, [10.0; 3], "{text:?}");
        }
    });
}

#[test]
fn contextual_ranges_require_valid_utf8_boundaries() {
    use std::panic::{AssertUnwindSafe, catch_unwind};

    use crate::{Color, Font, Renderer};

    let font = Font::ui(20.0);
    let ink = Color::hex(0xffffff);
    let mut renderer =
        Renderer::offscreen_with(250.0, 40.0, 1.0, Color::hex(0), &contextual_fonts()).unwrap();
    renderer.draw(|frame| {
        let all = frame.bounds();
        let text = "a好";
        for range in [0..text.len() + 1, 0..2, Range { start: 1, end: 0 }] {
            assert!(
                catch_unwind(AssertUnwindSafe(|| {
                    frame.text_in(font, (0.0, 30.0), text, range.clone(), ink, all)
                }))
                .is_err()
            );
            assert!(
                catch_unwind(AssertUnwindSafe(|| {
                    frame.measure_in(font, text, range.clone())
                }))
                .is_err()
            );
            assert!(
                catch_unwind(AssertUnwindSafe(|| {
                    frame.advances_in(font, text, range)
                }))
                .is_err()
            );
        }
    });
}

#[test]
fn contextual_quotes_require_both_glyphs_in_the_chosen_font() {
    use std::sync::OnceLock;

    use crate::text::test_font::font_with_glyphs;
    use crate::{Color, Font, FontSpec, Renderer};

    static FOLLOWING: OnceLock<Vec<u8>> = OnceLock::new();
    let following = FOLLOWING.get_or_init(|| {
        let glyphs: Vec<_> = "文“”".chars().map(|c| (c, 750, [0, 0, 750, 700])).collect();
        font_with_glyphs("TestContextFollowing", &glyphs)
    });
    static PRECEDING: OnceLock<Vec<u8>> = OnceLock::new();
    let preceding = PRECEDING.get_or_init(|| {
        let glyphs: Vec<_> = "汉“".chars().map(|c| (c, 1000, [0, 0, 1000, 700])).collect();
        font_with_glyphs("TestContextPreceding", &glyphs)
    });
    let mut fonts = contextual_fonts();
    fonts.ui.truncate(1);
    fonts.ui.extend([FontSpec::Bytes(preceding), FontSpec::Bytes(following)]);
    let mut renderer = Renderer::offscreen_with(250.0, 40.0, 1.0, Color::hex(0), &fonts).unwrap();
    renderer.draw(|frame| {
        for text in ["汉“a”文", "汉“1”文", "文“a”汉", "文“1”汉"] {
            let indices = [1, 3];
            for font in [Font::ui(20.0), Font::ui(20.0).bold()] {
                let chars: Vec<_> = text.chars().collect();
                let advances = frame.advances(font, &chars);
                let drawn = frame.text(
                    font,
                    (0.0, 30.0),
                    text,
                    Color::hex(0xffffff),
                    frame.bounds(),
                );
                let width = frame.measure(font, text);
                assert!((width - drawn).abs() < 0.01, "{text:?}");
                assert!(
                    (width - advances.iter().sum::<f32>()).abs() < 0.01,
                    "{text:?}"
                );
                for index in indices {
                    let size = font.parts().2;
                    let widen = size * widening(font.parts().1.step.max(0) as u8);
                    assert!((advances[index] - 15.0 - widen).abs() < 0.01, "{text:?}");
                }
            }
        }
    });
}

fn optical_cache() -> GlyphCache {
    static FONT: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let fonts = FontSet {
        ui: vec![crate::FontSpec::Bytes(
            FONT.get_or_init(crate::text::test_font::optical_font),
        )],
        ..FontSet::default()
    };
    GlyphCache::new(Fonts::load(&fonts).unwrap())
}

#[test]
fn optical_size_changes_advances_and_cached_word_shapes() {
    let mut cache = optical_cache();
    let kind = FontKind::Ui;
    let style = crate::text::FontStyle {
        step: 0,
        italic: false,
        tabular: false,
        spacing: 0,
    };
    for (size, width) in [
        (20.0, 10.0),
        (40.0, 28.0),
        (20.0, 10.0),
        (30.0, 16.5),
        (80.0, 56.0),
    ] {
        let measured = cache.measure(kind, style, size, "A");
        assert!(
            (measured - width).abs() < 0.01,
            "{size}px: {measured} != {width}"
        );
        let metrics = cache.metrics(kind, size);
        assert!(
            (metrics.cell - width).abs() < 0.01,
            "{size}px: {:?}",
            metrics.cell
        );
        let line = cache.line(kind, style, size, "AA", None);
        assert!(
            (line.width - 2.0 * width).abs() < 0.01,
            "{size}px: {:?}",
            line.width
        );
    }
}

#[test]
fn glyph_masks_at_the_same_pixel_size_keep_their_optical_sizes() {
    let mut cache = optical_cache();
    let slot = cache.fonts.primary(FontKind::Ui);
    let glyph = cache.fonts.face(slot).unwrap().glyph('A');
    let key = GlyphKey {
        slot,
        glyph,
        size: 160,
        subpixel: 0,
        oblique: false,
        widen: 0,
        squeeze: 0,
        fit: 0,
        brightness_bin: 0,
        raster: Raster::Grayscale,
        hinted: false,
    };

    // The same 40 physical pixels at 2x, 1x, and 2x again.
    let gamma = std::array::from_fn(|i| i as u8);
    for (size, width) in [(20.0, 18), (40.0, 26), (20.0, 18)] {
        let mask = cache.get(key, 40.0, size, &gamma).unwrap();
        assert_eq!(mask.width, width, "logical size {size}");
    }
}

/// Asserts that `text` cut at each character adds up to the whole: each running sum of its
/// advances is where drawing up to there ends, and the rest drawn from there ends with it.
fn assert_cuts_add_up(fonts: &FontSet, text: &str) -> Vec<f32> {
    use crate::{Color, Font, Renderer};

    let font = Font::ui(20.0);
    let ink = Color::hex(0xffffff);
    let mut renderer = Renderer::offscreen_with(250.0, 40.0, 1.0, Color::hex(0), fonts).unwrap();
    let mut advances = Vec::new();
    renderer.draw(|frame| {
        let all = frame.bounds();
        let width = frame.measure(font, text);
        advances = frame.advances_in(font, text, 0..text.len());
        let mut sum = 0.0;
        for (i, (at, _)) in text.char_indices().enumerate() {
            let end = frame.text_in(font, (0.0, 30.0), text, 0..at, ink, all);
            assert!(
                (end - sum).abs() < 0.01,
                "{text:?} up to {at}: {end} vs {sum}"
            );
            let rest = frame.text_in(font, (end, 30.0), text, at..text.len(), ink, all);
            assert!(
                (rest - width).abs() < 0.01,
                "{text:?} from {at}: {rest} vs {width}"
            );
            sum += advances[i];
        }
    });
    advances
}

#[test]
fn ranges_cut_anywhere_add_up_to_the_whole_text() {
    use std::sync::OnceLock;

    use crate::FontSpec;
    use crate::text::test_font::font_with_kerning;

    static KERNED: OnceLock<Vec<u8>> = OnceLock::new();
    let kerned = KERNED.get_or_init(|| font_with_kerning("TestKerned", "AV", &[('A', 'V', -100)]));
    let font = |bytes: &'static [u8]| FontSet {
        ui: vec![FontSpec::Bytes(bytes)],
        ..FontSet::default()
    };
    // Kerned across a cut.
    assert_cuts_add_up(&font(kerned), "AVA");
    // Inter draws `->` as one arrow, which belongs to the range holding `-`.
    let inter = include_bytes!("../../../../../assets/fonts/Inter-Regular.ttf");
    assert_eq!(assert_cuts_add_up(&font(inter), "a->b")[2], 0.0);
    // Both opening quotes are blank on the left: the second loses its blank, which comes off the
    // first, as per-character layout of the same marks gives.
    let squeezed = assert_cuts_add_up(&contextual_fonts(), "他说““OK");
    assert_eq!(squeezed[..4], [20.0, 20.0, 10.0, 20.0]);
}

/// With a font in the repository: one with programming ligatures is not on every machine.
#[test]
fn a_ligature_asked_for_again_is_the_one_shaped() {
    let inter = include_bytes!("../../../../../assets/fonts/Inter-Regular.ttf");
    let set = FontSet {
        ui: vec![crate::FontSpec::Bytes(inter)],
        ..FontSet::default()
    };
    let mut cache = GlyphCache::new(Fonts::load(&set).unwrap());
    let arrow = cache.ligatures(FontKind::Ui, false, 14.0, "->").expect("Inter draws an arrow");
    let again = cache.ligatures(FontKind::Ui, false, 14.0, "->").unwrap();
    assert!(std::rc::Rc::ptr_eq(&arrow, &again));
    // Nothing to substitute is remembered too, and other runs are not taken for it.
    assert!(cache.ligatures(FontKind::Ui, false, 14.0, "ab").is_none());
    assert!(cache.ligatures(FontKind::Ui, false, 14.0, "ab").is_none());
    assert!(cache.ligatures(FontKind::Ui, false, 14.0, "->").is_some());
}

/// A sequence is shaped by the configured color emoji font when that has every character of it
/// that is drawn, else by the platform's.
#[test]
fn emoji_sequences_take_the_configured_font_that_has_them() {
    use crate::text::test_font::flag_font;

    // Regional indicators A, C and N and the white flag, each 500 units wide; C and N in a row
    // are one glyph 900 units wide.
    let chars = ['\u{1f1e6}', '\u{1f1e8}', '\u{1f1f3}', '🏳'];
    let flags = flag_font("CpuiFlags", &chars, ['\u{1f1e8}', '\u{1f1f3}']);
    let set = FontSet {
        mono: vec![crate::FontSpec::Bytes(flags.leak())],
        ..FontSet::default()
    };
    let mut cache = GlyphCache::new(Fonts::load(&set).expect("the system has an interface font"));
    let (configured, _) = cache.fonts.emoji_face("🇨🇳").expect("the font is built in");
    let platform = cache.fonts.emoji_face("😀").map(|(slot, _)| slot);
    assert_ne!(platform, Some(configured));
    // The font's rule joins the two letters of its flag, and no others.
    let flag = cache.shaped(14.0, "🇨🇳").expect("the font has both letters");
    assert_eq!((flag.slot, flag.glyphs.len()), (configured, 1));
    assert!((flag.advance() - 0.9).abs() < 0.01, "{:?}", flag.glyphs);
    let letters = cache.shaped(14.0, "🇨🇦").expect("the font has both letters");
    assert_eq!((letters.slot, letters.glyphs.len()), (configured, 2));
    assert!(
        (letters.advance() - 1.0).abs() < 0.01,
        "{:?}",
        letters.glyphs
    );
    // The selector is not drawn, so the font need not have it.
    let white = cache.shaped(14.0, "🏳\u{fe0f}").expect("the font has the flag");
    assert_eq!((white.slot, white.glyphs.len()), (configured, 1));
    // A sequence it has only part of, or none of, is left to the platform's font, which may
    // compose it; without one it is drawn per character.
    for unit in ["🏳\u{fe0f}\u{200d}🌈", "😀\u{fe0f}"] {
        let other = cache.shaped(14.0, unit).map(|shaped| shaped.slot);
        assert!(other.is_none() || other == platform, "{unit}: {other:?}");
    }
}

#[test]
fn a_space_after_an_emoji_takes_the_text_font() {
    let fonts = Fonts::load(&FontSet::default()).expect("the system has a monospace font");
    let mut cache = GlyphCache::new(fonts);
    // Nothing to compare without a color emoji font.
    if cache.fonts.emoji_face("😀").is_none() {
        return;
    }
    let style = FontStyle::default();
    let space = cache.lookup_styled(FontKind::Ui, style, 14.0, ' ').advance;
    let mut advances = Vec::new();
    // The letter makes the text shaped.
    cache.advances(FontKind::Ui, style, 14.0, &['🔍', ' ', 'a'], &mut advances);
    assert!(
        (advances[1] - space).abs() < 0.01,
        "{advances:?} vs {space}"
    );
}

#[test]
fn changing_fonts_lays_out_the_same_text_again() {
    let mut cache = optical_cache();
    let face = (FontKind::Ui, FontStyle::default(), 40.0);
    assert_eq!(cache.measure_in(face, "AA", 0..1), 28.0);
    cache.set_fonts(Fonts::load(&contextual_fonts()).unwrap());
    assert_eq!(cache.measure_in(face, "AA", 0..1), 20.0);
}

#[test]
fn the_gasp_table_tells_where_to_grid_fit() {
    let gasp = |version: u16, ranges: &[(u16, u16)]| -> Vec<u8> {
        let head = [version, ranges.len() as u16];
        let words = head.into_iter().chain(ranges.iter().flat_map(|&(max, flags)| [max, flags]));
        words.flat_map(u16::to_be_bytes).collect()
    };
    // As Microsoft YaHei: antialiased text grid-fitted up to 21 pixels per em, not above.
    let yahei = gasp(1, &[(8, 0x0e), (21, 0x07), (0xffff, 0x0b)]);
    let fits = |ppem| grid_fits_at(Some(&yahei), ppem);
    assert!(fits(12) && fits(21) && !fits(22) && !fits(40));
    // Version 0 tells only for the older font smoothing, which antialiased text then follows.
    assert!(!grid_fits_at(Some(&gasp(0, &[(0xffff, 0x02)])), 16));
    // Without a table, or with a short one, fonts are grid-fitted as before.
    assert!(grid_fits_at(None, 16) && grid_fits_at(Some(&[0, 1]), 16));
}

#[test]
fn open_type_features_substitute_cell_glyphs() {
    use crate::FontFeature;
    use crate::FontFeatures;
    use crate::FontSpec;
    use crate::text::test_font::font_with_substitution;

    let bytes: &'static [u8] = Box::leak(
        font_with_substitution(
            "TestFeatures",
            &[('a', 500, [0, 0, 500, 700]), ('b', 700, [0, 0, 700, 700])],
            b"ss01",
            'a',
            'b',
        )
        .into_boxed_slice(),
    );
    let features = FontFeatures {
        mono: vec![FontFeature::on(*b"ss01")],
        ..FontFeatures::default()
    };
    let set = FontSet {
        ui: vec![FontSpec::Bytes(bytes)],
        mono: vec![FontSpec::Bytes(bytes)],
        features,
        ..FontSet::default()
    };
    let mut cache = GlyphCache::new(Fonts::load(&set).expect("the test fonts load"));
    let style = FontStyle::default();
    let ui = cache.lookup_styled(FontKind::Ui, style, 20.0, 'a');
    let mono = cache.lookup_styled(FontKind::Mono, style, 20.0, 'a');
    assert_eq!((ui.slot, ui.glyph, ui.advance), (mono.slot, 1, 10.0));
    assert_eq!((mono.glyph, mono.advance), (2, 14.0));
    // Characters the feature does not replace keep their own glyph.
    let other = cache.lookup_styled(FontKind::Mono, style, 20.0, 'b');
    assert_eq!((other.glyph, other.advance), (2, 14.0));
}
