//! Tests of punctuation squeezing and its agreement with drawing, carets and selection.

use super::*;
use crate::{Color, Direction, Font, FontSet, Renderer};

const SIZE: f32 = 20.0;

const FACE: Font = Font::ui(SIZE);

/// With Simplified Chinese fonts: those of other languages shape punctuation their own way.
fn renderer() -> Renderer {
    let fonts = FontSet {
        cjk_language: Some("zh-CN".into()),
        ..FontSet::default()
    };
    Renderer::offscreen_with(400.0, 40.0, 1.0, Color::hex(0xffffff), &fonts).unwrap()
}

#[test]
fn the_blank_half_is_the_side_the_ink_does_not_cross() {
    assert_eq!(blank_of((0.1, 0.35), 1.0), Blank::Right);
    assert_eq!(blank_of((0.6, 0.9), 1.0), Blank::Left);
    // Centered periods (Traditional Chinese) and colons (Japanese), and filled glyphs.
    assert_eq!(blank_of((0.35, 0.65), 1.0), Blank::Neither);
    assert_eq!(blank_of((0.05, 0.95), 1.0), Blank::Neither);
    // Slightly past the midline still counts.
    assert_eq!(blank_of((0.1, 0.53), 1.0), Blank::Right);
}

#[test]
fn only_punctuation_is_a_candidate() {
    for c in [
        '，', '。', '、', '「', '」', '（', '）', '《', '》', '：', '！', '“', '”',
    ] {
        assert!(candidate(c), "{c}");
    }
    for c in ['中', 'a', ',', '.', '…', '—', '·', '１', 'Ａ'] {
        assert!(!candidate(c), "{c}");
    }
}

/// Two adjacent `PingFang` SC marks take 1.5 em. A space or ideograph breaks the pair.
#[cfg(target_os = "macos")]
#[test]
fn adjacent_full_width_punctuation_drops_half_a_blank() {
    let r = renderer();
    let width = |text: &str| r.font_system().measure(Font::ui(SIZE), text) / SIZE;
    let near = |a: f32, b: f32| (a - b).abs() < 0.02;
    for pair in ["。」", "）（", "（「", "，「", "」。", "）、"] {
        assert!(near(width(pair), 1.5), "{pair}：{}", width(pair));
    }
    for apart in ["中。", "。中", "「中」"] {
        let sum: f32 = apart.chars().map(|c| width(&c.to_string())).sum();
        assert!(near(width(apart), sum), "{apart}");
    }
    // The closing quote takes the font of the CJK text before it in both runs.
    let sum = width("。") + width(" ") + width("好”") - width("好");
    assert!(near(width("。 ”"), sum));
}

/// Carets and selection match drawing, and hit testing returns the same byte position.
#[test]
fn caret_selection_and_hits_follow_the_squeezed_glyphs() {
    let r = renderer();
    let text = "他说：「你好。」（完）";
    let mut end = 0.0;
    let mut renderer = renderer();
    renderer.draw(|frame| {
        let all = frame.bounds();
        end = frame.text(Font::ui(SIZE), (0.0, 30.0), text, Color::hex(0), all);
    });
    let width = r.font_system().measure(Font::ui(SIZE), text);
    assert!((end - width).abs() < 0.01, "{end} {width}");

    let boundaries: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
    let xs: Vec<f32> = boundaries
        .iter()
        .map(|&i| r.font_system().caret_x(FACE, text, Direction::Ltr, i))
        .collect();
    assert!(xs.windows(2).all(|w| w[1] > w[0]), "{xs:?}");
    assert!((xs[xs.len() - 1] - width).abs() < 0.01);
    for (&i, &x) in boundaries.iter().zip(&xs) {
        assert_eq!(
            r.font_system().index_at(FACE, text, Direction::Ltr, x),
            i,
            "{x}"
        );
        let mut spans = Vec::new();
        r.font_system()
            .selection_spans(FACE, text, Direction::Ltr, 0..i, |a, b| spans.push((a, b)));
        if i > 0 {
            assert_eq!(spans.len(), 1);
            assert!((spans[0].1 - x).abs() < 0.01);
        }
    }
}
