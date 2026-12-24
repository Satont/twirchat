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
