use super::*;

#[test]
fn text_after_a_key_waits_for_a_later_pass() {
    let mut input = Input::default();
    input.text.push('x');
    input.push_key(Key::Backspace);
    input.text.push('y');
    input.hold_later();
    assert_eq!(
        (input.text.as_str(), input.keys.as_slice()),
        ("x", &[Key::Backspace][..])
    );
    input.end_frame();
    input.release_held();
    assert_eq!((input.text.as_str(), input.keys.as_slice()), ("y", &[][..]));
}

#[test]
fn keys_after_tab_wait_and_keep_their_place() {
    let mut input = Input::default();
    input.keys.push(Key::Left);
    input.push_key(Key::Tab);
    input.push_key(Key::Backspace);
    input.text.push('z');
    input.hold_later();
    assert_eq!(input.keys, [Key::Left, Key::Tab]);
    input.end_frame();
    input.release_held();
    // Backspace still comes before `z`, so `z` waits once more.
    input.hold_later();
    assert_eq!(
        (input.text.as_str(), input.keys.as_slice()),
        ("", &[Key::Backspace][..])
    );
    input.end_frame();
    input.release_held();
    assert_eq!(input.text, "z");
}

#[test]
fn a_typed_space_stays_with_its_text() {
    let mut input = Input::default();
    input.text.push('a');
    input.push_key(Key::Space);
    input.text.push_str(" b");
    input.hold_later();
    assert_eq!(input.text, "a b");
    assert_eq!(input.keys, [Key::Space]);
}

#[test]
fn text_after_a_space_still_follows_the_key_before_it() {
    let mut input = Input::default();
    input.push_key(Key::Backspace);
    input.push_key(Key::Space);
    input.text.push_str(" x");
    input.hold_later();
    assert_eq!(
        (input.text.as_str(), input.keys.as_slice()),
        ("", &[Key::Backspace][..])
    );
}

#[test]
fn insert_and_delete_copy_paste_and_cut_outside_apple_platforms() {
    let with = |key, ctrl, shift| Shortcut {
        mods: Mods {
            ctrl,
            shift,
            ..Mods::default()
        },
        key: KeyCode::Named(key),
    };
    let (copy, paste, cut) = (
        with(Key::Insert, true, false),
        with(Key::Insert, false, true),
        with(Key::Delete, false, true),
    );
    let expected = match apple() {
        true => (Some(Key::Insert), false, Some(Key::Delete)),
        false => (Some(Key::Copy), true, Some(Key::Cut)),
    };
    assert_eq!((copy.editing(), paste.pastes(), cut.editing()), expected);
}

#[test]
fn word_backspace_and_word_delete_follow_platform_word_modifier() {
    let with_word_mod = |key| Shortcut {
        mods: Mods {
            ctrl: !apple(),
            alt: apple(),
            ..Mods::default()
        },
        key: KeyCode::Named(key),
    };
    let back = with_word_mod(Key::Backspace);
    let del = with_word_mod(Key::Delete);
    assert_eq!(back.editing(), Some(Key::WordBackspace));
    assert_eq!(del.editing(), Some(Key::WordDelete));
    assert!(KeySet::EDITING.covers(back));
    assert!(KeySet::EDITING.covers(del));
    assert_eq!(Shortcut::new(Key::Backspace).editing(), Some(Key::Backspace));
    assert_eq!(Shortcut::new(Key::Delete).editing(), Some(Key::Delete));
}
