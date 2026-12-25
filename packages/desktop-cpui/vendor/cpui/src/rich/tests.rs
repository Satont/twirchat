//! Measuring across runs, keeping tags whole, and the order of the pieces of a line.

use cpui_render::{Direction, Font, FontSet, FontSystem};

use super::{Line, Piece, Run, RunKind, RunWidths, has_rtl};
use crate::wrap::{Measure, break_lines};

const SIZE: f32 = 14.0;

fn fonts() -> FontSystem {
    FontSystem::new(&FontSet::default()).unwrap()
}

/// Runs of `kind` and padding `pad` over `text`, cut at `cuts`.
fn runs(text: &str, cuts: &[(usize, RunKind, f32)]) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut from = 0;
    for (i, &(to, kind, pad)) in cuts.iter().enumerate() {
        let to = if i + 1 == cuts.len() { text.len() } else { to };
        let mut run = Run::new((from as u32, to as u32), kind);
        run.look.font = Font::ui(SIZE);
        run.look.pad = pad;
        runs.push(run);
        from = to;
    }
    runs
}

#[test]
fn a_range_measures_as_its_runs_with_their_padding() {
    let fonts = fonts();
    let text = "plain code";
    let runs = runs(text, &[(6, RunKind::Text, 0.0), (10, RunKind::Code, 4.0)]);
    let mut widths = RunWidths {
        fonts: &fonts,
        runs: &runs,
        base: 0,
        font: Font::ui(SIZE),
    };
    let m = |s: &str| fonts.measure(Font::ui(SIZE), s);
    let whole = widths.width(text, 0..text.len());
    assert!((whole - (m("plain ") + m("code") + 8.0)).abs() < 0.01);
    // Only the side of a run inside the range has its padding.
    let start = widths.width(text, 3..8);
    assert!((start - (m("in ") + m("co") + 4.0)).abs() < 0.01);
    assert_eq!(widths.width(text, 3..3), 0.0);
}

#[test]
fn a_tag_keeps_its_words_together_and_breaks_beside() {
    let fonts = fonts();
    let text = "ask @ada lovelace now";
    let cuts = [
        (4, RunKind::Text, 0.0),
        (17, RunKind::Tag, 6.0),
        (0, RunKind::Text, 0.0),
    ];
    let runs = runs(text, &cuts);
    let widths = RunWidths {
        fonts: &fonts,
        runs: &runs,
        base: 0,
        font: Font::ui(SIZE),
    };
    assert!(!widths.glued(4) && widths.glued(9) && !widths.glued(17));
    let tag = widths_of(&fonts, &runs, text, 4..17);
    let mut lines = Vec::new();
    // Room for "ask @ada" but not the whole tag.
    let narrow = tag - 1.0 + fonts.measure(Font::ui(SIZE), "ask ");
    break_lines(text, narrow, widths, |r| lines.push(&text[r]));
    assert_eq!(lines, ["ask", "@ada lovelace", "now"]);
}

fn widths_of(fonts: &FontSystem, runs: &[Run], text: &str, range: std::ops::Range<usize>) -> f32 {
    let mut widths = RunWidths {
        fonts,
        runs,
        base: 0,
        font: Font::ui(SIZE),
    };
    widths.width(text, range)
}

#[test]
fn right_to_left_text_is_found() {
    assert!(has_rtl("hello שלום"));
    assert!(has_rtl("مرحبا"));
    assert!(has_rtl("a\u{2067}b"));
    assert!(!has_rtl("hello, 你好, café"));
}

/// Lays out all of `text` as one line in `dir`.
fn lay_out(fonts: &FontSystem, text: &str, runs: &[Run], dir: Direction) -> Vec<Piece> {
    let line = Line {
        fonts,
        strings: text,
        runs,
        first_run: 0,
        font: Font::ui(SIZE),
    };
    let (mut order, mut pieces) = (Vec::new(), Vec::new());
    let width = line.lay_out((0, text.len() as u32), dir, 0, &mut order, &mut pieces);
    let last = pieces.last().map_or(0.0, |p| p.x + p.w + p.pads.1);
    assert!((width - last).abs() < 0.01, "pieces fill the line");
    assert!(pieces.windows(2).all(|w| w[0].x < w[1].x), "left to right");
    pieces
}

#[test]
fn pieces_follow_the_visual_order() {
    let fonts = fonts();
    let text = "abc שלום עולם def";
    let cuts = [
        (4, RunKind::Text, 0.0),
        (13, RunKind::Link, 0.0),
        (0, RunKind::Text, 0.0),
    ];
    let runs = runs(text, &cuts);
    let parts = |pieces: &[Piece]| -> Vec<String> {
        (pieces.iter())
            .map(|p| text[p.text.0 as usize..p.text.1 as usize].to_owned())
            .collect()
    };
    // The Hebrew words read from the right, so the run holding the first is the right piece.
    let pieces = lay_out(&fonts, text, &runs, Direction::Ltr);
    assert_eq!(parts(&pieces), ["abc ", "עולם", "שלום ", " def"]);
    let rtl: Vec<_> = pieces.iter().map(|p| p.rtl).collect();
    assert_eq!(rtl, [false, true, true, false]);
    // In a right-to-left paragraph "def" ends the line, on its left.
    let pieces = lay_out(&fonts, text, &runs, Direction::Rtl);
    assert_eq!(parts(&pieces).first().map(String::as_str), Some("def"));
    assert_eq!(parts(&pieces).last().map(String::as_str), Some("abc"));
}

#[test]
fn padding_goes_on_the_outer_sides_of_a_run() {
    let fonts = fonts();
    let text = "run code";
    let runs = runs(text, &[(4, RunKind::Text, 0.0), (8, RunKind::Code, 4.0)]);
    let pieces = lay_out(&fonts, text, &runs, Direction::Ltr);
    assert_eq!(pieces[1].pads, (4.0, 4.0));
    // A run broken over two lines has room only where it starts and where it ends.
    let line = Line {
        fonts: &fonts,
        strings: text,
        runs: &runs,
        first_run: 0,
        font: Font::ui(SIZE),
    };
    let (mut order, mut pieces) = (Vec::new(), Vec::new());
    line.lay_out((0, 6), Direction::Ltr, 0, &mut order, &mut pieces);
    line.lay_out((6, 8), Direction::Ltr, 1, &mut order, &mut pieces);
    let pads: Vec<_> = pieces.iter().map(|p| p.pads).collect();
    assert_eq!(pads, [(0.0, 0.0), (4.0, 0.0), (0.0, 4.0)]);
}

#[test]
fn a_tab_reaches_its_stop_from_the_start_of_the_line_across_runs() {
    let fonts = fonts();
    let text = "ii\tc";
    let runs = runs(text, &[(1, RunKind::Text, 0.0), (4, RunKind::Link, 0.0)]);
    let stop = 4.0 * fonts.measure(Font::ui(SIZE), "0");
    // The second run starts after the first "i", yet its tab ends where one of the whole line would.
    let pieces = lay_out(&fonts, text, &runs, Direction::Ltr);
    assert_eq!(pieces.last().unwrap().x, stop);
    let whole = widths_of(&fonts, &runs, text, 0..text.len());
    assert_eq!(whole, stop + fonts.measure(Font::ui(SIZE), "c"));
}

#[test]
fn a_word_split_across_runs_of_one_font_is_shaped_as_one() {
    let fonts = fonts();
    // An Arabic word is laid out at its joined width whether it comes in one run or two of the
    // same font, so its letters keep the forms they take within the word.
    let word = "مرحبا";
    let whole = {
        let mut run = Run::new((0, word.len() as u32), RunKind::Text);
        run.look.font = Font::ui(SIZE);
        vec![run]
    };
    let expected: f32 = lay_out(&fonts, word, &whole, Direction::Rtl).iter().map(|p| p.w).sum();
    for at in [2, 4, 6] {
        let mut first = Run::new((0, at), RunKind::Text);
        first.look.font = Font::ui(SIZE);
        let mut second = Run::new((at, word.len() as u32), RunKind::Text);
        second.look.font = Font::ui(SIZE);
        let split: f32 = lay_out(&fonts, word, &[first, second], Direction::Rtl)
            .iter()
            .map(|p| p.w)
            .sum();
        assert!(
            (split - expected).abs() < 0.01,
            "split at {at}: {split} against {expected}"
        );
    }
}
