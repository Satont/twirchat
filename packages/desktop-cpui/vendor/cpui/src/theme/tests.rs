use super::{Theme, contrast};
use cpui_render::Color;

#[test]
fn text_reads_on_what_it_is_set_on() {
    let accents = [0x3b82f6, 0x16a34a, 0xf43f5e, 0xfacc15, 0x7c3aed, 0x0891b2];
    let themes = [Theme::light(), Theme::dark()];
    let derived = themes.iter().flat_map(|t| accents.map(|a| t.with_accent(Color::hex(a))));
    for theme in themes.iter().copied().chain(derived) {
        let on = |text, behind, what: &str| {
            let ratio = contrast(text, behind);
            assert!(ratio >= 4.5, "{what} (dark: {}): {ratio}", theme.is_dark());
        };
        for behind in [theme.background, theme.surface, theme.muted] {
            on(theme.foreground, behind, "foreground");
            on(theme.muted_foreground, behind, "muted_foreground");
        }
        on(theme.accent_foreground, theme.accent, "accent_foreground");
        on(theme.danger_foreground, theme.danger, "danger_foreground");
        on(
            theme.success_foreground,
            theme.success,
            "success_foreground",
        );
        on(
            theme.warning_foreground,
            theme.warning,
            "warning_foreground",
        );
    }
}
