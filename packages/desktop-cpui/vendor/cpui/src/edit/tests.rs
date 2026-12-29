use super::*;

#[test]
fn backspace_and_delete_take_whole_graphemes_or_the_selection() {
    let text = "a👍🏽b";
    let emoji = 1..text.len() - 1;
    assert_eq!(backward(text, Cursor::at(emoji.end)), emoji);
    assert_eq!(forward(text, Cursor::at(emoji.start)), emoji);
    assert_eq!(
        forward(text, Cursor::at(text.len())),
        text.len()..text.len()
    );
    assert_eq!(backward(text, Cursor::span(5, 1)), 1..5);
}

/// Typing and deleting join one step while the caret stays where the last edit left it and
/// within a second; a step of its own never joins, and an edit after undo drops the redo.
#[test]
fn undo_steps() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let (mut history, mut text, mut cursor) = (History::default(), String::new(), Cursor::at(0));
    let edits = [
        (0..0, "a", Join::Typing, 0),
        (1..1, "b", Join::Typing, 100),
        (2..2, "c", Join::Typing, 200),
        (1..3, "", Join::Deleting, 300),
        (0..1, "", Join::Deleting, 400),
        // A second later, typing starts a step of its own, as does a paste right after it.
        (0..0, "x", Join::Typing, 1500),
        (1..1, "yz", Join::Never, 1510),
    ];
    for (range, insert, join, ms) in edits {
        history.replace(&mut text, &mut cursor, range, insert, join, at(ms));
    }
    assert_eq!(text, "xyz");
    let mut undone = Vec::new();
    while history.undo(&mut text, &mut cursor) {
        undone.push((text.clone(), cursor));
    }
    assert_eq!(
        undone,
        [
            ("x".to_owned(), Cursor::at(1)),
            (String::new(), Cursor::at(0)),
            ("abc".to_owned(), Cursor::at(3)),
            (String::new(), Cursor::at(0)),
        ]
    );
    assert!(history.redo(&mut text, &mut cursor) && history.redo(&mut text, &mut cursor));
    assert_eq!((text.as_str(), cursor), ("", Cursor::at(0)));
    history.replace(&mut text, &mut cursor, 0..0, "q", Join::Typing, at(2000));
    assert!(!history.redo(&mut text, &mut cursor));
    // Text replaced from outside the history cannot be undone into.
    text = "replaced".to_owned();
    assert!(!history.undo(&mut text, &mut cursor));
    assert_eq!(text, "replaced");
}

#[test]
fn moving_with_extend_keeps_the_anchor() {
    let mut cursor = Cursor::at(2);
    cursor.move_to(5, true);
    assert_eq!(cursor.selection(), 2..5);
    cursor.move_to(1, true);
    assert_eq!(cursor.selection(), 1..2);
    cursor.move_to(4, false);
    assert!(!cursor.has_selection());
}

#[test]
fn words_skip_spaces_and_punctuation() {
    let text = "hello, big world";
    assert_eq!(next_word(text, 0), 5);
    assert_eq!(next_word(text, 5), 10);
    assert_eq!(prev_word(text, text.len()), 11);
    assert_eq!(prev_word(text, 11), 7);
    assert_eq!(word_at(text, 8), 7..10);
    assert_eq!(word_at(text, text.len()), 11..16);
}

#[test]
fn clamp_snaps_to_char_boundaries() {
    let cursor = Cursor::span(99, 2);
    assert_eq!(cursor.clamp("中文"), Cursor::span(6, 0));
}

#[test]
fn backward_word_and_forward_word_delete_words_or_selection() {
    let text = "hello, big world";
    assert_eq!(backward_word(text, Cursor::at(text.len())), 11..16);
    assert_eq!(backward_word(text, Cursor::at(11)), 7..11);
    assert_eq!(backward_word(text, Cursor::at(7)), 0..7);
    assert_eq!(backward_word(text, Cursor::at(0)), 0..0);
    assert_eq!(backward_word(text, Cursor::span(7, 10)), 7..10);

    assert_eq!(forward_word(text, Cursor::at(0)), 0..5);
    assert_eq!(forward_word(text, Cursor::at(5)), 5..10);
    assert_eq!(forward_word(text, Cursor::at(text.len())), 16..16);
    assert_eq!(forward_word(text, Cursor::span(7, 10)), 7..10);

    let cyrillic = "привет мир";
    let space_end = "привет ".len();
    assert_eq!(
        backward_word(cyrillic, Cursor::at(cyrillic.len())),
        space_end..cyrillic.len()
    );
    assert_eq!(backward_word(cyrillic, Cursor::at(space_end)), 0..space_end);
}
