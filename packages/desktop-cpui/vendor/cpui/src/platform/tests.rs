//! Clipboard newline conversion, shortcut keys, screen layout and X11 work areas.

use super::*;

#[test]
fn pasted_text_uses_unix_newlines() {
    assert_eq!(unix_newlines("a\r\nb\rc\nd".to_owned()), "a\nb\nc\nd");
    assert_eq!(unix_newlines("plain".to_owned()), "plain");
}

#[test]
fn copied_text_uses_windows_newlines_without_doubling() {
    assert_eq!(windows_newlines("a\nb"), "a\r\nb");
    assert_eq!(windows_newlines("a\r\nb\rc"), "a\r\nb\r\nc");
}

#[test]
fn shortcuts_on_non_latin_layouts_name_the_latin_key() {
    let at = |code| PhysicalKey::Code(code);
    // Russian: the C key types с, the V key м, the 2 key 2.
    assert_eq!(shortcut_char('с', at(KeyCode::KeyC), true), 'c');
    assert_eq!(shortcut_char('м', at(KeyCode::KeyV), true), 'v');
    // Control characters produced by Ctrl+V (\x16) / Ctrl+C (\x03) map via physical key.
    assert_eq!(shortcut_char('\x16', at(KeyCode::KeyV), true), 'v');
    assert_eq!(shortcut_char('\x03', at(KeyCode::KeyC), true), 'c');
    assert_eq!(physical_shortcut_char(at(KeyCode::KeyV)), Some('v'));
    assert_eq!(physical_shortcut_char(at(KeyCode::BracketLeft)), None);
    // Greek, and a French digit key that types é.
    assert_eq!(shortcut_char('ψ', at(KeyCode::KeyC), true), 'c');
    assert_eq!(shortcut_char('é', at(KeyCode::Digit2), true), '2');
    // Typed alone, a key keeps its own character.
    assert_eq!(shortcut_char('с', at(KeyCode::KeyC), false), 'с');
    // A Latin layout keeps its letters wherever they are, as on Dvorak or AZERTY.
    assert_eq!(shortcut_char('j', at(KeyCode::KeyC), true), 'j');
    assert_eq!(shortcut_char('q', at(KeyCode::KeyA), true), 'q');
    // A key with no Latin letter or digit keeps its character.
    assert_eq!(shortcut_char('х', at(KeyCode::BracketLeft), true), 'х');
}

#[cfg(any(
    windows,
    all(unix, not(any(target_vendor = "apple", target_os = "android")))
))]
#[test]
fn only_whole_notches_of_a_wheel_glide() {
    // One notch of a mouse wheel and two at once, then what a precision touchpad sends.
    assert!(super::wheel_notches(0.0, -1.0) && super::wheel_notches(0.0, 2.0));
    assert!(!super::wheel_notches(0.0, -15.0 / 120.0));
    assert!(!super::wheel_notches(23.0 / 120.0, 0.0));
}

#[cfg(windows)]
#[test]
fn a_touchpad_viewport_reports_pans_and_pinches() {
    let mut pad = super::windows::Tracker::default();
    pad.content(1.0, 0.0, -26.0);
    pad.content(1.0, 0.0, -62.0);
    let pan = pad.take().expect("a pan");
    assert_eq!((pan.pan, pan.zoom, pan.began), ((0.0, -62.0), 1.0, true));
    // Resting fingers jitter, which is no movement; then the pan goes on.
    pad.content(1.001, 0.0, -62.0);
    assert!(pad.take().is_none());
    pad.content(1.001, 0.0, -70.0);
    assert!(!pad.take().expect("more of the pan").began);
    // A pinch zooms; the content moving as it grows is not a pan.
    pad.content(1.5, -40.0, -90.0);
    pad.content(1.5, -45.0, -95.0);
    let pinch = pad.take().expect("a pinch");
    assert_eq!((pinch.pan, pinch.zoom), ((0.0, 0.0), 1.5));
    // The content goes back once, and the next gesture counts from there.
    assert!(pad.end());
    assert!(pad.take().expect("the end of the gesture").ended);
    pad.content(1.0, 0.0, 0.0);
    assert!(!pad.end());
    assert!(pad.take().expect("the end of an empty gesture").ended);
}

#[cfg(windows)]
#[test]
fn a_wheel_message_with_control_reads_as_control_held() {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, WM_MOUSEWHEEL};
    // What a precision touchpad sends for a pinch: a notch in the high word, Control in the low.
    let wheel = |w_param: usize| {
        let msg = MSG {
            hwnd: std::ptr::null_mut(),
            message: WM_MOUSEWHEEL,
            wParam: w_param,
            lParam: 0,
            time: 0,
            pt: POINT { x: 0, y: 0 },
        };
        super::windows::watch_wheel(std::ptr::from_ref(&msg).cast());
        super::wheel_control()
    };
    assert!(wheel((120 << 16) | 0x0008));
    assert!(!wheel(120 << 16));
}

#[test]
fn screens_of_different_scales_sit_side_by_side_in_logical_pixels() {
    use screens::{Screen, lay_out, to_logical, to_physical};
    // A main screen at 100%, and to its right, 200 pixels lower, a laptop's at 150%.
    let mut screens = [
        Screen::new(Rect::new(0.0, 0.0, 1920.0, 1080.0), 1.0, true),
        Screen::new(Rect::new(1920.0, 200.0, 2880.0, 1800.0), 1.5, false),
    ];
    lay_out(&mut screens);
    // Each its own size, the laptop's against the main screen's right edge: no overlap.
    assert_eq!(screens[1].logical, Rect::new(1920.0, 200.0, 1920.0, 1200.0));
    let point = (2400.0, 500.0);
    assert_eq!(to_logical(&screens, point), Some((2240.0, 400.0)));
    assert_eq!(to_physical(&screens, (2240.0, 400.0)), Some(point));
}

#[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
#[test]
fn an_x11_screen_takes_its_own_work_area_or_else_the_desktops() {
    let (left, right) = (
        Rect::new(0.0, 0.0, 1920.0, 1080.0),
        Rect::new(1920.0, 0.0, 2560.0, 1440.0),
    );
    // A top bar on the left screen only.
    let bar = Rect::new(0.0, 32.0, 1920.0, 1048.0);
    let desktop = Rect::new(0.0, 32.0, 4480.0, 1048.0);
    let listed = linux::WorkAreas {
        each: vec![bar, right],
        all: Some(desktop),
    };
    assert_eq!(
        (listed.within(left), listed.within(right)),
        (Some(bar), Some(right))
    );
    let unlisted = linux::WorkAreas {
        each: Vec::new(),
        all: Some(desktop),
    };
    assert_eq!(unlisted.within(right), Some(desktop));
}
