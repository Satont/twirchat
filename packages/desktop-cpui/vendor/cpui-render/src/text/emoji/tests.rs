//! Tests of emoji sequences.

use super::*;

fn split(text: &str) -> Vec<String> {
    units(text)
        .map(|unit| match unit {
            Unit::Char(c) => c.to_string(),
            Unit::Sequence(text) => text.to_owned(),
        })
        .collect()
}

#[test]
fn sequences_are_kept_whole_and_other_text_is_split_by_character() {
    for whole in [
        "❤\u{fe0f}",
        "☺\u{fe0e}",
        "👍\u{1f3fd}",
        "👨\u{200d}👩\u{200d}👧",
        "👨\u{200d}❤\u{fe0f}\u{200d}👨",
        "🧑\u{200d}💻",
        "🏳\u{fe0f}\u{200d}🌈",
        "🇨🇳",
        "1\u{fe0f}\u{20e3}",
        "#\u{20e3}",
        "🏴\u{e0067}\u{e0062}\u{e0065}\u{e006e}\u{e0067}\u{e007f}",
    ] {
        assert_eq!(split(whole), [whole], "{whole:?}");
        assert_eq!(sequence_len(whole.chars()), whole.chars().count());
        let around = format!("a{whole}中");
        assert_eq!(split(&around), ["a", whole, "中"], "{whole:?}");
    }
    assert_eq!(split("ab 中😀⭐"), ["a", "b", " ", "中", "😀", "⭐"]);
    // Three regional indicators: a flag, then a single.
    assert_eq!(split("🇨🇳🇺"), ["🇨🇳", "🇺"]);
    // Joiners connect only emoji.
    assert_eq!(split("क\u{200d}ष"), ["क", "\u{200d}", "ष"]);
    assert_eq!(split("👨\u{200d}"), ["👨\u{200d}"]);
    assert_eq!(split("👨\u{200d}a"), ["👨\u{200d}", "a"]);
    // Skin tones follow only emoji, keycaps only digits, `#` and `*`.
    assert_eq!(split("a\u{1f3fd}"), ["a", "\u{1f3fd}"]);
    assert_eq!(split("a\u{20e3}"), ["a", "\u{20e3}"]);
    assert_eq!(sequence_len("".chars()), 0);
    assert_eq!(sequence_len("ab".chars()), 1);
}

#[test]
fn text_presentation_and_plain_ascii_are_not_emoji() {
    for unit in [
        "❤\u{fe0f}",
        "👍\u{1f3fd}",
        "🇨🇳",
        "1\u{fe0f}\u{20e3}",
        "#\u{20e3}",
    ] {
        assert!(presents_as_emoji(unit), "{unit:?}");
    }
    for unit in ["☺\u{fe0e}", "1\u{fe0f}", "a\u{fe0f}"] {
        assert!(!presents_as_emoji(unit), "{unit:?}");
    }
    assert!(ignorable(VS16) && ignorable(ZWJ) && ignorable('\u{e007f}'));
    assert!(!ignorable('\u{1f3fd}') && !ignorable(KEYCAP) && !ignorable('a'));
}

#[test]
fn membership_is_decided_from_the_two_characters_before() {
    let at = |text: &str, index: usize| {
        let chars: Vec<char> = text.chars().collect();
        let before = (
            index.checked_sub(2).map(|i| chars[i]),
            index.checked_sub(1).map(|i| chars[i]),
        );
        joined(before, chars[index])
    };
    for text in [
        "❤\u{fe0f}",
        "✌\u{1f3fd}",
        "👨\u{200d}👩\u{200d}👧",
        "👩\u{200d}❤\u{fe0f}\u{200d}👨",
        "1\u{fe0f}\u{20e3}",
        "🏴\u{e0067}\u{e007f}",
    ] {
        assert!(!at(text, 0), "{text:?}");
        for index in 1..text.chars().count() {
            assert!(at(text, index), "{text:?} {index}");
        }
    }
    assert!(!at("क\u{200d}ष", 1) && !at("क\u{200d}ष", 2));
    assert!(!at("👨\u{200d}a", 2) && !at("a\u{200d}😀", 2));
    assert!(!at("a\u{1f3fd}", 1) && !at("a\u{20e3}", 1) && !at(" \u{fe0f}", 1));
    assert!(!at("😀😀", 1) && !at("ab", 1));
}

#[test]
fn only_emoji_presentation_characters_show_as_emoji_alone() {
    for c in [
        '😀',
        '⭐',
        '✅',
        '❌',
        '⌚',
        '⚡',
        '🚀',
        '🇨',
        '🫠',
        '\u{1f3fb}',
    ] {
        assert!(presentation(c), "{c}");
    }
    for c in [
        '☺', '✔', '❤', '⚠', '©', '←', '★', 'a', '中', '#', '\u{fe0f}',
    ] {
        assert!(!presentation(c), "{c}");
    }
}
