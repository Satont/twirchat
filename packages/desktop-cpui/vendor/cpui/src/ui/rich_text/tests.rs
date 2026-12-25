//! How runs look: theme tokens by kind, and settings that combine and override.

use cpui_render::{Color, FontKind, FontWeight};

use super::{CODE_PAD, TAG_PAD, look};
use crate::rich::{Run, RunKind};
use crate::theme::Theme;
use crate::ui::Tone;

fn run(kind: RunKind) -> Run {
    Run::new((0, 1), kind)
}

#[test]
fn plain_runs_take_the_paragraph_size_and_color() {
    let t = Theme::light();
    let ink = Color::hex(0x123456);
    let look = look(&run(RunKind::Text), &t, 17.0, ink, Default::default());
    assert_eq!((look.font.size, look.font.kind), (17.0, FontKind::Ui));
    assert_eq!((look.color, look.background, look.pad), (ink, None, 0.0));
    assert_eq!(look.underline, 0.0);
}

#[test]
fn styles_combine() {
    let t = Theme::light();
    let mut bold = run(RunKind::Text);
    (bold.weight, bold.italic, bold.mono) = (Some(FontWeight::BOLD), Some(true), true);
    (bold.underline, bold.line_through) = (true, true);
    let look = look(&bold, &t, 14.0, t.foreground, Default::default());
    let font = look.font;
    assert_eq!(
        (font.weight, font.italic, font.kind),
        (FontWeight::BOLD, true, FontKind::Mono)
    );
    assert_eq!((look.underline, look.line_through), (1.0, true));
}

#[test]
fn code_is_monospaced_on_the_muted_background() {
    for t in [Theme::light(), Theme::dark()] {
        let look = look(
            &run(RunKind::Code),
            &t,
            14.0,
            t.foreground,
            Default::default(),
        );
        assert_eq!(look.font.kind, FontKind::Mono);
        assert_eq!(look.background, Some(t.muted));
        assert_eq!((look.pad, look.radius), (CODE_PAD, t.radius_sm));
        assert_eq!(look.color, t.foreground);
    }
}

#[test]
fn links_use_the_accent_and_underline_under_the_pointer() {
    for t in [Theme::light(), Theme::dark()] {
        let mut link = run(RunKind::Link);
        let rest = look(&link, &t, 14.0, t.foreground, Default::default());
        assert_eq!((rest.color, rest.underline), (t.accent, 0.0));
        link.hover = 1.0;
        let over = look(&link, &t, 14.0, t.foreground, Default::default());
        assert_eq!((over.color, over.underline), (t.accent_hover, 1.0));
    }
}

#[test]
fn tags_look_like_neutral_badges() {
    for t in [Theme::light(), Theme::dark()] {
        let (bg, fg) = Tone::Neutral.colors(&t);
        let mut tag = run(RunKind::Tag);
        let rest = look(&tag, &t, 14.0, t.muted_foreground, Default::default());
        assert_eq!(
            (rest.background, rest.color, rest.pad),
            (Some(bg), fg, TAG_PAD)
        );
        assert!(rest.radius >= 9999.0, "a pill");
        tag.pressed = true;
        assert_ne!(
            look(&tag, &t, 14.0, fg, Default::default()).background,
            Some(bg),
            "held darkens"
        );
    }
}

#[test]
fn a_run_s_own_colors_win() {
    let t = Theme::light();
    let (ink, tint) = (Color::hex(0xff0000), Color::hex(0x00ff00));
    for kind in [RunKind::Text, RunKind::Code, RunKind::Link, RunKind::Tag] {
        let mut r = run(kind);
        (r.color, r.background) = (Some(ink), Some(tint));
        let look = look(&r, &t, 14.0, t.foreground, Default::default());
        assert_eq!((look.color, look.background), (ink, Some(tint)), "{kind:?}");
    }
}
