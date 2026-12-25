use super::*;

/// Reads from a real session bus and portal, and is notified of changes.
///
/// Needs a portal reporting dark and BGR subpixel text, then light and grayscale: see
/// `scripts/portal-test.sh`.
#[test]
#[ignore = "needs a session bus and a desktop portal"]
fn it_follows_a_running_portal() {
    let (sender, receiver) = std::sync::mpsc::channel();
    watch(move || {
        let _ = sender.send((dark(), fonts().and_then(|fonts| fonts.antialias)));
    });
    assert_eq!(dark(), Some(true), "the portal reports dark");
    let fonts = fonts().expect("the portal reports font settings");
    assert_eq!(
        fonts.antialias,
        Some(DesktopAntialias::Subpixel(SubpixelOrder::Bgr))
    );
    assert_eq!(fonts.hinting, Some(true));
    let switched = (Some(false), Some(DesktopAntialias::Grayscale));
    let notified = std::iter::from_fn(|| receiver.recv_timeout(Duration::from_secs(5)).ok())
        .any(|now| now == switched);
    assert!(
        notified,
        "notified after the portal switches to light and grayscale"
    );
}

#[test]
fn a_late_answer_asks_windows_again() {
    // The first read gives up before the portal replies.
    let answer = Answer::new();
    assert_eq!(answer.read(Duration::ZERO), None);
    assert!(answer.publish(Some(true), true), "dark after unavailable");
    assert_eq!(answer.read(Duration::ZERO), Some(true));
    assert!(!answer.publish(Some(true), true), "unchanged");
    assert!(answer.publish(Some(false), true), "light after dark");
    // A thread ending keeps the answer.
    assert!(!answer.publish(None, false));
    assert_eq!(answer.read(Duration::ZERO), Some(false));
}

#[test]
fn a_first_answer_reaches_waiting_readers() {
    let answer = std::sync::Arc::new(Answer::new());
    let reader = std::thread::spawn({
        let answer = std::sync::Arc::clone(&answer);
        move || answer.read(Duration::from_secs(5))
    });
    std::thread::sleep(Duration::from_millis(20));
    // Nothing was read yet, so windows need no second look.
    assert!(!answer.publish(Some(true), true));
    assert_eq!(reader.join().unwrap(), Some(true));
}

#[test]
fn gnome_font_settings_become_the_desktop_settings() {
    assert!(is_dark(1) && !is_dark(0) && !is_dark(2));
    let subpixel = |order| Some(DesktopAntialias::Subpixel(order));
    let settings = gnome_fonts(Some("rgba"), Some("vbgr"), Some("slight"));
    assert_eq!(settings.antialias, subpixel(SubpixelOrder::VerticalBgr));
    assert_eq!(settings.hinting, Some(true));
    // `rgba` as an order is unknown, and grayscale has none.
    let unknown = gnome_fonts(Some("rgba"), Some("rgba"), None);
    assert_eq!(unknown.antialias, subpixel(SubpixelOrder::Rgb));
    let grayscale = gnome_fonts(Some("grayscale"), Some("bgr"), Some("none"));
    assert_eq!(
        grayscale,
        DesktopTextSettings {
            antialias: Some(DesktopAntialias::Grayscale),
            hinting: Some(false),
        }
    );
    assert_eq!(
        gnome_fonts(None, None, None),
        DesktopTextSettings::default()
    );
}
