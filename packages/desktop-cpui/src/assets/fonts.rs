use cpui::{FontKind, FontSet, FontSpec, FontStack, GenericFamily};

use crate::model::CHAT_FONT_INHERIT;

pub const INTER_VARIABLE_TTF: &[u8] =
    include_bytes!("../../../desktop/public/fonts/InterVariable.ttf");

pub const MANROPE_VARIABLE_TTF: &[u8] =
    include_bytes!("../../../desktop/public/fonts/manrope/Manrope-VariableFont_wght.ttf");

fn font_specs_for_setting(setting: &str) -> Vec<FontSpec> {
    let trimmed = setting.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("inter") {
        return vec![
            FontSpec::Bytes(INTER_VARIABLE_TTF),
            FontSpec::Generic(GenericFamily::SansSerif),
        ];
    }
    if trimmed.eq_ignore_ascii_case("manrope") {
        return vec![
            FontSpec::Bytes(MANROPE_VARIABLE_TTF),
            FontSpec::Bytes(INTER_VARIABLE_TTF),
            FontSpec::Generic(GenericFamily::SansSerif),
        ];
    }
    if trimmed.eq_ignore_ascii_case("system") {
        return vec![
            FontSpec::Generic(GenericFamily::SansSerif),
            FontSpec::Bytes(INTER_VARIABLE_TTF),
        ];
    }
    vec![
        FontSpec::Name(trimmed.to_string()),
        FontSpec::Bytes(INTER_VARIABLE_TTF),
        FontSpec::Generic(GenericFamily::SansSerif),
    ]
}

fn is_builtin_font_spec(spec: &str) -> bool {
    let t = spec.trim();
    t.is_empty()
        || t.eq_ignore_ascii_case("inter")
        || t.eq_ignore_ascii_case("manrope")
        || t.eq_ignore_ascii_case("system")
        || t.eq_ignore_ascii_case(CHAT_FONT_INHERIT)
        || t.eq_ignore_ascii_case("default")
}

/// Mapping from logical font family settings (`"inter"`, `"manrope"`, `"system"`, or a startup
/// custom OS font family such as `"Segoe UI Variable Static Text"`) to the `cpui::FontKind`
/// stacks registered in `Options::fonts(...)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisteredFonts {
    pub inter: FontKind,
    pub manrope: FontKind,
    pub system: FontKind,
    pub custom_chat: Option<(String, FontKind)>,
    pub custom_app: Option<(String, FontKind)>,
    pub custom_preview: Option<(String, FontKind)>,
}

impl Default for RegisteredFonts {
    fn default() -> Self {
        Self {
            inter: FontKind::Custom(0),
            manrope: FontKind::Custom(1),
            system: FontKind::Custom(2),
            custom_chat: None,
            custom_app: None,
            custom_preview: None,
        }
    }
}

impl RegisteredFonts {
    /// Returns whether `spec` is already backed by a registered built-in or custom stack.
    pub fn contains_family(&self, spec: &str) -> bool {
        let trimmed = spec.trim();
        if is_builtin_font_spec(trimmed) {
            return true;
        }
        [&self.custom_chat, &self.custom_app, &self.custom_preview]
            .into_iter()
            .flatten()
            .any(|(name, _)| name.eq_ignore_ascii_case(trimmed))
    }

    /// Resolves an application font setting to a registered `cpui::FontKind`.
    pub fn resolve_app_font(&self, spec: &str) -> FontKind {
        let trimmed = spec.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("inter") {
            return self.inter;
        }
        if trimmed.eq_ignore_ascii_case("manrope") {
            return self.manrope;
        }
        if trimmed.eq_ignore_ascii_case("system") {
            return self.system;
        }
        if let Some((name, kind)) = &self.custom_app
            && name.eq_ignore_ascii_case(trimmed)
        {
            return *kind;
        }
        if let Some((name, kind)) = &self.custom_chat
            && name.eq_ignore_ascii_case(trimmed)
        {
            return *kind;
        }
        if let Some((name, kind)) = &self.custom_preview
            && name.eq_ignore_ascii_case(trimmed)
        {
            return *kind;
        }
        FontKind::Ui
    }

    /// Resolves a chat font setting to a registered `cpui::FontKind`, falling back to `app_spec`
    /// when `chat_spec` is empty, `"inherit"`, or `"default"`.
    pub fn resolve_chat_font(&self, chat_spec: &str, app_spec: &str) -> FontKind {
        let trimmed = chat_spec.trim();
        if trimmed.is_empty()
            || trimmed.eq_ignore_ascii_case(CHAT_FONT_INHERIT)
            || trimmed.eq_ignore_ascii_case("default")
        {
            return self.resolve_app_font(app_spec);
        }
        if trimmed.eq_ignore_ascii_case("inter") {
            return self.inter;
        }
        if trimmed.eq_ignore_ascii_case("manrope") {
            return self.manrope;
        }
        if trimmed.eq_ignore_ascii_case("system") {
            return self.system;
        }
        if let Some((name, kind)) = &self.custom_chat
            && name.eq_ignore_ascii_case(trimmed)
        {
            return *kind;
        }
        if let Some((name, kind)) = &self.custom_app
            && name.eq_ignore_ascii_case(trimmed)
        {
            return *kind;
        }
        if let Some((name, kind)) = &self.custom_preview
            && name.eq_ignore_ascii_case(trimmed)
        {
            return *kind;
        }
        self.resolve_app_font(app_spec)
    }

    /// Resolves a hovered or previewed font family to a registered `cpui::FontKind`.
    pub fn resolve_preview_font(&self, spec: &str) -> FontKind {
        let trimmed = spec.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("inter") {
            return self.inter;
        }
        if trimmed.eq_ignore_ascii_case("manrope") {
            return self.manrope;
        }
        if trimmed.eq_ignore_ascii_case("system") {
            return self.system;
        }
        if trimmed.eq_ignore_ascii_case(CHAT_FONT_INHERIT)
            || trimmed.eq_ignore_ascii_case("default")
        {
            return FontKind::Ui;
        }
        if let Some((name, kind)) = &self.custom_preview
            && name.eq_ignore_ascii_case(trimmed)
        {
            return *kind;
        }
        if let Some((name, kind)) = &self.custom_chat
            && name.eq_ignore_ascii_case(trimmed)
        {
            return *kind;
        }
        if let Some((name, kind)) = &self.custom_app
            && name.eq_ignore_ascii_case(trimmed)
        {
            return *kind;
        }
        FontKind::Ui
    }
}

/// Builds a multi-stack `cpui::FontSet` containing:
/// - `FontKind::Ui`: `app_font_family`
/// - `Custom(0)`: Inter (`INTER_VARIABLE_TTF`)
/// - `Custom(1)`: Manrope (`MANROPE_VARIABLE_TTF`)
/// - `Custom(2)`: System UI (`GenericFamily::SansSerif`)
/// - `Custom(3)`: `chat_font_family` if it is a custom OS font
/// - `Custom(4)`: `app_font_family` if it is a distinct custom OS font
pub fn build_registered_font_set(
    app_font_family: &str,
    chat_font_family: &str,
) -> (FontSet, RegisteredFonts) {
    build_registered_font_set_with_preview(app_font_family, chat_font_family, None)
}

/// Builds a multi-stack `cpui::FontSet` including an optional live-preview OS font family,
/// staying strictly within `FontSet::MAX_STACKS` (`8`).
pub fn build_registered_font_set_with_preview(
    app_font_family: &str,
    chat_font_family: &str,
    preview_font_family: Option<&str>,
) -> (FontSet, RegisteredFonts) {
    let mut font_set = FontSet::default();
    font_set.ui = font_specs_for_setting(app_font_family);
    font_set.mono = vec![FontSpec::Generic(GenericFamily::Monospace)];

    let inter = font_set.add(FontStack::proportional(font_specs_for_setting("inter")));
    let manrope = font_set.add(FontStack::proportional(font_specs_for_setting("manrope")));
    let system = font_set.add(FontStack::proportional(font_specs_for_setting("system")));

    let chat_trimmed = chat_font_family.trim();
    let app_trimmed = app_font_family.trim();

    let custom_chat =
        if !is_builtin_font_spec(chat_trimmed) && font_set.stacks.len() < FontSet::MAX_STACKS {
            let kind = font_set.add(FontStack::proportional(font_specs_for_setting(
                chat_trimmed,
            )));
            Some((chat_trimmed.to_string(), kind))
        } else {
            None
        };

    let custom_app = if !is_builtin_font_spec(app_trimmed)
        && !custom_chat
            .as_ref()
            .is_some_and(|(name, _)| name.eq_ignore_ascii_case(app_trimmed))
        && font_set.stacks.len() < FontSet::MAX_STACKS
    {
        let kind = font_set.add(FontStack::proportional(font_specs_for_setting(app_trimmed)));
        Some((app_trimmed.to_string(), kind))
    } else {
        None
    };

    let custom_preview = preview_font_family.and_then(|raw| {
        let trimmed = raw.trim();
        if is_builtin_font_spec(trimmed)
            || custom_chat
                .as_ref()
                .is_some_and(|(name, _)| name.eq_ignore_ascii_case(trimmed))
            || custom_app
                .as_ref()
                .is_some_and(|(name, _)| name.eq_ignore_ascii_case(trimmed))
            || font_set.stacks.len() >= FontSet::MAX_STACKS
        {
            return None;
        }
        let kind = font_set.add(FontStack::proportional(font_specs_for_setting(trimmed)));
        Some((trimmed.to_string(), kind))
    });

    let registered = RegisteredFonts {
        inter,
        manrope,
        system,
        custom_chat,
        custom_app,
        custom_preview,
    };
    (font_set, registered)
}

/// Builds a `cpui::FontSet` from the configured application and chat fonts.
/// Returns `Some(FontKind)` when chat uses a distinct font stack from the UI font.
pub fn build_font_set(app_font: &str, chat_font: &str) -> (FontSet, Option<FontKind>) {
    let ui_specs = font_specs_for_setting(app_font);
    let mut font_set = FontSet::default();
    font_set.ui = ui_specs;
    font_set.mono = vec![FontSpec::Generic(GenericFamily::Monospace)];

    let chat_trimmed = chat_font.trim();
    let app_trimmed = app_font.trim();
    if chat_trimmed.is_empty()
        || chat_trimmed.eq_ignore_ascii_case(CHAT_FONT_INHERIT)
        || chat_trimmed.eq_ignore_ascii_case(app_trimmed)
    {
        return (font_set, None);
    }

    let chat_specs = font_specs_for_setting(chat_trimmed);
    let chat_kind = font_set.add(FontStack::proportional(chat_specs));
    (font_set, Some(chat_kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_fonts_resolves_builtin_and_custom_startup_fonts() {
        let (font_set, registered) =
            build_registered_font_set("inter", "Segoe UI Variable Static Text");

        assert_eq!(registered.inter, FontKind::Custom(0));
        assert_eq!(registered.manrope, FontKind::Custom(1));
        assert_eq!(registered.system, FontKind::Custom(2));
        assert_eq!(
            registered.custom_chat,
            Some((
                "Segoe UI Variable Static Text".to_string(),
                FontKind::Custom(3)
            ))
        );
        assert!(registered.custom_app.is_none());
        assert_eq!(font_set.stacks.len(), 4);

        assert_eq!(registered.resolve_app_font("inter"), FontKind::Custom(0));
        assert_eq!(registered.resolve_app_font("Manrope"), FontKind::Custom(1));
        assert_eq!(registered.resolve_app_font("system"), FontKind::Custom(2));
        assert_eq!(
            registered.resolve_chat_font("Segoe UI Variable Static Text", "inter"),
            FontKind::Custom(3)
        );
        assert_eq!(
            registered.resolve_chat_font("segoe ui variable static text", "inter"),
            FontKind::Custom(3)
        );
        assert_eq!(
            registered.resolve_chat_font("inherit", "manrope"),
            FontKind::Custom(1)
        );
        assert_eq!(
            registered.resolve_chat_font("default", "system"),
            FontKind::Custom(2)
        );
        assert_eq!(
            registered.resolve_chat_font("", "inter"),
            FontKind::Custom(0)
        );
    }

    #[test]
    fn registered_fonts_supports_distinct_custom_app_and_chat_fonts() {
        let (font_set, registered) =
            build_registered_font_set("Noto Sans", "Segoe UI Variable Static Text");
        assert_eq!(font_set.stacks.len(), 5);
        assert_eq!(
            registered.resolve_chat_font("Segoe UI Variable Static Text", "Noto Sans"),
            FontKind::Custom(3)
        );
        assert_eq!(
            registered.resolve_app_font("Noto Sans"),
            FontKind::Custom(4)
        );
        assert_eq!(
            registered.resolve_chat_font("inherit", "Noto Sans"),
            FontKind::Custom(4)
        );
    }

    #[test]
    fn build_registered_font_set_with_preview_registers_os_font_within_max_stacks() {
        let (font_set, registered) = build_registered_font_set_with_preview(
            "Noto Sans",
            "Segoe UI Variable Static Text",
            Some("JetBrains Mono"),
        );

        assert!(font_set.stacks.len() <= FontSet::MAX_STACKS);
        assert_eq!(font_set.stacks.len(), 6);
        assert!(registered.contains_family("inter"));
        assert!(registered.contains_family("Noto Sans"));
        assert!(registered.contains_family("Segoe UI Variable Static Text"));
        assert!(registered.contains_family("JetBrains Mono"));
        assert!(registered.contains_family("jetbrains mono"));
        assert!(!registered.contains_family("Comic Sans MS"));

        assert_eq!(
            registered.resolve_preview_font("JetBrains Mono"),
            FontKind::Custom(5)
        );
        assert_eq!(
            registered.resolve_preview_font("Segoe UI Variable Static Text"),
            FontKind::Custom(3)
        );
        assert_eq!(
            registered.resolve_preview_font("inter"),
            FontKind::Custom(0)
        );

        // Duplicate preview of an already-registered font reuses its stack without wasting a slot.
        let (dedup_set, dedup_reg) = build_registered_font_set_with_preview(
            "Noto Sans",
            "Segoe UI Variable Static Text",
            Some("segoe ui variable static text"),
        );
        assert_eq!(dedup_set.stacks.len(), 5);
        assert!(dedup_reg.custom_preview.is_none());
        assert_eq!(
            dedup_reg.resolve_preview_font("Segoe UI Variable Static Text"),
            FontKind::Custom(3)
        );
    }

    #[test]
    fn directwrite_lut_boosts_white_and_colored_usernames_without_luminance_cliff() {
        use cpui::__test_support::directwrite_lut;

        let lum_bin = |r: f32, g: f32, b: f32| -> usize {
            let lum = 0.30 * r + 0.59 * g + 0.11 * b;
            (lum * 15.0).round().clamp(0.0, 15.0) as usize
        };

        // White `#eeeeee` (bin 14) on dark background.
        let white_bin = lum_bin(
            0xee as f32 / 255.0,
            0xee as f32 / 255.0,
            0xee as f32 / 255.0,
        );
        let white_lut = directwrite_lut(white_bin as f32 / 15.0, 1.0);
        assert_eq!(white_lut[0], 0);
        assert_eq!(white_lut[255], 255);
        // Old `1 - (1 - 0.5)^1.25 = 0.580` (~148); DirectWrite gamma=1.8 lifts it to ~171.
        assert!(
            white_lut[128] >= 165,
            "expected white mid-coverage boost >= 165, got {}",
            white_lut[128]
        );

        // Twitch red `#ff5555` (Rec.709 lum 0.475 previously fell into the thin 1.1 curve ~136).
        let red_bin = lum_bin(1.0, 0x55 as f32 / 255.0, 0x55 as f32 / 255.0);
        let red_lut = directwrite_lut(red_bin as f32 / 15.0, 1.0);
        assert_eq!(red_lut[0], 0);
        assert_eq!(red_lut[255], 255);
        assert!(
            red_lut[128] >= 155,
            "expected #ff5555 mid-coverage boost >= 155 (no 0.5 lum cliff), got {}",
            red_lut[128]
        );

        // Smooth transition across luminance ~0.5 (bins 7 vs 8) — no sudden cliff.
        let lut_7 = directwrite_lut(7.0 / 15.0, 1.0);
        let lut_8 = directwrite_lut(8.0 / 15.0, 1.0);
        let delta = lut_7[128].abs_diff(lut_8[128]);
        assert!(
            delta <= 8,
            "expected smooth LUT transition across lum=0.5, got delta={delta} (bin7={}, bin8={})",
            lut_7[128],
            lut_8[128]
        );
    }

    #[test]
    fn shortcut_char_maps_cyrillic_and_ascii_control_chars_to_latin() {
        use cpui::__test_support::{
            WinitKeyCode, WinitPhysicalKey, physical_shortcut_char, shortcut_char,
        };

        let key_v = WinitPhysicalKey::Code(WinitKeyCode::KeyV);
        let key_c = WinitPhysicalKey::Code(WinitKeyCode::KeyC);

        // Russian Cyrillic 'м' + KeyV with command held -> 'v'
        assert_eq!(shortcut_char('м', key_v, true), 'v');
        // ASCII control char '\x16' (Ctrl+V) + KeyV with command held -> 'v'
        assert_eq!(shortcut_char('\x16', key_v, true), 'v');
        // ASCII control char '\x03' (Ctrl+C) + KeyC with command held -> 'c'
        assert_eq!(shortcut_char('\x03', key_c, true), 'c');
        // Direct physical shortcut lookup for Unidentified/Dead keys
        assert_eq!(physical_shortcut_char(key_v), Some('v'));
        assert_eq!(physical_shortcut_char(key_c), Some('c'));
        assert_eq!(
            physical_shortcut_char(WinitPhysicalKey::Code(WinitKeyCode::BracketLeft)),
            None
        );
        // Without command modifier, Cyrillic stays Cyrillic
        assert_eq!(shortcut_char('м', key_v, false), 'м');
        // Printable ASCII on non-QWERTY layouts (e.g. Dvorak 'j' at KeyC) keeps its letter
        assert_eq!(shortcut_char('j', key_c, true), 'j');
    }

    #[test]
    fn ui_set_fonts_applies_live_without_error() {
        struct FontSwapApp {
            swapped: bool,
        }
        impl cpui::App for FontSwapApp {
            fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
                if !self.swapped {
                    self.swapped = true;
                    let (font_set, _) =
                        build_registered_font_set_with_preview("manrope", "inter", Some("system"));
                    ui.set_fonts(font_set);
                }
                ui.text("Live font swap test");
            }
        }

        let Ok(mut target) = cpui::Offscreen::new(240.0, 60.0, 1.0) else {
            return;
        };
        let mut ctx = cpui::Context::new(cpui::Theme::dark());
        let mut app = FontSwapApp { swapped: false };
        let output = ctx.frame(&mut target, &mut app);
        assert!(app.swapped);
        assert!(output.drawn);
    }
}
