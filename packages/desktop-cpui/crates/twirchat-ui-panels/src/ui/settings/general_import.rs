use std::path::PathBuf;

use cpui::{Color, CursorIcon, Ui};

use crate::assets::UiIcon;
use crate::assets::fonts::RegisteredFonts;
use crate::config::app_version;
use crate::i18n::{plural_ru, tr};
use crate::model::{
    APP_FONT_SIZE_DEFAULT, APP_FONT_SIZE_MAX, APP_FONT_SIZE_MIN, CHAT_FONT_INHERIT, CustomPalette,
    Language, TabStyle, ThemeMode, ThemePreset, ThemeSelection,
};
use crate::runtime::AppRuntime;
use crate::store::{
    ChatterinoImportCategory, ChatterinoImportMode, ChatterinoImportSource,
    apply_chatterino_import, discover_chatterino_sources, inspect_chatterino_source,
};
use crate::theme::color::parse_color;
use crate::theme::presets::find_preset;
use crate::theme::{all_presets, clamp_app_font_size, dark_theme, resolve_theme_from_settings};
use crate::ui::settings::{
    FontPickerTarget, SettingsUiState, settings_row, settings_section_card_with_desc,
};
use crate::ui::state::ModalKind;
use crate::ui::widgets::{
    ActionButtonVariant, action_button, form_input, hairline_h, slider_bar, switch_toggle,
    toggle_group, ui_icon,
};
use crate::updater::UpdateStatus;

fn default_custom_palette() -> CustomPalette {
    CustomPalette {
        background: "#17161c".to_string(),
        surface: "#1c1b22".to_string(),
        text: "#ecebf1".to_string(),
        muted: "#9896a8".to_string(),
        accent: "#a78bfa".to_string(),
        link: None,
        system_text: None,
        tab_background: None,
        active_tab_background: None,
        chat_header_background: None,
        chat_input_background: None,
    }
}

pub fn font_display_label(setting: &str, is_chat: bool) -> (String, &'static str) {
    font_display_label_for(setting, is_chat, Language::En)
}

pub fn font_display_label_for(
    setting: &str,
    is_chat: bool,
    lang: Language,
) -> (String, &'static str) {
    let t = setting.trim();
    if is_chat && (t.is_empty() || t.eq_ignore_ascii_case(CHAT_FONT_INHERIT)) {
        return (
            tr(lang, "Same as app", "Как у приложения").to_string(),
            tr(lang, "Inherited", "Как в приложении"),
        );
    }
    if t.is_empty() || t.eq_ignore_ascii_case("inter") {
        return ("Inter".to_string(), tr(lang, "Bundled", "Встроенный"));
    }
    if t.eq_ignore_ascii_case("manrope") {
        return ("Manrope".to_string(), tr(lang, "Bundled", "Встроенный"));
    }
    if t.eq_ignore_ascii_case("system") {
        return (
            tr(lang, "System UI", "Системный").to_string(),
            tr(lang, "Default", "По умолчанию"),
        );
    }
    (t.to_string(), tr(lang, "System", "Системный"))
}

/// Category 1: General (Appearance + All 42 Theme Presets + Custom 11-Field Palette + Fonts + Updates).
pub fn render_general_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    active_modal: &mut ModalKind,
    registered_fonts: &RegisteredFonts,
    dirty: bool,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let mut open_font: Option<(FontPickerTarget, String)> = None;
    let mut open_chat_appearance = false;
    let mut update_action: Option<UpdateUiAction> = None;

    let updater = runtime.updater.clone();
    let update_status = updater.status();

    let draft = settings_ui.ensure_draft(&runtime.prefs);
    let app = &mut draft.app_settings;
    let lang = app.language;

    // Section 1: Appearance
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Brush),
        tr(lang, "Appearance", "Внешний вид"),
        None,
        lang,
        dirty,
        narrow,
        |ui, icon_cache| {
            // Chat Appearance dialog shortcut
            settings_row(
                ui,
                &theme,
                tr(lang, "Chat appearance", "Оформление чата"),
                Some(tr(
                    lang,
                    "Customize chat font size, avatars, badges, layout, and pane header buttons with live preview",
                    "Размер шрифта чата, аватары, значки, макет и кнопки панели с живым предпросмотром",
                )),
                narrow,
                |ui| {
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Open chat appearance…", "Открыть оформление чата…"),
                        ActionButtonVariant::Accent,
                        false,
                    )
                    .clicked()
                    {
                        open_chat_appearance = true;
                    }
                },
            );
            hairline_h(ui, theme.border);

            // Language
            settings_row(
                ui,
                &theme,
                tr(lang, "Language", "Язык"),
                Some(tr(
                    lang,
                    "Interface language (English or Russian)",
                    "Язык интерфейса",
                )),
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut app.language,
                        &[(Language::En, "English"), (Language::Ru, "Русский")],
                    );
                },
            );
            hairline_h(ui, theme.border);

            // Show OBS Remote button in nav
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Show OBS Remote button in navigation",
                    "Показывать кнопку OBS Remote",
                ),
                Some(tr(
                    lang,
                    "Pin the OBS Studio remote controller tab in the top navigation bar",
                    "Закрепить кнопку пульта OBS Studio на верхней панели навигации",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.show_obs_remote_button, false);
                },
            );
            hairline_h(ui, theme.border);

            // Tab style
            settings_row(
                ui,
                &theme,
                tr(lang, "Tab style", "Стиль вкладок"),
                Some(tr(
                    lang,
                    "Standard channel tabs or compact low-height tabs",
                    "Обычные или компактные вкладки каналов",
                )),
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut app.tab_style,
                        &[
                            (TabStyle::Normal, tr(lang, "Normal", "Обычный")),
                            (TabStyle::Compact, tr(lang, "Compact", "Компактный")),
                        ],
                    );
                },
            );
            hairline_h(ui, theme.border);

            // Extend wrapped tabs
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Extend wrapped tabs",
                    "Растягивать перенесённые вкладки",
                ),
                Some(tr(
                    lang,
                    "Stretch channel tabs to fill available width when tabs wrap across rows",
                    "Заполнять свободную ширину в рядах вкладок перед последним рядом",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.extend_wrapped_tabs, false);
                },
            );
            hairline_h(ui, theme.border);

            // Theme selector (Dark/Light mode toggle + all 42 presets + Custom)
            ui.column().w_fill().py(8).gap(10).children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.column().gap(2).children(|ui| {
                            ui.text(tr(lang, "Theme", "Тема"))
                                .text_size(14)
                                .font_medium()
                                .text_color(theme.text);
                            ui.text(tr(
                                lang,
                                "42 built-in presets (with dual Dark/Light palettes) plus full custom palette",
                                "42 встроенных темы (с тёмным и светлым режимом) и своя палитра",
                            ))
                            .text_size(11)
                            .text_color(theme.text2);
                        });
                        let has_dual_mode = match app.theme {
                            ThemeSelection::Preset(p) => find_preset(p).light.is_some(),
                            ThemeSelection::Custom => false,
                        };
                        if has_dual_mode {
                            toggle_group(
                                ui,
                                &theme,
                                &mut app.theme_mode,
                                &[
                                    (ThemeMode::Dark, tr(lang, "Dark", "Тёмная")),
                                    (ThemeMode::Light, tr(lang, "Light", "Светлая")),
                                ],
                            );
                        }
                    });

                // Responsive wrap grid of all 42 presets + Custom
                ui.flow().w_fill().gap(8).children(|ui| {
                    for preset in all_presets() {
                        let selected = app.theme == ThemeSelection::Preset(preset.id);
                        let spec = match app.theme_mode {
                            ThemeMode::Light => preset.light.unwrap_or(preset.dark),
                            ThemeMode::Dark => preset.dark,
                        };
                        let swatches = [
                            parse_color(spec.background).unwrap_or(theme.bg),
                            parse_color(spec.surface).unwrap_or(theme.surface),
                            parse_color(spec.text).unwrap_or(theme.text),
                            parse_color(spec.muted).unwrap_or(theme.text2),
                            parse_color(spec.accent).unwrap_or(theme.accent.primary),
                        ];
                        let (_, card_r) = ui
                            .column()
                            .w(122)
                            .p(8)
                            .gap(6)
                            .rounded(7)
                            .bg(if selected {
                                theme.accent.tint12
                            } else {
                                theme.surface2
                            })
                            .border(
                                1,
                                if selected {
                                    theme.accent.primary
                                } else {
                                    theme.border
                                },
                            )
                            .hover(|s| s.border(1, theme.accent.primary))
                            .children_with_response(|ui| {
                                ui.row()
                                    .w_fill()
                                    .h(13)
                                    .rounded(4)
                                    .overflow_hidden()
                                    .children(|ui| {
                                        for c in swatches {
                                            ui.row().fill().h(13).bg(c);
                                        }
                                    });
                                ui.row()
                                    .w_fill()
                                    .justify_between()
                                    .items_center()
                                    .children(|ui| {
                                        ui.text(preset.label)
                                            .text_size(11)
                                            .font_medium()
                                            .text_color(theme.text)
                                            .truncate();
                                        if selected {
                                            ui_icon(
                                                ui,
                                                icon_cache,
                                                UiIcon::Check,
                                                12.0,
                                                theme.accent.primary,
                                            );
                                        } else if preset.id == ThemePreset::NewYear {
                                            ui.text("*")
                                                .text_size(11)
                                                .font_bold()
                                                .text_color(Color::hex(0xD84B4B));
                                        }
                                    });
                            });
                        if card_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if card_r.clicked() {
                            app.theme = ThemeSelection::Preset(preset.id);
                        }
                    }

                    // Custom theme card
                    let is_custom = app.theme == ThemeSelection::Custom;
                    let preview_pal = app
                        .custom_palette
                        .clone()
                        .unwrap_or_else(default_custom_palette);
                    let custom_swatches = [
                        parse_color(&preview_pal.background).unwrap_or(dark_theme().bg),
                        parse_color(&preview_pal.surface).unwrap_or(dark_theme().surface),
                        parse_color(&preview_pal.text).unwrap_or(dark_theme().text),
                        parse_color(&preview_pal.muted).unwrap_or(dark_theme().text2),
                        parse_color(&preview_pal.accent).unwrap_or(dark_theme().accent.primary),
                    ];
                    let (_, custom_r) = ui
                        .column()
                        .w(122)
                        .p(8)
                        .gap(6)
                        .rounded(7)
                        .bg(if is_custom {
                            theme.accent.tint12
                        } else {
                            theme.surface2
                        })
                        .border(
                            1,
                            if is_custom {
                                theme.accent.primary
                            } else {
                                theme.border
                            },
                        )
                        .hover(|s| s.border(1, theme.accent.primary))
                        .children_with_response(|ui| {
                            ui.row()
                                .w_fill()
                                .h(13)
                                .rounded(4)
                                .overflow_hidden()
                                .children(|ui| {
                                    for c in custom_swatches {
                                        ui.row().fill().h(13).bg(c);
                                    }
                                });
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text(tr(lang, "Custom", "Своя тема"))
                                        .text_size(11)
                                        .font_bold()
                                        .text_color(theme.text);
                                    if is_custom {
                                        ui_icon(
                                            ui,
                                            icon_cache,
                                            UiIcon::Check,
                                            12.0,
                                            theme.accent.primary,
                                        );
                                    }
                                });
                        });
                    if custom_r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if custom_r.clicked() {
                        app.theme = ThemeSelection::Custom;
                        if app.custom_palette.is_none() {
                            app.custom_palette = Some(default_custom_palette());
                        }
                    }
                });

                // Custom 11-field hex/hex8 palette editor
                if app.theme == ThemeSelection::Custom {
                    let pal = app
                        .custom_palette
                        .get_or_insert_with(default_custom_palette);
                    ui.column()
                        .w_fill()
                        .p(12)
                        .gap(10)
                        .rounded(10)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .children(|ui| {
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text(tr(
                                        lang,
                                        "Custom Palette (hex / #rrggbbaa)",
                                        "Своя палитра (hex / #rrggbbaa)",
                                    ))
                                    .text_size(12)
                                    .font_semibold()
                                    .text_color(theme.text);
                                    if action_button(
                                        ui,
                                        &theme,
                                        tr(lang, "Reset to Dark", "Сбросить к тёмной теме"),
                                        ActionButtonVariant::Default,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        *pal = default_custom_palette();
                                    }
                                });

                            // 5 required fields
                            ui.text(tr(lang, "Required tokens", "Основные цвета"))
                                .text_size(11)
                                .font_semibold()
                                .text_color(theme.text2);
                            ui.flow().w_fill().gap(8).children(|ui| {
                                render_palette_field(
                                    ui,
                                    &theme,
                                    tr(lang, "Background", "Фон"),
                                    &mut pal.background,
                                    "#17161c",
                                );
                                render_palette_field(
                                    ui,
                                    &theme,
                                    tr(lang, "Surface", "Поверхность"),
                                    &mut pal.surface,
                                    "#1c1b22",
                                );
                                render_palette_field(
                                    ui,
                                    &theme,
                                    tr(lang, "Text", "Текст"),
                                    &mut pal.text,
                                    "#ecebf1",
                                );
                                render_palette_field(
                                    ui,
                                    &theme,
                                    tr(lang, "Muted", "Приглушённый текст"),
                                    &mut pal.muted,
                                    "#9896a8",
                                );
                                render_palette_field(
                                    ui,
                                    &theme,
                                    tr(lang, "Accent", "Акцент"),
                                    &mut pal.accent,
                                    "#a78bfa",
                                );
                            });

                            // 6 optional / inherited fields
                            ui.text(tr(
                                lang,
                                "Optional overrides (blank = inherited, supports #rrggbbaa)",
                                "Дополнительные цвета (пусто = из темы, поддерживает #rrggbbaa)",
                            ))
                            .text_size(11)
                            .font_semibold()
                            .text_color(theme.text2);
                            ui.flow().w_fill().gap(8).children(|ui| {
                                render_opt_palette_field(
                                    ui,
                                    &theme,
                                    tr(lang, "Link", "Ссылки"),
                                    &mut pal.link,
                                );
                                render_opt_palette_field(
                                    ui,
                                    &theme,
                                    tr(lang, "System text", "Системные сообщения"),
                                    &mut pal.system_text,
                                );
                                render_opt_palette_field(
                                    ui,
                                    &theme,
                                    tr(lang, "Tab background", "Неактивные вкладки"),
                                    &mut pal.tab_background,
                                );
                                render_opt_palette_field(
                                    ui,
                                    &theme,
                                    tr(lang, "Active tab bg", "Активная вкладка"),
                                    &mut pal.active_tab_background,
                                );
                                render_opt_palette_field(
                                    ui,
                                    &theme,
                                    tr(lang, "Chat header bg", "Шапка чата"),
                                    &mut pal.chat_header_background,
                                );
                                render_opt_palette_field(
                                    ui,
                                    &theme,
                                    tr(lang, "Chat input bg", "Поле ввода"),
                                    &mut pal.chat_input_background,
                                );
                            });
                        });
                }
            });
            hairline_h(ui, theme.border);

            // Application Font (FontPicker trigger)
            let (app_font_label, app_font_kind_tag) =
                font_display_label_for(&app.font_family, false, lang);
            settings_row(
                ui,
                &theme,
                tr(lang, "Application font", "Шрифт приложения"),
                Some(tr(
                    lang,
                    "Font used for navigation, headers, settings and modals",
                    "Шрифт для меню, вкладок, настроек и диалогов",
                )),
                narrow,
                |ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        let (_, pick_r) = ui
                            .row()
                            .px(10)
                            .py(6)
                            .gap(8)
                            .rounded(7)
                            .bg(theme.surface2)
                            .border(1, theme.border)
                            .hover(|s| s.border(1, theme.accent.primary))
                            .items_center()
                            .children_with_response(|ui| {
                                ui_icon(ui, icon_cache, UiIcon::Type, 14.0, theme.text2);
                                ui.text(&app_font_label)
                                    .text_size(12)
                                    .font_medium()
                                    .text_color(theme.text);
                                ui.row()
                                    .px(6)
                                    .py(1)
                                    .rounded(4)
                                    .bg(theme.fill)
                                    .children(|ui| {
                                        ui.text(app_font_kind_tag)
                                            .text_size(10)
                                            .text_color(theme.text2);
                                    });
                            });
                        if pick_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if pick_r.clicked() {
                            open_font = Some((FontPickerTarget::AppFont, app.font_family.clone()));
                        }
                        if !app.font_family.eq_ignore_ascii_case("inter")
                            && action_button(
                                ui,
                                &theme,
                                tr(lang, "Reset", "Сбросить"),
                                ActionButtonVariant::Ghost,
                                false,
                            )
                            .clicked()
                        {
                            app.font_family = "inter".to_string();
                        }
                    });
                },
            );
            hairline_h(ui, theme.border);

            // Application Font Size (11..20px slider + - / + / Reset)
            settings_row(
                ui,
                &theme,
                tr(lang, "Application font size", "Размер шрифта приложения"),
                Some(tr(
                    lang,
                    "Base UI text scale from 11px to 20px",
                    "Масштабирует текст в меню, вкладках, настройках и диалогах (11–20px)",
                )),
                narrow,
                |ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        let minus_r = ui
                            .row()
                            .size(26, 26)
                            .rounded(6)
                            .bg(theme.fill)
                            .border(1, theme.border)
                            .hover(|s| s.bg(theme.fill_hover))
                            .center()
                            .children_with_response(|ui| {
                                ui.text("−")
                                    .text_size(14)
                                    .font_bold()
                                    .text_color(theme.text);
                            })
                            .1;
                        if minus_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if minus_r.clicked() && app.app_font_size > APP_FONT_SIZE_MIN {
                            app.app_font_size -= 1;
                        }

                        let mut sz = f32::from(app.app_font_size);
                        if slider_bar(
                            ui,
                            &theme,
                            &mut sz,
                            f32::from(APP_FONT_SIZE_MIN),
                            f32::from(APP_FONT_SIZE_MAX),
                            130.0,
                        ) {
                            app.app_font_size = sz.round() as u16;
                        }

                        let plus_r = ui
                            .row()
                            .size(26, 26)
                            .rounded(6)
                            .bg(theme.fill)
                            .border(1, theme.border)
                            .hover(|s| s.bg(theme.fill_hover))
                            .center()
                            .children_with_response(|ui| {
                                ui.text("+")
                                    .text_size(14)
                                    .font_bold()
                                    .text_color(theme.text);
                            })
                            .1;
                        if plus_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if plus_r.clicked() && app.app_font_size < APP_FONT_SIZE_MAX {
                            app.app_font_size += 1;
                        }

                        ui.text(format!("{}px", app.app_font_size))
                            .text_size(12)
                            .font_semibold()
                            .text_color(theme.text);

                        if app.app_font_size != APP_FONT_SIZE_DEFAULT
                            && action_button(
                                ui,
                                &theme,
                                tr(lang, "Reset", "Сбросить"),
                                ActionButtonVariant::Ghost,
                                false,
                            )
                            .clicked()
                        {
                            app.app_font_size = APP_FONT_SIZE_DEFAULT;
                        }
                    });
                },
            );
            hairline_h(ui, theme.border);

            // Chat Font (FontPicker trigger)
            let (chat_font_label, chat_font_kind_tag) =
                font_display_label_for(&app.chat_font_family, true, lang);
            settings_row(
                ui,
                &theme,
                tr(lang, "Chat font", "Шрифт чата"),
                Some(tr(
                    lang,
                    "Override font family used inside chat message rows",
                    "Отдельный шрифт для сообщений чата или как у приложения",
                )),
                narrow,
                |ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        let (_, pick_r) = ui
                            .row()
                            .px(10)
                            .py(6)
                            .gap(8)
                            .rounded(7)
                            .bg(theme.surface2)
                            .border(1, theme.border)
                            .hover(|s| s.border(1, theme.accent.primary))
                            .items_center()
                            .children_with_response(|ui| {
                                ui_icon(ui, icon_cache, UiIcon::Type, 14.0, theme.text2);
                                ui.text(&chat_font_label)
                                    .text_size(12)
                                    .font_medium()
                                    .text_color(theme.text);
                                ui.row()
                                    .px(6)
                                    .py(1)
                                    .rounded(4)
                                    .bg(theme.fill)
                                    .children(|ui| {
                                        ui.text(chat_font_kind_tag)
                                            .text_size(10)
                                            .text_color(theme.text2);
                                    });
                            });
                        if pick_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if pick_r.clicked() {
                            open_font =
                                Some((FontPickerTarget::ChatFont, app.chat_font_family.clone()));
                        }
                        if !app.chat_font_family.eq_ignore_ascii_case(CHAT_FONT_INHERIT)
                            && action_button(
                                ui,
                                &theme,
                                tr(lang, "Reset", "Сбросить"),
                                ActionButtonVariant::Ghost,
                                false,
                            )
                            .clicked()
                        {
                            app.chat_font_family = CHAT_FONT_INHERIT.to_string();
                        }
                    });
                },
            );

            // Typography Preview cards matching GPUIX `AppearanceSection.tsx:86-200`
            render_typography_preview_cards(ui, app, registered_fonts, lang);
        },
    );

    // Section 2: Updates
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Refresh),
        tr(lang, "Updates", "Обновления"),
        Some(tr(
            lang,
            "Automatic update checks",
            "Автоматическая проверка обновлений",
        )),
        lang,
        false,
        narrow,
        |ui, _| {
            let is_checking = matches!(update_status, UpdateStatus::Checking);
            let is_unpackaged = matches!(update_status, UpdateStatus::Unpackaged);
            let is_busy = matches!(
                update_status,
                UpdateStatus::Checking | UpdateStatus::Downloading { .. }
            );
            settings_row(
                ui,
                &theme,
                tr(lang, "Installed version", "Версия"),
                Some(tr(
                    lang,
                    "Check GitHub Releases for newer TwirChat builds",
                    "Текущая установленная версия",
                )),
                narrow,
                |ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        ui.row()
                            .px(10)
                            .py(4)
                            .rounded(999)
                            .bg(theme.surface2)
                            .border(1, theme.border)
                            .children(|ui| {
                                ui.text(format!("v{}", app_version()))
                                    .text_size(12)
                                    .font_semibold()
                                    .text_color(theme.text);
                            });
                        let check_label = if is_checking {
                            tr(lang, "Checking…", "Проверка…")
                        } else {
                            tr(lang, "Check now", "Проверить обновления")
                        };
                        let check_disabled = is_busy || is_unpackaged;
                        if action_button(
                            ui,
                            &theme,
                            check_label,
                            ActionButtonVariant::Default,
                            check_disabled,
                        )
                        .clicked()
                            && !check_disabled
                        {
                            update_action = Some(UpdateUiAction::CheckNow);
                        }
                    });
                },
            );

            // Live updater status banner / interactive controls
            match &update_status {
                UpdateStatus::Idle => {}
                UpdateStatus::Checking => {
                    ui.row()
                        .w_fill()
                        .px(12)
                        .py(8)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .items_center()
                        .children(|ui| {
                            ui.text(tr(
                                lang,
                                "Checking for updates…",
                                "Проверяем наличие обновлений…",
                            ))
                            .text_size(12)
                            .text_color(theme.text2);
                        });
                }
                UpdateStatus::UpToDate { checked_at_version } => {
                    let msg = match lang {
                        Language::En => format!("Up to date (v{checked_at_version})"),
                        Language::Ru => {
                            format!("Установлена актуальная версия (v{checked_at_version})")
                        }
                    };
                    ui.row()
                        .w_fill()
                        .px(12)
                        .py(8)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .items_center()
                        .children(|ui| {
                            ui.text(msg)
                                .text_size(12)
                                .font_medium()
                                .text_color(theme.success_text);
                        });
                }
                UpdateStatus::Unpackaged => {
                    ui.row()
                        .w_fill()
                        .px(12)
                        .py(8)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .items_center()
                        .children(|ui| {
                            ui.text(tr(
                                lang,
                                "Updates unavailable in unpackaged build",
                                "Обновления недоступны в неупакованной сборке",
                            ))
                            .text_size(12)
                            .text_color(theme.text2);
                        });
                }
                UpdateStatus::Available {
                    version,
                    size_bytes,
                    release_notes,
                    ..
                } => {
                    let headline = match lang {
                        Language::En => format!("Update v{version} available"),
                        Language::Ru => format!("Доступно обновление v{version}"),
                    };
                    let size_label = format_update_size(*size_bytes);
                    ui.column()
                        .w_fill()
                        .p(12)
                        .gap(8)
                        .rounded(8)
                        .bg(theme.accent.tint12)
                        .border(1, theme.accent.tint45)
                        .children(|ui| {
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .gap(8)
                                .children(|ui| {
                                    ui.column().fill().gap(2).children(|ui| {
                                        ui.row().gap(8).items_center().children(|ui| {
                                            ui.text(&headline)
                                                .text_size(13)
                                                .font_semibold()
                                                .text_color(theme.text);
                                            if let Some(sz) = &size_label {
                                                ui.text(sz).text_size(11).text_color(theme.text2);
                                            }
                                        });
                                        if let Some(notes) = release_notes {
                                            let preview: String = notes
                                                .lines()
                                                .next()
                                                .unwrap_or("")
                                                .chars()
                                                .take(120)
                                                .collect();
                                            if !preview.is_empty() {
                                                ui.text(preview)
                                                    .text_size(11)
                                                    .text_color(theme.text2)
                                                    .truncate();
                                            }
                                        }
                                    });
                                    ui.row().gap(6).items_center().children(|ui| {
                                        if let Some(notes) = release_notes
                                            && !notes.trim().is_empty()
                                            && action_button(
                                                ui,
                                                &theme,
                                                tr(lang, "Release notes", "Список изменений"),
                                                ActionButtonVariant::Default,
                                                false,
                                            )
                                            .clicked()
                                        {
                                            *active_modal = ModalKind::Changelog {
                                                version: version.clone(),
                                                notes: notes.clone(),
                                            };
                                        }
                                        if action_button(
                                            ui,
                                            &theme,
                                            tr(lang, "Download", "Скачать"),
                                            ActionButtonVariant::Accent,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            update_action = Some(UpdateUiAction::Download);
                                        }
                                        if action_button(
                                            ui,
                                            &theme,
                                            tr(lang, "Skip version", "Пропустить версию"),
                                            ActionButtonVariant::Ghost,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            update_action = Some(UpdateUiAction::Skip);
                                        }
                                    });
                                });
                        });
                }
                UpdateStatus::Downloading {
                    version,
                    progress_percent,
                } => {
                    let headline = match lang {
                        Language::En => {
                            format!("Downloading v{version}… {progress_percent}%")
                        }
                        Language::Ru => {
                            format!("Загрузка v{version}… {progress_percent}%")
                        }
                    };
                    let track_w = 240.0_f32;
                    let fill_w =
                        (track_w * f32::from(*progress_percent) / 100.0).clamp(0.0, track_w);
                    ui.column()
                        .w_fill()
                        .p(12)
                        .gap(8)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .children(|ui| {
                            ui.text(headline)
                                .text_size(12)
                                .font_medium()
                                .text_color(theme.text);
                            ui.stack()
                                .size(track_w, 6.0)
                                .rounded_full()
                                .bg(theme.fill)
                                .overflow_hidden()
                                .children(|ui| {
                                    ui.row()
                                        .absolute()
                                        .left(0)
                                        .top(0)
                                        .w(fill_w)
                                        .h(6)
                                        .rounded_full()
                                        .bg(theme.accent.primary);
                                });
                        });
                }
                UpdateStatus::ReadyToRestart { version } => {
                    let headline = match lang {
                        Language::En => format!("Ready to install v{version}"),
                        Language::Ru => format!("Готово к установке v{version}"),
                    };
                    ui.row()
                        .w_fill()
                        .p(12)
                        .gap(8)
                        .rounded(8)
                        .bg(theme.accent.tint12)
                        .border(1, theme.accent.tint45)
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.text(headline)
                                .text_size(13)
                                .font_semibold()
                                .text_color(theme.text);
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Restart & Update", "Перезапустить и обновить"),
                                ActionButtonVariant::Accent,
                                false,
                            )
                            .clicked()
                            {
                                update_action = Some(UpdateUiAction::ApplyAndRestart);
                            }
                        });
                }
                UpdateStatus::Error(err) => {
                    ui.row()
                        .w_fill()
                        .p(12)
                        .gap(8)
                        .rounded(8)
                        .bg(theme.semantic.error.alpha(0.10))
                        .border(1, theme.semantic.error.alpha(0.35))
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.column().fill().gap(2).children(|ui| {
                                ui.text(tr(lang, "Update error", "Ошибка обновления"))
                                    .text_size(12)
                                    .font_semibold()
                                    .text_color(theme.danger_text);
                                ui.text(err)
                                    .text_size(11)
                                    .text_color(theme.text2)
                                    .truncate();
                            });
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Retry", "Повторить"),
                                ActionButtonVariant::Default,
                                false,
                            )
                            .clicked()
                            {
                                update_action = Some(UpdateUiAction::Retry);
                            }
                        });
                }
            }

            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Auto check on startup",
                    "Автоматически проверять обновления",
                ),
                Some(tr(
                    lang,
                    "Automatically check for updates when TwirChat starts",
                    "Проверять при запуске и каждые 10 минут",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.auto_check_updates, false);
                },
            );
        },
    );

    // Section 3: System Tray & Window Behavior
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Settings),
        tr(lang, "System tray", "Системный трей"),
        Some(tr(
            lang,
            "Background tray icon and window close behavior",
            "Значок в системном трее и поведение при закрытии окна",
        )),
        lang,
        dirty,
        narrow,
        |ui, _| {
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Close to system tray",
                    "Сворачивать в трей при закрытии",
                ),
                Some(tr(
                    lang,
                    "Hide the main window to the system tray instead of quitting when clicking close",
                    "Скрывать главное окно в системный трей вместо выхода при нажатии закрыть",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.close_to_tray, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Start minimized to tray",
                    "Запускать свёрнутым в трей",
                ),
                Some(tr(
                    lang,
                    "Launch TwirChat in the background with only the system tray icon visible",
                    "Запускать TwirChat в фоне с отображением только значка в системном трее",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.start_minimized, false);
                },
            );
        },
    );

    if open_chat_appearance {
        *active_modal = ModalKind::ChatAppearance;
    }
    if let Some((target, current_val)) = open_font {
        settings_ui.open_font_picker(target, &current_val);
        if !runtime.system_fonts_loaded {
            runtime.refresh_system_fonts();
        }
        *active_modal = ModalKind::FontPicker;
    }
    if let Some(action) = update_action {
        match action {
            UpdateUiAction::CheckNow => updater.check_now(true),
            UpdateUiAction::Download => updater.download(),
            UpdateUiAction::Skip => updater.skip_available_version(),
            UpdateUiAction::ApplyAndRestart => updater.apply_and_restart(),
            UpdateUiAction::Retry => updater.retry(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpdateUiAction {
    CheckNow,
    Download,
    Skip,
    ApplyAndRestart,
    Retry,
}

fn format_update_size(size_bytes: u64) -> Option<String> {
    if size_bytes == 0 {
        return None;
    }
    let mb = size_bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1.0 {
        Some(format!("{mb:.1} MB"))
    } else {
        let kb = size_bytes as f64 / 1024.0;
        Some(format!("{kb:.0} KB"))
    }
}

fn render_palette_field(
    ui: &mut Ui<'_>,
    theme: &crate::theme::ResolvedTheme,
    label: &str,
    value: &mut String,
    placeholder: &str,
) {
    ui.column().w(138).gap(4).children(|ui| {
        ui.text(label).text_size(11).text_color(theme.text2);
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            let swatch = parse_color(value).unwrap_or(theme.surface);
            ui.row()
                .size(16, 16)
                .rounded(4)
                .bg(swatch)
                .border(1, theme.hairline);
            form_input(ui, theme, value, placeholder);
        });
    });
}

fn render_opt_palette_field(
    ui: &mut Ui<'_>,
    theme: &crate::theme::ResolvedTheme,
    label: &str,
    value: &mut Option<String>,
) {
    let mut buf = value.clone().unwrap_or_default();
    ui.column().w(138).gap(4).children(|ui| {
        ui.text(label).text_size(11).text_color(theme.text2);
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            let swatch = parse_color(&buf).unwrap_or(Color::hex(0x000000).alpha(0.0));
            ui.row()
                .size(16, 16)
                .rounded(4)
                .bg(swatch)
                .border(1, theme.hairline);
            if form_input(ui, theme, &mut buf, "inherit").changed() {
                let t = buf.trim().to_string();
                *value = (!t.is_empty()).then_some(t);
            }
        });
    });
}

/// Category 2: Import (Full Chatterino / Fork Importer).
pub fn render_import_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let lang = settings_ui
        .draft
        .as_ref()
        .map_or(runtime.prefs.app_settings.language, |d| {
            d.app_settings.language
        });
    let ch = &mut settings_ui.chatterino;

    // Auto-discover Chatterino / Fork installations on first visit.
    if !ch.scanned_once {
        ch.scanned_once = true;
        if let Some(home) = dirs::home_dir() {
            ch.detected_sources = discover_chatterino_sources(&home);
        }
    }

    let mut inspect_source: Option<ChatterinoImportSource> = None;
    let mut do_rescan = false;
    let mut do_apply = false;
    let mut do_paste_clipboard = false;

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Download),
        tr(
            lang,
            "Chatterino / Fork Importer",
            "Импорт из Chatterino и форков",
        ),
        Some(tr(
            lang,
            "Migrate settings, moderation buttons, highlights, commands, hotkeys & tabs from compatible clients",
            "Перенесите настройки, кнопки модерации, подсветки, команды, хоткеи и вкладки из совместимых клиентов",
        )),
        lang,
        false,
        narrow,
        |ui, _| {
            // Source mode toggle: Folder / File vs Paste JSON
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut ch.paste_mode,
                        &[
                            (false, tr(lang, "Folder / File", "Папка или файл")),
                            (true, tr(lang, "Paste JSON", "Вставить JSON")),
                        ],
                    );
                    if !ch.paste_mode
                        && action_button(
                            ui,
                            &theme,
                            tr(lang, "Rescan", "Обновить"),
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                    {
                        do_rescan = true;
                    }
                });

            if !ch.paste_mode {
                // Detected installations list
                if ch.detected_sources.is_empty() {
                    ui.text(tr(
                        lang,
                        "No local Chatterino installations auto-detected. Enter a folder or file path below.",
                        "Стандартная папка Chatterino не найдена автоматически. Укажите путь ниже.",
                    ))
                    .text_size(12)
                    .text_color(theme.text2);
                } else {
                    ui.column().w_fill().gap(6).children(|ui| {
                        ui.text(tr(lang, "Detected installations", "Найденные клиенты"))
                            .text_size(12)
                            .font_semibold()
                            .text_color(theme.text2);
                        for src in &ch.detected_sources {
                            ui.row()
                                .w_fill()
                                .p(10)
                                .gap(10)
                                .rounded(8)
                                .bg(theme.surface2)
                                .border(1, theme.border)
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.column().fill().gap(3).children(|ui| {
                                        ui.row().gap(6).items_center().children(|ui| {
                                            ui.text(&src.client_label)
                                                .text_size(13)
                                                .font_semibold()
                                                .text_color(theme.text);
                                            for (present, chip) in [
                                                (src.files.settings, "settings.json"),
                                                (src.files.commands, "commands.json"),
                                                (src.files.window_layout, "window-layout.json"),
                                            ] {
                                                if present {
                                                    ui.row()
                                                        .px(6)
                                                        .py(1)
                                                        .rounded(4)
                                                        .bg(theme.fill)
                                                        .children(|ui| {
                                                            ui.text(chip)
                                                                .text_size(10)
                                                                .text_color(theme.text2);
                                                        });
                                                }
                                            }
                                        });
                                        ui.text(src.settings_dir.to_string_lossy().as_ref())
                                            .text_size(11)
                                            .text_color(theme.text2)
                                            .truncate();
                                    });
                                    if action_button(
                                        ui,
                                        &theme,
                                        tr(lang, "Inspect", "Проверить"),
                                        ActionButtonVariant::Accent,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        ch.path_input =
                                            src.settings_dir.to_string_lossy().into_owned();
                                        inspect_source = Some(ChatterinoImportSource::Path(
                                            src.settings_dir.clone(),
                                        ));
                                    }
                                });
                        }
                    });
                }

                // Custom path input + Inspect
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.row().fill().children(|ui| {
                        let r = form_input(
                            ui,
                            &theme,
                            &mut ch.path_input,
                            "/home/user/.local/share/chatterino2/Settings",
                        );
                        if r.submitted() && !ch.path_input.trim().is_empty() {
                            inspect_source = Some(ChatterinoImportSource::Path(PathBuf::from(
                                ch.path_input.trim(),
                            )));
                        }
                    });
                    let disabled = ch.path_input.trim().is_empty();
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Inspect", "Проверить"),
                        ActionButtonVariant::Accent,
                        disabled,
                    )
                    .clicked()
                        && !disabled
                    {
                        inspect_source = Some(ChatterinoImportSource::Path(PathBuf::from(
                            ch.path_input.trim(),
                        )));
                    }
                });
            } else {
                // Paste JSON mode
                ui.column().w_fill().gap(8).children(|ui| {
                    ui.textarea(&mut ch.json_input)
                        .placeholder(tr(
                            lang,
                            "Paste Chatterino settings.json, commands.json, or window-layout.json…",
                            "Вставьте JSON настроек Chatterino / Leafyrino…",
                        ))
                        .multiline(5)
                        .max_rows(8)
                        .w_fill();
                    ui.row().gap(8).children(|ui| {
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "Paste clipboard", "Вставить из буфера"),
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                        {
                            do_paste_clipboard = true;
                        }
                        let disabled = ch.json_input.trim().is_empty();
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "Inspect JSON", "Проверить JSON"),
                            ActionButtonVariant::Accent,
                            disabled,
                        )
                        .clicked()
                            && !disabled
                        {
                            inspect_source = Some(ChatterinoImportSource::Json {
                                json: ch.json_input.clone(),
                                label: Some("Pasted JSON".to_string()),
                            });
                        }
                    });
                });
            }

            if let Some(err) = &ch.error {
                ui.text(err).text_size(12).text_color(theme.danger_text);
            }
            if let Some(msg) = &ch.status_message {
                ui.text(msg).text_size(12).text_color(theme.success_text);
            }

            // Dry-run preview panel
            if let Some(parsed) = &ch.parsed {
                hairline_h(ui, theme.border);
                ui.column()
                    .w_fill()
                    .p(14)
                    .gap(10)
                    .rounded(10)
                    .bg(theme.surface2)
                    .border(1, theme.border)
                    .children(|ui| {
                        ui.row()
                            .w_fill()
                            .justify_between()
                            .items_center()
                            .children(|ui| {
                                ui.column().gap(2).children(|ui| {
                                    ui.row().gap(8).items_center().children(|ui| {
                                        ui.text(tr(
                                            lang,
                                            "Dry-Run Preview",
                                            "Предпросмотр импорта",
                                        ))
                                        .text_size(14)
                                        .font_semibold()
                                        .text_color(theme.text);
                                        ui.row()
                                            .px(7)
                                            .py(2)
                                            .rounded(999)
                                            .bg(theme.accent.tint15)
                                            .children(|ui| {
                                                ui.text(&parsed.preview.client_label)
                                                    .text_size(11)
                                                    .font_semibold()
                                                    .text_color(theme.link);
                                            });
                                    });
                                    ui.text(&parsed.preview.source_label)
                                        .text_size(11)
                                        .text_color(theme.text2)
                                        .truncate();
                                });
                                toggle_group(
                                    ui,
                                    &theme,
                                    &mut ch.mode,
                                    &[
                                        (
                                            ChatterinoImportMode::Merge,
                                            tr(lang, "Merge", "Объединить"),
                                        ),
                                        (
                                            ChatterinoImportMode::Replace,
                                            tr(lang, "Replace", "Заменить"),
                                        ),
                                    ],
                                );
                            });

                        ui.row().gap(8).children(|ui| {
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Select all", "Выбрать все"),
                                ActionButtonVariant::Ghost,
                                false,
                            )
                            .clicked()
                            {
                                for c in &parsed.preview.categories {
                                    if c.available {
                                        ch.selected.insert(c.id);
                                    }
                                }
                            }
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Select none", "Снять все"),
                                ActionButtonVariant::Ghost,
                                false,
                            )
                            .clicked()
                            {
                                ch.selected.clear();
                            }
                        });

                        for cat in &parsed.preview.categories {
                            let mut checked = ch.selected.contains(&cat.id);
                            let label = chatterino_category_label(cat.id, lang);
                            let detail = if cat.details.is_empty() {
                                tr(lang, "Not found in source", "Не найдено в профиле").to_string()
                            } else {
                                cat.details.join(" · ")
                            };
                            ui.row()
                                .w_fill()
                                .p(8)
                                .rounded(7)
                                .bg(theme.surface)
                                .border(1, theme.border)
                                .justify_between()
                                .items_center()
                                .opacity(if cat.available { 1.0 } else { 0.45 })
                                .children(|ui| {
                                    ui.column().fill().gap(2).children(|ui| {
                                        ui.row().gap(6).items_center().children(|ui| {
                                            ui.text(label)
                                                .text_size(13)
                                                .font_medium()
                                                .text_color(theme.text);
                                            if cat.available {
                                                ui.text(format!("({})", cat.item_count))
                                                    .text_size(11)
                                                    .font_semibold()
                                                    .text_color(theme.accent.primary);
                                            }
                                        });
                                        ui.text(detail).text_size(11).text_color(theme.text2);
                                    });
                                    if cat.available
                                        && switch_toggle(ui, &theme, &mut checked, true)
                                    {
                                        if checked {
                                            ch.selected.insert(cat.id);
                                        } else {
                                            ch.selected.remove(&cat.id);
                                        }
                                    }
                                });
                        }

                        let count = ch.selected.len();
                        let import_btn_label = match lang {
                            Language::En => format!(
                                "Import {count} {}",
                                if count == 1 { "category" } else { "categories" }
                            ),
                            Language::Ru => format!(
                                "Импортировать {count} {}",
                                plural_ru(count, "категорию", "категории", "категорий")
                            ),
                        };
                        ui.row()
                            .w_fill()
                            .justify_between()
                            .items_center()
                            .pt(4)
                            .children(|ui| {
                                ui.text(tr(
                                    lang,
                                    "Credentials & OAuth tokens are never imported.",
                                    "Аккаунты, OAuth-токены и пароли никогда не импортируются.",
                                ))
                                .text_size(11)
                                .text_color(theme.text2);
                                if action_button(
                                    ui,
                                    &theme,
                                    &import_btn_label,
                                    ActionButtonVariant::Accent,
                                    count == 0,
                                )
                                .clicked()
                                    && count > 0
                                {
                                    do_apply = true;
                                }
                            });
                    });
            }
        },
    );

    if do_paste_clipboard && let Some(clip) = ui.clipboard_text() {
        settings_ui.chatterino.json_input = clip;
    }
    if do_rescan && let Some(home) = dirs::home_dir() {
        settings_ui.chatterino.detected_sources = discover_chatterino_sources(&home);
    }
    if let Some(source) = inspect_source {
        match inspect_chatterino_source(&source) {
            Ok(parsed) => {
                settings_ui.chatterino.selected.clear();
                for c in &parsed.preview.categories {
                    if c.available {
                        settings_ui.chatterino.selected.insert(c.id);
                    }
                }
                settings_ui.chatterino.parsed = Some(parsed);
                settings_ui.chatterino.error = None;
                settings_ui.chatterino.status_message = None;
            }
            Err(err) => {
                settings_ui.chatterino.error = Some(err.to_string());
                settings_ui.chatterino.parsed = None;
            }
        }
    }
    if do_apply {
        let cats: Vec<ChatterinoImportCategory> =
            settings_ui.chatterino.selected.iter().copied().collect();
        let mode = settings_ui.chatterino.mode;
        if let Some(parsed) = settings_ui.chatterino.parsed.as_ref() {
            match apply_chatterino_import(&runtime.db, parsed, &cats, mode) {
                Ok(res) => {
                    runtime.reload_all_preferences_from_store();
                    settings_ui.discard_draft(&runtime.prefs);
                    let total_items: usize = res.counts.values().sum();
                    let msg = format!(
                        "Imported {} items across {} categories",
                        total_items,
                        res.imported_categories.len()
                    );
                    settings_ui.chatterino.status_message = Some(msg.clone());
                    settings_ui.chatterino.error = None;
                    runtime.push_toast(msg, false);
                }
                Err(err) => {
                    settings_ui.chatterino.error = Some(err.to_string());
                }
            }
        }
    }
}

fn chatterino_category_label(cat: ChatterinoImportCategory, lang: Language) -> &'static str {
    match cat {
        ChatterinoImportCategory::Appearance => tr(lang, "Appearance", "Внешний вид и чат"),
        ChatterinoImportCategory::Moderation => {
            tr(lang, "Moderation Buttons", "Модерация и тайм-ауты")
        }
        ChatterinoImportCategory::Rules => tr(
            lang,
            "Highlights, Ignores & Filters",
            "Подсветка, игнор и фильтры",
        ),
        ChatterinoImportCategory::Commands => tr(lang, "Custom Commands", "Свои команды"),
        ChatterinoImportCategory::Emotes => {
            tr(lang, "Emotes & Cosmetics", "Эмоуты и значки сообществ")
        }
        ChatterinoImportCategory::Similarity => {
            tr(lang, "Local R9K Similarity", "Похожие сообщения")
        }
        ChatterinoImportCategory::Channels => {
            tr(lang, "Channels & Split Tabs", "Каналы и сплит-вкладки")
        }
    }
}

#[doc(hidden)]
pub fn render_typography_preview_cards(
    ui: &mut Ui<'_>,
    app: &crate::model::AppSettings,
    registered_fonts: &RegisteredFonts,
    lang: Language,
) -> (cpui::Rect, cpui::Rect) {
    let preview_theme = resolve_theme_from_settings(app);
    let app_font_kind = registered_fonts.resolve_app_font(&app.font_family);
    let chat_font_kind =
        registered_fonts.resolve_chat_font(&app.chat_font_family, &app.font_family);
    let ui_text_scale = f32::from(clamp_app_font_size(app.app_font_size)) / 14.0;
    let preview_chat_px = f32::from(app.font_size.clamp(11, 18));
    let preview_chat_sz = preview_chat_px / ui_text_scale.max(0.5);
    let preview_chat_ts = (preview_chat_px * 0.78).round().max(10.0) / ui_text_scale.max(0.5);

    let mut iface_rect = cpui::Rect::default();
    let mut chat_rect = cpui::Rect::default();

    ui.row().w_fill().gap(10).pt(12).children(|ui| {
        let (_, iface_resp) = ui
            .column()
            .fill()
            .p(10)
            .gap(4)
            .rounded(10)
            .bg(preview_theme.bg)
            .border(1, preview_theme.border)
            .font(app_font_kind)
            .children_with_response(|ui| {
                ui.text(format!(
                    "{} · {}px",
                    tr(lang, "INTERFACE", "ИНТЕРФЕЙС"),
                    app.app_font_size
                ))
                .text_size(10)
                .font_bold()
                .text_color(preview_theme.text2);
                ui.text(tr(
                    lang,
                    "Channel Settings · General",
                    "Настройки канала · Основные",
                ))
                .text_size(13)
                .font_bold()
                .text_color(preview_theme.text);
                ui.text(tr(
                    lang,
                    "Quick switcher, tabs and menus — AaBbCc 0123",
                    "Быстрый переход, вкладки и меню — АаБбВв 0123",
                ))
                .text_size(11)
                .text_color(preview_theme.text2);
            });
        iface_rect = iface_resp.rect();

        let (_, chat_resp) = ui
            .column()
            .fill()
            .p(10)
            .gap(4)
            .rounded(10)
            .bg(preview_theme.bg)
            .border(1, preview_theme.border)
            .font(chat_font_kind)
            .children_with_response(|ui| {
                ui.text(format!("{} · {}px", tr(lang, "CHAT", "ЧАТ"), app.font_size))
                    .text_size(10)
                    .font_bold()
                    .text_color(preview_theme.text2);
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.row().gap(5).items_center().children(|ui| {
                        ui.text("21:42")
                            .text_size(preview_chat_ts)
                            .text_color(preview_theme.text2);
                        ui.text("pixelpanda")
                            .text_size(preview_chat_sz)
                            .font_bold()
                            .text_color(Color::hex(0x53FC18));
                    });
                    ui.text(tr(
                        lang,
                        "This font looks crisp and readable in chat! @chat 0123",
                        "Этот шрифт отлично читается в чате! @chat 0123",
                    ))
                    .text_size(preview_chat_sz)
                    .text_color(preview_theme.text);
                });
            });
        chat_rect = chat_resp.rect();
    });

    (iface_rect, chat_rect)
}
