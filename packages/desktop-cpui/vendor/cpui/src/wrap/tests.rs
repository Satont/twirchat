use super::*;

/// Every character, spaces included, is 10 pixels wide.
fn w(s: &str) -> f32 {
    s.chars().count() as f32 * 10.0
}

fn lines(text: &str, width: f32) -> Vec<&str> {
    let mut out = Vec::new();
    break_lines(text, width, w, |r| out.push(&text[r]));
    out
}

#[test]
fn units_without_trailing_spaces_are_measured_once() {
    let mut measured = Vec::new();
    let mut width_of = |unit: &str| {
        measured.push(unit.to_owned());
        w(unit)
    };
    measure("中英文", &mut width_of);
    break_lines("中英文", 20.0, &mut width_of, |_| {});
    // Once to measure the text and once to break it.
    assert_eq!(measured, ["中", "英", "文", "中", "英", "文"]);
}

#[test]
fn a_tab_is_measured_from_the_start_of_its_line() {
    // Tab stops 40 pixels apart.
    let tabbed = |s: &str| {
        let past = |x: f32, c| match c {
            '\t' => ((x / 40.0).floor() + 1.0) * 40.0,
            _ => x + 10.0,
        };
        s.chars().fold(0.0, past)
    };
    let text = "x \ty";
    assert_eq!(measure(text, tabbed).0, 50.0);
    let mut out = Vec::new();
    break_lines(text, 50.0, tabbed, |r| out.push(&text[r]));
    assert_eq!(out, [text]);
    assert_eq!(
        truncate(text, 0..text.len(), 50.0, &mut { tabbed }),
        text.len()
    );
    // Tabs at the end of a line do not count toward its width, as spaces do not.
    let text = "x y\t\tz";
    out.clear();
    break_lines(text, 30.0, tabbed, |r| out.push(&text[r]));
    assert_eq!(out, ["x y", "z"]);
}

#[test]
fn latin_breaks_at_spaces_and_trims_trailing_space() {
    assert_eq!(lines("hello world foo", 120.0), ["hello world", "foo"]);
    assert_eq!(lines("hello world foo", 50.0), ["hello", "world", "foo"]);
}

#[test]
fn editable_wrapping_keeps_trailing_spaces() {
    fn editable(text: &str, width: f32) -> Vec<&str> {
        let mut out = Vec::new();
        break_editable_lines(text, width, w, |r| out.push(&text[r]));
        out
    }
    assert_eq!(editable("hello ", 120.0), ["hello "]);
    assert_eq!(editable("   ", 120.0), ["   "]);
    assert_eq!(editable("hello \nworld", 120.0), ["hello ", "world"]);
    assert_eq!(editable("hello   world", 50.0), ["hello   ", "world"]);
}

/// Lines break by the Unicode rules: between CJK characters, beside Latin words, after hyphens
/// and at zero-width spaces, never at no-break spaces or within numbers, and never before closing
/// or after opening punctuation, which moves to the next line with its neighbour.
#[test]
fn breaks_follow_the_unicode_rules() {
    let units = |text| -> Vec<&str> { units(text, 0).map(|r| &text[r]).collect() };
    assert_eq!(
        units("用 Rust 写CPU合成"),
        ["用 ", "Rust ", "写", "CPU", "合", "成"]
    );
    assert_eq!(units("well-known"), ["well-", "known"]);
    assert_eq!(units("a\u{200b}b"), ["a\u{200b}", "b"]);
    assert_eq!(units("10\u{a0}km 1,000.5"), ["10\u{a0}km ", "1,000.5"]);
    assert_eq!(lines("你好吗，世界", 30.0), ["你好", "吗，世", "界"]);
    assert_eq!(lines("一二「三四」", 30.0), ["一二", "「三", "四」"]);
}

#[test]
fn newline_forces_a_break() {
    assert_eq!(lines("第一行\n第二行", 1000.0), ["第一行", "第二行"]);
    assert_eq!(lines("a\n\nb", 1000.0), ["a", "", "b"]);
}

#[test]
fn too_long_unit_is_split_by_grapheme() {
    assert_eq!(lines("abcdefgh", 30.0), ["abc", "def", "gh"]);
}

#[test]
fn a_split_unit_keeps_closing_punctuation_off_the_next_line() {
    // A word too wide for its line splits before the mark, which stays with its last letter.
    assert_eq!(lines("aaaaaaaa）", 80.0), ["aaaaaaa", "a）"]);
    assert_eq!(lines("aaaaaaaa。", 80.0), ["aaaaaaa", "a。"]);
    // Marks stacked together move back together.
    assert_eq!(lines("aaaaaa）」", 60.0), ["aaaaa", "a）」"]);
    // With no letter to move, the mark cannot stay: the split goes where it must.
    assert_eq!(lines("a)", 5.0), ["a", ")"]);
    // Tracked text splits the same way.
    let text = "aaaaaa）」";
    let mut out = Vec::new();
    let mut breaks = Vec::new();
    let mut emit = |range| {
        out.push(&text[range]);
        false
    };
    wrap_tracked(text, 0..text.len(), 60.0, &mut w, &mut breaks, &mut emit);
    assert_eq!(out, ["aaaaa", "a）」"]);
}

#[test]
fn graphemes_are_never_split() {
    let text = "👍🏽👍🏽👍🏽";
    let got = lines(text, 10.0);
    assert!(
        got.iter().all(|l| l.graphemes(true).count() <= 1),
        "{got:?}"
    );
}

#[test]
fn truncate_keeps_whole_graphemes_and_drops_trailing_spaces() {
    let cut = |text: &str, width| truncate(text, 0..text.len(), width, &mut w);
    assert_eq!(cut("abcdef", 30.0), 3);
    assert_eq!(cut("ab cdef", 30.0), 2);
    assert_eq!(cut("中文字", 25.0), "中文".len());
    assert_eq!(cut("👍🏽x", 5.0), 0);
    // The width can fit the first scalar of the emoji, but not its full grapheme.
    let text = "AV👩‍💻X";
    let end = fit_graphemes(text, 0..text.len(), 30.0, &mut w);
    assert_eq!(&text[..end], "AV");
}

#[test]
fn measure_reports_single_line_and_widest_unit() {
    assert_eq!(measure("hello world", w), (110.0, 50.0));
    assert_eq!(measure("中文，你好", w), (50.0, 20.0));
    assert_eq!(measure("ab\ncdef", w), (40.0, 40.0));
}

#[test]
fn leading_spaces_stay_with_the_first_word() {
    // No line of only spaces.
    assert_eq!(lines("    hiya", 80.0), ["    hiya"]);
    // The indent stays with the first character; the rest splits by grapheme.
    assert_eq!(lines("    hiya", 60.0), ["    hi", "ya"]);
    // Later breaks are at spaces.
    assert_eq!(lines("  ab cd", 50.0), ["  ab", "cd"]);

    let text = "    hiya";
    let mut out = Vec::new();
    let mut breaks = Vec::new();
    let mut emit = |range| {
        out.push(&text[range]);
        false
    };
    wrap_tracked(text, 0..text.len(), 30.0, &mut w, &mut breaks, &mut emit);
    assert_eq!(out, ["    h", "iya"]);
}

#[test]
fn the_minimum_width_includes_the_indent() {
    assert_eq!(measure("    hiya", w), (80.0, 80.0));
    assert_eq!(measure("  ab cdef", w), (90.0, 40.0));
    // Wrapping at the minimum width adds no empty line.
    let (_, min) = measure("    hiya", w);
    assert_eq!(lines("    hiya", min), ["    hiya"]);
}

/// Like [`w`], but "）（" squeezes by 5 pixels, as in the renderer.
fn squeezed(s: &str) -> f32 {
    w(s) - s.matches("）（").count() as f32 * 5.0
}

#[test]
fn punctuation_squeezed_across_units_counts_once_joined() {
    // 20 each apart, but joined they fit in 35.
    let text = "甲）（乙";
    let mut out = Vec::new();
    break_lines(text, 35.0, squeezed, |r| out.push(&text[r]));
    assert_eq!(out, [text]);
    assert_eq!(measure(text, squeezed).0, 35.0);
    assert_eq!(
        truncate(text, 0..text.len(), 35.0, &mut squeezed),
        text.len()
    );
    // A break at the seam does not carry the squeeze over.
    let mut out = Vec::new();
    break_lines(text, 30.0, squeezed, |r| out.push(&text[r]));
    assert_eq!(out, ["甲）", "（乙"]);
}

/// Thai, Lao, Khmer and Myanmar have no spaces: lines break between their words.
#[cfg(feature = "word-break")]
#[test]
fn scripts_without_spaces_break_between_words() {
    let words = |text| -> Vec<&str> { units(text, 0).map(|r| &text[r]).collect() };
    assert_eq!(words("สวัสดีครับ"), ["สวัสดี", "ครับ"]);
    assert_eq!(words("ສະບາຍດີພາສາລາວ"), ["ສະບາຍດີ", "ພາສາ", "ລາວ"]);
    assert_eq!(words("ភាសាខ្មែរជា").len(), 2);
    assert_eq!(words("မြန်မာဘာသာစကား").len(), 2);
    // Beside other text the usual rules hold: a space ends a word, and nothing else changes.
    assert_eq!(
        words("hello สวัสดีครับ world"),
        ["hello ", "สวัสดี", "ครับ ", "world"]
    );
    assert_eq!(words("只画看"), ["只", "画", "看"]);
    // A line holds whole words, where it would otherwise fill up to the last character.
    assert_eq!(lines("สวัสดีครับ", 70.0), ["สวัสดี", "ครับ"]);
}

/// Without the dictionaries such text is one unbreakable run, split wherever a line is full.
#[cfg(not(feature = "word-break"))]
#[test]
fn scripts_without_spaces_split_anywhere_without_the_feature() {
    assert_eq!(units("สวัสดีครับ", 0).count(), 1);
}

/// Random edits wrapped again incrementally give the lines of wrapping from scratch.
#[test]
fn rewrapping_after_edits_matches_wrapping_from_scratch() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let pieces = [
        "a",
        "word ",
        "  ",
        "\n",
        "\n\n",
        "长文字",
        "，",
        "é",
        "x y z ",
        "🙂",
        "\t",
    ];
    let piece = |next: &mut dyn FnMut(usize) -> usize| pieces[next(pieces.len())];
    for _ in 0..200 {
        let width = 20.0 + next(12) as f32 * 10.0;
        let mut text: String = (0..next(30)).map(|_| piece(&mut next)).collect();
        let (mut wrapped, mut kept) = (Wrapped::default(), Vec::new());
        for _ in 0..20 {
            let at = |next: &mut dyn FnMut(usize) -> usize, text: &str| {
                let mut i = next(text.len() + 1);
                while !text.is_char_boundary(i) {
                    i -= 1;
                }
                i
            };
            let a = at(&mut next, &text);
            let b = at(&mut next, &text).max(a);
            let inserted: String = (0..next(4)).map(|_| piece(&mut next)).collect();
            text.replace_range(a..b, &inserted);
            wrapped.rewrap(&text, width, (0, 0), w, &mut kept);
            let mut fresh = Vec::new();
            break_editable_lines(&text, width, w, |r| fresh.push((r.start, r.end)));
            assert_eq!(kept, fresh, "{text:?} at {width}");
        }
    }
}

/// Every character 10 pixels wide; no break inside the bytes it holds.
struct Glued(std::ops::Range<usize>);

impl Measure for Glued {
    fn width(&mut self, text: &str, range: std::ops::Range<usize>) -> f32 {
        w(&text[range])
    }

    fn glued(&self, at: usize) -> bool {
        self.0.start < at && at < self.0.end
    }
}

#[test]
fn glued_text_moves_to_the_next_line_whole() {
    let text = "see ada lovelace now";
    let mut out = Vec::new();
    break_lines(text, 120.0, Glued(4..16), |r| out.push(&text[r]));
    assert_eq!(out, ["see", "ada lovelace", "now"]);
    // The narrowest the text can be is the glued part.
    assert_eq!(measure(text, Glued(4..16)), (200.0, 120.0));
    // Wider than a line, it is split by grapheme, as a long word is.
    let mut out = Vec::new();
    break_lines(text, 80.0, Glued(4..16), |r| out.push(&text[r]));
    assert_eq!(out, ["see", "ada love", "lace now"]);
}
