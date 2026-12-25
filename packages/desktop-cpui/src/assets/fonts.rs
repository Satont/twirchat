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
}

impl Default for RegisteredFonts {
    fn default() -> Self {
        Self {
            inter: FontKind::Custom(0),
            manrope: FontKind::Custom(1),
            system: FontKind::Custom(2),
            custom_chat: None,
            custom_app: None,
        }
    }
}

impl RegisteredFonts {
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
        self.resolve_app_font(app_spec)
    }
}

/// Builds a multi-stack `cpui::FontSet` containing:
/// - `FontKind::Ui`: startup `app_font_family`
/// - `Custom(0)`: Inter (`INTER_VARIABLE_TTF`)
/// - `Custom(1)`: Manrope (`MANROPE_VARIABLE_TTF`)
/// - `Custom(2)`: System UI (`GenericFamily::SansSerif`)
/// - `Custom(3)`: startup `chat_font_family` if it is a custom OS font
/// - `Custom(4)`: startup `app_font_family` if it is a distinct custom OS font
pub fn build_registered_font_set(
    app_font_family: &str,
    chat_font_family: &str,
) -> (FontSet, RegisteredFonts) {
    let mut font_set = FontSet::default();
    font_set.ui = font_specs_for_setting(app_font_family);
    font_set.mono = vec![FontSpec::Generic(GenericFamily::Monospace)];

    let inter = font_set.add(FontStack::proportional(font_specs_for_setting("inter")));
    let manrope = font_set.add(FontStack::proportional(font_specs_for_setting("manrope")));
    let system = font_set.add(FontStack::proportional(font_specs_for_setting("system")));

    let chat_trimmed = chat_font_family.trim();
    let app_trimmed = app_font_family.trim();

    let custom_chat = if !is_builtin_font_spec(chat_trimmed) {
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
    {
        let kind = font_set.add(FontStack::proportional(font_specs_for_setting(app_trimmed)));
        Some((app_trimmed.to_string(), kind))
    } else {
        None
    };

    let registered = RegisteredFonts {
        inter,
        manrope,
        system,
        custom_chat,
        custom_app,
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
}
