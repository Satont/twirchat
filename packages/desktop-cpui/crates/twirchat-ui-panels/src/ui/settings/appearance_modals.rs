use cpui::{Color, CursorIcon, FontKind, Key, Place, Scrollbar, Ui};

use crate::assets::fonts::RegisteredFonts;
use crate::assets::{IconCache, UiIcon};
use crate::i18n::{fonts_count_label, tr};
use crate::model::{
    CHAT_FONT_INHERIT, ChatHeaderAction, ChatTheme, FeedSourceIndicator, Language,
    MentionAvatarStyle, Platform, TimestampFormat, UsernameDisplayMode,
};
use crate::runtime::AppRuntime;
use crate::theme::color::{parse_color, readable_color_on};
use crate::theme::{ResolvedTheme, clamp_app_font_size};
use crate::ui::settings::general_import::font_display_label_for;
use crate::ui::settings::{FontFilter, FontPickerTarget, SettingsUiState};
use crate::ui::state::ModalKind;
use crate::ui::widgets::{
    clicked_outside_rects, hairline_h, icon_button, platform_icon, slider_bar, switch_toggle,
    toggle_group, ui_icon,
};

const CHAT_FONT_SIZE_MIN: f32 = 11.0;
const CHAT_FONT_SIZE_MAX: f32 = 22.0;

fn header_action_meta(action: ChatHeaderAction, lang: Language) -> (UiIcon, &'static str) {
    match action {
        ChatHeaderAction::History => (UiIcon::Clock, tr(lang, "Chat history", "История чата")),
        ChatHeaderAction::Activities => (
            UiIcon::Globe,
            tr(lang, "Channel activities", "Активности канала"),
        ),
        ChatHeaderAction::Whispers => (UiIcon::Reply, tr(lang, "Whispers", "Шёпоты")),
        ChatHeaderAction::Filters => (
            UiIcon::Sliders,
            tr(lang, "Message filters", "Фильтры сообщений"),
        ),
        ChatHeaderAction::Moderation => (
            UiIcon::Ban,
            tr(lang, "Moderation buttons", "Кнопки модерации"),
        ),
        ChatHeaderAction::Search => (
            UiIcon::Search,
            tr(lang, "Search messages", "Поиск сообщений"),
        ),
        ChatHeaderAction::Chatters => (UiIcon::Users, tr(lang, "Chatters", "Зрители")),
        ChatHeaderAction::Settings => (
            UiIcon::Settings,
            tr(lang, "Chat appearance", "Оформление чата"),
        ),
    }
}

fn mention_style_label(style: MentionAvatarStyle, lang: Language) -> &'static str {
    match style {
        MentionAvatarStyle::Pill => tr(lang, "Pill", "С плашкой"),
        MentionAvatarStyle::Inline => tr(lang, "Inline", "Без плашки"),
        MentionAvatarStyle::Chip => tr(lang, "Next to author", "Рядом с автором"),
        MentionAvatarStyle::Off => tr(lang, "Off", "Выкл"),
    }
}

fn mention_style_hint(style: MentionAvatarStyle, lang: Language) -> &'static str {
    match style {
        MentionAvatarStyle::Pill => tr(
            lang,
            "Shows a compact avatar and @mention inside a rounded pill.",
            "Показывает аватар и @ник внутри скруглённой плашки.",
        ),
        MentionAvatarStyle::Inline => tr(
            lang,
            "Shows the avatar directly before @mention without a pill background.",
            "Показывает аватар перед @ником без фоновой плашки.",
        ),
        MentionAvatarStyle::Chip => tr(
            lang,
            "Places the mentioned user's avatar next to the author name.",
            "Размещает аватар упомянутого пользователя рядом с ником автора.",
        ),
        MentionAvatarStyle::Off => tr(
            lang,
            "Hides mentioned user avatars and shows plain highlighted @mentions.",
            "Скрывает аватары в упоминаниях и оставляет только подсветку @ника.",
        ),
    }
}

fn avatar_initial_utf8(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_string())
}

fn format_preview_time(hour: u32, min: u32, sec: u32, fmt: TimestampFormat) -> String {
    match fmt {
        TimestampFormat::HhMmSs24 => format!("{hour:02}:{min:02}:{sec:02}"),
        TimestampFormat::HhMm24 => format!("{hour:02}:{min:02}"),
        TimestampFormat::HhMmSsMillis24 => format!("{hour:02}:{min:02}:{sec:02}.000"),
        TimestampFormat::HhMm12 => {
            let (h12, suffix) = if hour == 0 {
                (12, "AM")
            } else if hour < 12 {
                (hour, "AM")
            } else if hour == 12 {
                (12, "PM")
            } else {
                (hour - 12, "PM")
            };
            format!("{h12:02}:{min:02} {suffix}")
        }
        TimestampFormat::HhMmSs12 => {
            let (h12, suffix) = if hour == 0 {
                (12, "AM")
            } else if hour < 12 {
                (hour, "AM")
            } else if hour == 12 {
                (12, "PM")
            } else {
                (hour - 12, "PM")
            };
            format!("{h12:02}:{min:02}:{sec:02} {suffix}")
        }
    }
}

/// Renders the live-saving `ChatAppearanceDialog` (`ModalKind::ChatAppearance`, 780px wide)
/// matching GPUIX `ChatAppearanceDialog.tsx` + `ChatAppearancePreview.tsx` 1-to-1.
pub fn render_chat_appearance_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    active_modal: &mut ModalKind,
    registered_fonts: &RegisteredFonts,
) {
    let theme = runtime.resolved_theme;
    let lang = runtime.prefs.app_settings.language;
    let (win_w, win_h) = ui.window_size();
    let narrow = win_w < 820.0;
    let card_w = 780.0_f32.min((win_w - 32.0).max(300.0));
    let max_h = (win_h * 0.88).max(260.0);
    let scroll_max_h = (max_h - 76.0).max(160.0);
    let ui_text_scale = f32::from(clamp_app_font_size(
        runtime.prefs.app_settings.app_font_size,
    )) / 14.0;
    let chat_font_kind = registered_fonts.resolve_chat_font(
        &runtime.prefs.app_settings.chat_font_family,
        &runtime.prefs.app_settings.font_family,
    );

    let mut dismissed = ui.take_key(Key::Escape);
    let mut dirty = false;
    let mut open_font_picker = false;

    ui.overlay(Place::Fill)
        .fill()
        .bg(theme.semantic.backdrop)
        .center()
        .children(|ui| {
            let (_, card_resp) = ui
                .column()
                .w(card_w)
                .max_h(max_h)
                .bg(theme.dialog)
                .border(1, theme.dialog_border)
                .rounded(14)
                .shadow_lg()
                .overflow_hidden()
                .children_with_response(|ui| {
                    // Custom GPUIX Header (`py(18) px(20)`)
                    ui.row()
                        .w_fill()
                        .py(18)
                        .px(20)
                        .gap(12)
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.column().fill().gap(2).children(|ui| {
                                ui.text(tr(lang, "Chat appearance", "Оформление чата"))
                                    .text_size(16)
                                    .font_bold()
                                    .text_color(theme.text);
                                ui.text(tr(
                                    lang,
                                    "Preview updates live as you adjust settings.",
                                    "Предпросмотр обновляется при изменении настроек.",
                                ))
                                .text_size(11)
                                .text_color(theme.text2);
                            });

                            let (_, close_r) = ui
                                .row()
                                .size(30, 30)
                                .rounded(7)
                                .center()
                                .hover(|s| s.bg(theme.fill_hover))
                                .children_with_response(|ui| {
                                    ui_icon(
                                        ui,
                                        &mut runtime.icon_cache,
                                        UiIcon::Close,
                                        18.0,
                                        theme.text2,
                                    );
                                });
                            if close_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            ui.tooltip(&close_r, tr(lang, "Close", "Закрыть"));
                            if close_r.clicked() {
                                dismissed = true;
                            }
                        });
                    hairline_h(ui, theme.border);

                    let app = &mut runtime.prefs.app_settings;
                    let icon_cache = &mut runtime.icon_cache;

                    ui.scroll()
                        .w_fill()
                        .max_h(scroll_max_h)
                        .scrollbar(Scrollbar::Auto)
                        .children(|ui| {
                            ui.column().w_fill().p(20).gap(16).children(|ui| {
                                // 1. Top Full-Width Preview Card
                                render_live_chat_preview_card(
                                    ui,
                                    icon_cache,
                                    &theme,
                                    app,
                                    chat_font_kind,
                                    ui_text_scale,
                                    lang,
                                    narrow,
                                );

                                // 2. Two-Column Split Grid Below Preview
                                if narrow {
                                    ui.column().w_fill().gap(16).children(|ui| {
                                        render_appearance_left_column(
                                            ui, icon_cache, &theme, app, lang, true, &mut dirty,
                                        );
                                        render_appearance_right_column(
                                            ui,
                                            icon_cache,
                                            &theme,
                                            app,
                                            lang,
                                            &mut dirty,
                                            &mut open_font_picker,
                                        );
                                    });
                                } else {
                                    ui.row().w_fill().gap(16).items_stretch().children(|ui| {
                                        ui.column().fill().children(|ui| {
                                            render_appearance_left_column(
                                                ui, icon_cache, &theme, app, lang, false,
                                                &mut dirty,
                                            );
                                        });
                                        ui.column().fill().children(|ui| {
                                            render_appearance_right_column(
                                                ui,
                                                icon_cache,
                                                &theme,
                                                app,
                                                lang,
                                                &mut dirty,
                                                &mut open_font_picker,
                                            );
                                        });
                                    });
                                }
                            });
                        });
                });

            if clicked_outside_rects(ui, &[card_resp.rect()]) {
                dismissed = true;
            }
        });

    if dirty {
        runtime.save_app_settings();
        if let Some(d) = settings_ui.draft.as_mut() {
            d.app_settings = runtime.prefs.app_settings.clone();
        }
    }
    if open_font_picker {
        let cur = runtime.prefs.app_settings.chat_font_family.clone();
        settings_ui.open_font_picker(FontPickerTarget::ChatAppearanceChatFont, &cur);
        if !runtime.system_fonts_loaded {
            runtime.refresh_system_fonts();
        }
        *active_modal = ModalKind::FontPicker;
    } else if dismissed {
        *active_modal = ModalKind::None;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_appearance_left_column(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    theme: &ResolvedTheme,
    app: &mut crate::model::AppSettings,
    lang: Language,
    narrow: bool,
    dirty: &mut bool,
) {
    ui.column().w_fill().gap(16).children(|ui| {
        // Card 1: Font size + Display toggles + Feed source indicator
        ui.column()
            .w_fill()
            .p(16)
            .rounded(12)
            .bg(theme.surface)
            .border(1, theme.border)
            .children(|ui| {
                // Font size section
                ui.column().w_fill().mb(16).children(|ui| {
                    ui.row()
                        .w_fill()
                        .mb(10)
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.row().gap(6).items_center().children(|ui| {
                                ui_icon(ui, icon_cache, UiIcon::Sliders, 12.0, theme.text2);
                                ui.text(tr(lang, "FONT SIZE", "РАЗМЕР ШРИФТА"))
                                    .text_size(12)
                                    .font_semibold()
                                    .text_color(theme.text2);
                            });
                            ui.text(format!("{}px", app.font_size))
                                .text_size(12)
                                .font_medium()
                                .text_color(theme.text);
                        });

                    let mut fs =
                        f32::from(app.font_size).clamp(CHAT_FONT_SIZE_MIN, CHAT_FONT_SIZE_MAX);
                    let slider_w = if narrow { 208.0 } else { 260.0 };
                    if slider_bar(
                        ui,
                        theme,
                        &mut fs,
                        CHAT_FONT_SIZE_MIN,
                        CHAT_FONT_SIZE_MAX,
                        slider_w,
                    ) {
                        app.font_size = fs.round() as u16;
                        *dirty = true;
                    }

                    ui.row().w_fill().mt(4).justify_between().children(|ui| {
                        ui.text("11").text_size(10).text_color(theme.text2);
                        ui.text("22").text_size(10).text_color(theme.text2);
                    });
                    ui.text(tr(
                        lang,
                        "Ctrl + scroll over chat adjusts size.",
                        "Ctrl + прокрутка над чатом меняет размер.",
                    ))
                    .text_size(10)
                    .text_color(theme.text2)
                    .mt(4);
                });

                // Display section
                ui.column().w_fill().children(|ui| {
                    ui.row().gap(6).mb(10).items_center().children(|ui| {
                        ui_icon(ui, icon_cache, UiIcon::Settings, 12.0, theme.text2);
                        ui.text(tr(lang, "DISPLAY", "ОТОБРАЖЕНИЕ"))
                            .text_size(12)
                            .font_semibold()
                            .text_color(theme.text2);
                    });

                    let mut prev_show_mention = app.show_mention_avatar;
                    let toggles: [(&str, Option<&str>, &mut bool); 10] = [
                        (
                            tr(lang, "Platform color stripe", "Цветная полоса"),
                            None,
                            &mut app.show_platform_color_stripe,
                        ),
                        (
                            tr(lang, "Platform icon", "Иконка платформы"),
                            None,
                            &mut app.show_platform_icon,
                        ),
                        (tr(lang, "Avatars", "Аватары"), None, &mut app.show_avatars),
                        (
                            tr(
                                lang,
                                "Mentioned user avatar",
                                "Аватар упомянутого пользователя",
                            ),
                            None,
                            &mut app.show_mention_avatar,
                        ),
                        (tr(lang, "Badges", "Значки"), None, &mut app.show_badges),
                        (
                            tr(lang, "Timestamps", "Время"),
                            None,
                            &mut app.show_timestamp,
                        ),
                        (
                            tr(lang, "Channel label", "Название канала"),
                            None,
                            &mut app.show_channel_label,
                        ),
                        (
                            tr(lang, "Message borders", "Границы сообщений"),
                            None,
                            &mut app.show_message_borders,
                        ),
                        (
                            tr(lang, "Emote session cache", "Кэш эмоутов сеанса"),
                            None,
                            &mut app.emote_session_cache,
                        ),
                        (
                            tr(lang, "Chat image previews", "Превью изображений"),
                            Some(tr(
                                lang,
                                "Loads external image URLs posted in chat",
                                "Загружает внешние ссылки на изображения из чата",
                            )),
                            &mut app.show_chat_image_previews,
                        ),
                    ];
                    let toggle_count = toggles.len();
                    for (idx, (label, hint, flag)) in toggles.into_iter().enumerate() {
                        ui.row()
                            .w_fill()
                            .pt(if idx == 0 { 0 } else { 7 })
                            .pb(7)
                            .justify_between()
                            .items_center()
                            .children(|ui| {
                                ui.column().fill().pr(8).gap(2).children(|ui| {
                                    ui.text(label).text_size(13).text_color(theme.text);
                                    if let Some(h) = hint {
                                        ui.text(h).text_size(11).text_color(theme.text2);
                                    }
                                });
                                if switch_toggle(ui, theme, flag, true) {
                                    *dirty = true;
                                }
                            });
                        if idx + 1 < toggle_count {
                            hairline_h(ui, theme.divider);
                        }
                    }

                    if app.show_mention_avatar != prev_show_mention {
                        prev_show_mention = app.show_mention_avatar;
                        if !prev_show_mention {
                            app.mention_avatar_style = MentionAvatarStyle::Off;
                        } else if app.mention_avatar_style == MentionAvatarStyle::Off {
                            app.mention_avatar_style = MentionAvatarStyle::Pill;
                        }
                    }

                    // Feed source indicator
                    ui.column().w_fill().mt(12).gap(6).children(|ui| {
                        ui.text(tr(
                            lang,
                            "Feed source indicator",
                            "Индикатор источника в ленте",
                        ))
                        .text_size(13)
                        .text_color(theme.text);
                        if toggle_group(
                            ui,
                            theme,
                            &mut app.feed_source_indicator,
                            &[
                                (FeedSourceIndicator::Channel, tr(lang, "Channel", "Канал")),
                                (
                                    FeedSourceIndicator::Platform,
                                    tr(lang, "Platform", "Платформа"),
                                ),
                                (FeedSourceIndicator::Hidden, tr(lang, "Hidden", "Скрыт")),
                            ],
                        ) {
                            *dirty = true;
                        }
                    });
                });
            });

        // Card 2: Mentioned User Avatar Style pills
        ui.column()
            .w_fill()
            .p(16)
            .rounded(12)
            .bg(theme.surface)
            .border(1, theme.border)
            .children(|ui| {
                ui.row().gap(6).mb(8).items_center().children(|ui| {
                    ui_icon(ui, icon_cache, UiIcon::Users, 12.0, theme.text2);
                    ui.text(tr(lang, "MENTIONED USER AVATAR", "АВАТАР В УПОМИНАНИЯХ"))
                        .text_size(12)
                        .font_semibold()
                        .text_color(theme.text2);
                });

                let active_style = if !app.show_mention_avatar {
                    MentionAvatarStyle::Off
                } else {
                    app.mention_avatar_style
                };

                ui.flow().w_fill().gap(6).children(|ui| {
                    for style in [
                        MentionAvatarStyle::Pill,
                        MentionAvatarStyle::Inline,
                        MentionAvatarStyle::Chip,
                        MentionAvatarStyle::Off,
                    ] {
                        let active = active_style == style;
                        let (_, pill_r) = ui
                            .row()
                            .py(5)
                            .pl(9)
                            .pr(10)
                            .rounded(14)
                            .bg(if active {
                                theme.accent.tint12
                            } else {
                                theme.fill
                            })
                            .border(
                                1,
                                if active {
                                    theme.accent.primary
                                } else {
                                    theme.hairline
                                },
                            )
                            .hover(|s| {
                                s.bg(if active {
                                    theme.accent.tint20
                                } else {
                                    theme.fill_hover
                                })
                            })
                            .items_center()
                            .children_with_response(|ui| {
                                ui.text(mention_style_label(style, lang))
                                    .text_size(11)
                                    .font_weight(if active {
                                        cpui::FontWeight::SEMIBOLD
                                    } else {
                                        cpui::FontWeight::MEDIUM
                                    })
                                    .text_color(if active {
                                        theme.accent.primary
                                    } else {
                                        theme.text
                                    });
                            });
                        if pill_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if pill_r.clicked() {
                            app.mention_avatar_style = style;
                            app.show_mention_avatar = style != MentionAvatarStyle::Off;
                            *dirty = true;
                        }
                    }
                });

                ui.text(mention_style_hint(active_style, lang))
                    .text_size(10)
                    .text_color(theme.text2)
                    .mt(6);
            });
    });
}

#[allow(clippy::too_many_arguments)]
fn render_appearance_right_column(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    theme: &ResolvedTheme,
    app: &mut crate::model::AppSettings,
    lang: Language,
    dirty: &mut bool,
    open_font_picker: &mut bool,
) {
    let has_custom_chat_font = !app.chat_font_family.trim().is_empty()
        && !app
            .chat_font_family
            .trim()
            .eq_ignore_ascii_case(CHAT_FONT_INHERIT);
    let (font_lbl, font_kind) = font_display_label_for(&app.chat_font_family, true, lang);

    // Single unified card on the right matching GPUIX screenshot
    ui.column()
        .w_fill()
        .p(16)
        .rounded(12)
        .bg(theme.surface)
        .border(1, theme.border)
        .children(|ui| {
            // 1. Chat font
            ui.column().w_fill().mb(16).gap(8).children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .gap(8)
                    .children(|ui| {
                        ui.row().gap(6).items_center().children(|ui| {
                            ui_icon(ui, icon_cache, UiIcon::Type, 12.0, theme.text2);
                            ui.text(tr(lang, "CHAT FONT", "ШРИФТ ЧАТА"))
                                .text_size(12)
                                .font_semibold()
                                .text_color(theme.text2);
                        });
                        if has_custom_chat_font {
                            let (_, reset_r) = ui
                                .row()
                                .py(1)
                                .px(6)
                                .rounded(5)
                                .hover(|s| s.bg(theme.fill_hover))
                                .children_with_response(|ui| {
                                    ui.text(tr(lang, "Same as app", "Как в приложении"))
                                        .text_size(11)
                                        .font_medium()
                                        .text_color(theme.accent.primary);
                                });
                            if reset_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if reset_r.clicked() {
                                app.chat_font_family = CHAT_FONT_INHERIT.to_string();
                                *dirty = true;
                            }
                        }
                    });

                // Full-width FontPicker dropdown trigger
                let (_, pick_r) = ui
                    .row()
                    .w_fill()
                    .px(10)
                    .py(8)
                    .gap(8)
                    .rounded(8)
                    .bg(theme.surface2)
                    .border(1, theme.border)
                    .hover(|s| s.border(1, theme.accent.primary))
                    .justify_between()
                    .items_center()
                    .children_with_response(|ui| {
                        ui.row().fill().gap(8).items_center().children(|ui| {
                            ui.text(&font_lbl)
                                .text_size(12)
                                .font_medium()
                                .text_color(theme.text)
                                .truncate();
                            ui.row()
                                .px(6)
                                .py(2)
                                .rounded(999)
                                .bg(theme.fill)
                                .border(1, theme.hairline)
                                .children(|ui| {
                                    ui.text(font_kind)
                                        .text_size(10)
                                        .font_semibold()
                                        .text_color(theme.text2);
                                });
                        });
                        ui_icon(ui, icon_cache, UiIcon::ChevronDown, 14.0, theme.text2);
                    });
                if pick_r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if pick_r.clicked() {
                    *open_font_picker = true;
                }

                ui.text(tr(
                    lang,
                    "Choose a bundled or system font just for chat.",
                    "Выберите встроенный или системный шрифт только для чата.",
                ))
                .text_size(10)
                .text_color(theme.text2);
            });

            // 2. Pane header buttons
            ui.column().w_fill().mb(16).children(|ui| {
                ui.row().gap(6).mb(8).items_center().children(|ui| {
                    ui_icon(ui, icon_cache, UiIcon::Grip, 12.0, theme.text2);
                    ui.text(tr(lang, "HEADER BUTTONS", "КНОПКИ ПАНЕЛИ"))
                        .text_size(12)
                        .font_semibold()
                        .text_color(theme.text2);
                });

                ui.flow().w_fill().gap(6).children(|ui| {
                    for action in ChatHeaderAction::ALL {
                        let (action_icon, label) = header_action_meta(action, lang);
                        let active = app.chat_header_actions.contains(&action);
                        let (_, chip_r) = ui
                            .row()
                            .py(5)
                            .pl(8)
                            .pr(9)
                            .gap(5)
                            .rounded(14)
                            .bg(if active {
                                theme.accent.tint12
                            } else {
                                theme.fill
                            })
                            .border(
                                1,
                                if active {
                                    theme.accent.primary
                                } else {
                                    theme.hairline
                                },
                            )
                            .hover(|s| {
                                s.bg(if active {
                                    theme.accent.tint20
                                } else {
                                    theme.fill_hover
                                })
                            })
                            .items_center()
                            .children_with_response(|ui| {
                                ui_icon(
                                    ui,
                                    icon_cache,
                                    if active { UiIcon::Check } else { action_icon },
                                    12.0,
                                    if active {
                                        theme.accent.primary
                                    } else {
                                        theme.text2
                                    },
                                );
                                ui.text(label)
                                    .text_size(11)
                                    .font_weight(if active {
                                        cpui::FontWeight::SEMIBOLD
                                    } else {
                                        cpui::FontWeight::MEDIUM
                                    })
                                    .text_color(if active {
                                        theme.accent.primary
                                    } else {
                                        theme.text
                                    });
                            });
                        if chip_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if chip_r.clicked() {
                            if let Some(pos) =
                                app.chat_header_actions.iter().position(|&a| a == action)
                            {
                                app.chat_header_actions.remove(pos);
                            } else {
                                app.chat_header_actions.push(action);
                            }
                            *dirty = true;
                        }
                    }
                });

                ui.text(tr(
                    lang,
                    "Hidden buttons stay in the ⋯ menu.",
                    "Скрытые кнопки остаются в меню ⋯.",
                ))
                .text_size(10)
                .text_color(theme.text2)
                .mt(6);
            });

            // 3. Localized usernames
            ui.column().w_fill().mb(16).children(|ui| {
                ui.row().gap(6).mb(8).items_center().children(|ui| {
                    ui_icon(ui, icon_cache, UiIcon::Globe, 12.0, theme.text2);
                    ui.text(tr(lang, "LOCALIZED USERNAMES", "ЛОКАЛИЗОВАННЫЕ НИКИ"))
                        .text_size(12)
                        .font_semibold()
                        .text_color(theme.text2);
                });

                ui.column().w_fill().gap(6).children(|ui| {
                    for (mode, label, example) in [
                        (
                            UsernameDisplayMode::LocalizedAndUsername,
                            tr(lang, "Localized (username)", "Локализованный (обычный)"),
                            "テスト (viewer42)",
                        ),
                        (
                            UsernameDisplayMode::Localized,
                            tr(lang, "Localized only", "Только локализованный"),
                            "テスト",
                        ),
                        (
                            UsernameDisplayMode::Username,
                            tr(lang, "Username only", "Только обычный"),
                            "viewer42",
                        ),
                    ] {
                        let active = app.username_display_mode == mode;
                        let (_, row_r) = ui
                            .row()
                            .w_fill()
                            .py(6)
                            .px(10)
                            .gap(8)
                            .rounded(8)
                            .bg(if active {
                                theme.accent.tint12
                            } else {
                                theme.fill
                            })
                            .border(
                                1,
                                if active {
                                    theme.accent.primary
                                } else {
                                    theme.hairline
                                },
                            )
                            .hover(|s| {
                                s.bg(if active {
                                    theme.accent.tint20
                                } else {
                                    theme.fill_hover
                                })
                            })
                            .justify_between()
                            .items_center()
                            .children_with_response(|ui| {
                                ui.text(label)
                                    .text_size(12)
                                    .font_weight(if active {
                                        cpui::FontWeight::SEMIBOLD
                                    } else {
                                        cpui::FontWeight::MEDIUM
                                    })
                                    .text_color(if active {
                                        theme.accent.primary
                                    } else {
                                        theme.text
                                    });
                                ui.text(example).text_size(11).text_color(theme.text2);
                            });
                        if row_r.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if row_r.clicked() && !active {
                            app.username_display_mode = mode;
                            *dirty = true;
                        }
                    }
                });
            });

            // 4. Layout (Modern vs Compact wireframe ThemeCards)
            ui.column().w_fill().children(|ui| {
                ui.row().gap(6).mb(10).items_center().children(|ui| {
                    ui_icon(ui, icon_cache, UiIcon::Chat, 12.0, theme.text2);
                    ui.text(tr(lang, "LAYOUT", "МАКЕТ"))
                        .text_size(12)
                        .font_semibold()
                        .text_color(theme.text2);
                });

                ui.row().w_fill().gap(10).children(|ui| {
                    render_theme_wireframe_card(
                        ui,
                        theme,
                        tr(lang, "Modern", "Современный"),
                        app.chat_theme == ChatTheme::Modern,
                        false,
                        || {
                            if app.chat_theme != ChatTheme::Modern {
                                app.chat_theme = ChatTheme::Modern;
                                *dirty = true;
                            }
                        },
                    );
                    render_theme_wireframe_card(
                        ui,
                        theme,
                        tr(lang, "Compact", "Компактный"),
                        app.chat_theme == ChatTheme::Compact,
                        true,
                        || {
                            if app.chat_theme != ChatTheme::Compact {
                                app.chat_theme = ChatTheme::Compact;
                                *dirty = true;
                            }
                        },
                    );
                });
            });
        });
}

fn render_theme_wireframe_card(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    label: &str,
    active: bool,
    compact: bool,
    on_click: impl FnOnce(),
) {
    let (_, card_r) = ui
        .column()
        .fill()
        .pt(10)
        .pb(8)
        .px(8)
        .gap(8)
        .rounded(10)
        .bg(if active {
            theme.accent.tint10
        } else {
            theme.fill
        })
        .border(
            1,
            if active {
                theme.accent.primary
            } else {
                theme.hairline
            },
        )
        .hover(|s| s.bg(theme.fill_hover))
        .items_center()
        .children_with_response(|ui| {
            if !compact {
                // Modern wireframe: 2 rows of circle avatar + 2 stacked bars
                ui.column().w_fill().gap(5).children(|ui| {
                    for _ in 0..2 {
                        ui.row().w_fill().gap(4).children(|ui| {
                            ui.row()
                                .size(10, 10)
                                .mt(1)
                                .rounded_full()
                                .bg(theme.scrollbar);
                            ui.column().fill().gap(2).children(|ui| {
                                ui.row()
                                    .w(44)
                                    .h(3)
                                    .rounded(2)
                                    .bg(theme.accent.primary.alpha(0.5));
                                ui.row().w_fill().h(3).rounded(2).bg(theme.hairline);
                            });
                        });
                    }
                });
            } else {
                // Compact wireframe: 3 inline rows of name bar + dot + body bar
                ui.column().w_fill().gap(5).children(|ui| {
                    for name_w in [34, 34, 22] {
                        ui.row().w_fill().gap(3).items_center().children(|ui| {
                            ui.row()
                                .w(name_w)
                                .h(3)
                                .rounded(2)
                                .bg(theme.accent.primary.alpha(0.5));
                            ui.row().size(3, 3).rounded(1).bg(theme.scrollbar);
                            ui.row().fill().h(3).rounded(2).bg(theme.hairline);
                        });
                    }
                });
            }
            ui.text(label)
                .text_size(11)
                .font_medium()
                .text_color(if active { theme.link } else { theme.text2 });
        });
    if card_r.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    if card_r.clicked() {
        on_click();
    }
}

struct PreviewSampleMsg {
    platform: Platform,
    display_name: &'static str,
    username: Option<&'static str>,
    color_hex: &'static str,
    badges: &'static [&'static str],
    time: (u32, u32, u32),
    text_en: &'static str,
    text_ru: &'static str,
    highlighted: bool,
}

const GPUIX_PREVIEW_MESSAGES: [PreviewSampleMsg; 6] = [
    PreviewSampleMsg {
        platform: Platform::Twitch,
        display_name: "nightbot",
        username: Some("nightbot"),
        color_hex: "#7dd3fc",
        badges: &["MOD"],
        time: (21, 41, 2),
        text_en: "Welcome in everyone!",
        text_ru: "Всем привет!",
        highlighted: false,
    },
    PreviewSampleMsg {
        platform: Platform::Kick,
        display_name: "pixelpanda",
        username: Some("pixelpanda"),
        color_hex: "#53fc18",
        badges: &["SUB"],
        time: (21, 41, 18),
        text_en: "The new layout looks clean",
        text_ru: "Новый макет выглядит чисто",
        highlighted: false,
    },
    PreviewSampleMsg {
        platform: Platform::YouTube,
        display_name: "mod_maya",
        username: None,
        color_hex: "#fca5a5",
        badges: &["MOD"],
        time: (21, 42, 3),
        text_en: "Looks good @chat",
        text_ru: "Выглядит хорошо, @chat",
        highlighted: false,
    },
    PreviewSampleMsg {
        platform: Platform::Twitch,
        display_name: "StreamerName",
        username: Some("streamername"),
        color_hex: "#a78bfa",
        badges: &[],
        time: (21, 42, 11),
        text_en: "Hey @chat, the preview updates live!",
        text_ru: "Привет, @chat , предпросмотр обновляется вживую!",
        highlighted: true,
    },
    PreviewSampleMsg {
        platform: Platform::Kick,
        display_name: "pixelpanda",
        username: Some("pixelpanda"),
        color_hex: "#53fc18",
        badges: &["SUB"],
        time: (21, 42, 24),
        text_en: "Guide at https://twir.app",
        text_ru: "Гайд на https://twir.app",
        highlighted: false,
    },
    PreviewSampleMsg {
        platform: Platform::Twitch,
        display_name: "テスト",
        username: Some("viewer42"),
        color_hex: "#fcd34d",
        badges: &[],
        time: (21, 42, 31),
        text_en: "The preview looks great!",
        text_ru: "Предпросмотр отлично выглядит!",
        highlighted: false,
    },
];

#[derive(Clone, Copy)]
enum PreviewTokenKind {
    Text,
    Mention,
    Link,
}

fn tokenize_preview_text(text: &str) -> Vec<(PreviewTokenKind, &str)> {
    let mut out = Vec::new();
    let mut cursor = 0usize;
    let bytes = text.as_bytes();
    while cursor < text.len() {
        let rest = &text[cursor..];
        if let Some(after_at) = rest.strip_prefix('@') {
            let end = after_at
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .map(|i| cursor + 1 + i)
                .unwrap_or(text.len());
            if end > cursor + 1 {
                out.push((PreviewTokenKind::Mention, &text[cursor..end]));
                cursor = end;
                continue;
            }
        }
        if rest.starts_with("https://") || rest.starts_with("http://") {
            let end = rest
                .find(char::is_whitespace)
                .map(|i| cursor + i)
                .unwrap_or(text.len());
            out.push((PreviewTokenKind::Link, &text[cursor..end]));
            cursor = end;
            continue;
        }
        // Scan plain text up to next '@' or 'http://' / 'https://'
        let start = cursor;
        cursor += text[cursor..].chars().next().map_or(1, char::len_utf8);
        while cursor < bytes.len() {
            let tail = &text[cursor..];
            if tail.starts_with('@') || tail.starts_with("https://") || tail.starts_with("http://")
            {
                break;
            }
            cursor += tail.chars().next().map_or(1, char::len_utf8);
        }
        out.push((PreviewTokenKind::Text, &text[start..cursor]));
    }
    out
}

fn render_preview_avatar(
    ui: &mut Ui<'_>,
    name: &str,
    color: Color,
    size_px: f32,
    ui_text_scale: f32,
) {
    let initial = avatar_initial_utf8(name);
    let font_sz = (if size_px >= 24.0 { 10.0 } else { 7.0 }) / ui_text_scale;
    ui.row()
        .size(size_px, size_px)
        .rounded_full()
        .bg(color)
        .center()
        .children(|ui| {
            ui.text(initial)
                .text_size(font_sz)
                .font_bold()
                .text_color(Color::hex(0xFFFFFF).alpha(0.9));
        });
}

fn render_preview_badges(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    badges: &[&str],
    raw_fs: f32,
    ui_text_scale: f32,
) {
    if badges.is_empty() {
        return;
    }
    let badge_sz = (raw_fs * 1.15).round().max(11.0);
    let pad_x = (badge_sz * 0.3).round().max(3.0);
    let text_sz = (badge_sz - 4.0).max(8.0) / ui_text_scale;
    ui.row().gap(2).items_center().children(|ui| {
        for &badge in badges {
            ui.row()
                .min_h(badge_sz)
                .px(pad_x)
                .py(1)
                .rounded(3)
                .bg(theme.fill_hover)
                .items_center()
                .children(|ui| {
                    ui.text(badge).text_size(text_sz).text_color(theme.text);
                });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_preview_tokens(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    tokens: &[(PreviewTokenKind, &str)],
    raw_fs: f32,
    fs: f32,
    ui_text_scale: f32,
    mention_style: MentionAvatarStyle,
) {
    let inline_av = (raw_fs * 1.1).round().clamp(12.0, 22.0);
    for &(kind, value) in tokens {
        match (kind, mention_style) {
            (PreviewTokenKind::Mention, MentionAvatarStyle::Pill) => {
                let mention_name = value.trim_start_matches('@');
                ui.row()
                    .pl(3)
                    .pr(6)
                    .py(1)
                    .gap(4)
                    .rounded(999)
                    .bg(theme.fill)
                    .border(1, theme.hairline)
                    .items_center()
                    .children(|ui| {
                        render_preview_avatar(
                            ui,
                            mention_name,
                            theme.accent.primary,
                            inline_av,
                            ui_text_scale,
                        );
                        ui.text(value)
                            .text_size(fs)
                            .font_semibold()
                            .text_color(theme.accent.primary);
                    });
            }
            (PreviewTokenKind::Mention, MentionAvatarStyle::Inline) => {
                let mention_name = value.trim_start_matches('@');
                ui.row().gap(4).items_center().children(|ui| {
                    render_preview_avatar(
                        ui,
                        mention_name,
                        theme.accent.primary,
                        inline_av,
                        ui_text_scale,
                    );
                    ui.text(value)
                        .text_size(fs)
                        .text_color(theme.accent.primary);
                });
            }
            (PreviewTokenKind::Mention, _) => {
                ui.text(value)
                    .text_size(fs)
                    .text_color(theme.accent.primary);
            }
            (PreviewTokenKind::Link, _) => {
                ui.text(value).text_size(fs).text_color(theme.link);
            }
            (PreviewTokenKind::Text, _) => {
                ui.text(value).text_size(fs).text_color(theme.text);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[doc(hidden)]
pub fn render_live_chat_preview_card(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    theme: &ResolvedTheme,
    app: &crate::model::AppSettings,
    chat_font: FontKind,
    ui_text_scale: f32,
    lang: Language,
    narrow: bool,
) -> cpui::Rect {
    let scale = ui_text_scale.max(0.5);
    let raw_fs = f32::from(app.font_size);
    let fs = raw_fs / scale;
    let ts_fs = (raw_fs * 0.78).round().max(9.0) / scale;
    let plat_icon_sz = (raw_fs * 0.85).round().max(8.0);
    let modern_av_sz = (raw_fs * 2.0).round().max(14.0);
    let compact_av_sz = (raw_fs * 1.3).round().max(12.0);
    let compact = app.chat_theme == ChatTheme::Compact;
    let mention_style = if !app.show_mention_avatar {
        MentionAvatarStyle::Off
    } else {
        app.mention_avatar_style
    };
    let preview_h = if narrow { 240.0 } else { 320.0 };

    // Outer Preview Card (`bg(theme.surface) border(1, theme.border) rounded(12) p(16) gap(12)`)
    let (_, card_resp) = ui
        .column()
        .w_fill()
        .p(16)
        .gap(12)
        .rounded(12)
        .bg(theme.surface)
        .border(1, theme.border)
        .children_with_response(|ui| {
            // Top bar: Eye + PREVIEW left, green 4px dot + LIVE right
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().pl(6).gap(6).items_center().children(|ui| {
                        ui_icon(ui, icon_cache, UiIcon::Eye, 12.0, theme.text2);
                        ui.text(tr(lang, "PREVIEW", "ПРЕДПРОСМОТР"))
                            .text_size(12)
                            .font_bold()
                            .text_color(theme.text2);
                    });
                    ui.row().pr(8).gap(4).items_center().children(|ui| {
                        ui.row().size(4, 4).rounded_full().bg(Color::hex(0x22C55E));
                        ui.text(tr(lang, "LIVE", "ВЖИВУЮ"))
                            .text_size(10)
                            .text_color(theme.text2);
                    });
                });

            // Inner chat preview box (`justify_end()`, `overflow_hidden()`)
            ui.column()
                .w_fill()
                .h(preview_h)
                .rounded(10)
                .bg(theme.bg)
                .border(1, theme.border)
                .justify_end()
                .overflow_hidden()
                .font(chat_font)
                .children(|ui| {
                    for (idx, msg) in GPUIX_PREVIEW_MESSAGES.iter().enumerate() {
                        let text = match lang {
                            Language::En => msg.text_en,
                            Language::Ru => msg.text_ru,
                        };
                        let tokens = tokenize_preview_text(text);
                        let time_str = format_preview_time(
                            msg.time.0,
                            msg.time.1,
                            msg.time.2,
                            app.timestamp_format,
                        );
                        let author_name = match msg.username {
                            Some(u) if !u.eq_ignore_ascii_case(msg.display_name) => {
                                match app.username_display_mode {
                                    UsernameDisplayMode::LocalizedAndUsername => {
                                        format!("{} ({u})", msg.display_name)
                                    }
                                    UsernameDisplayMode::Localized => msg.display_name.to_string(),
                                    UsernameDisplayMode::Username => u.to_string(),
                                }
                            }
                            _ => msg.display_name.to_string(),
                        };
                        let raw_author_color =
                            parse_color(msg.color_hex).unwrap_or(theme.accent.primary);
                        let author_color = readable_color_on(msg.color_hex, theme.bg);
                        let row_bg = if msg.highlighted && app.self_ping.enabled {
                            parse_color(&app.self_ping.color).unwrap_or(theme.accent.tint15)
                        } else {
                            Color::hex(0x000000).alpha(0.0)
                        };
                        let first_mention = if mention_style == MentionAvatarStyle::Chip {
                            tokens.iter().find_map(|&(k, v)| {
                                matches!(k, PreviewTokenKind::Mention)
                                    .then(|| v.trim_start_matches('@'))
                            })
                        } else {
                            None
                        };

                        ui.stack().w_fill().bg(row_bg).children(|ui| {
                            if app.show_platform_color_stripe {
                                ui.row().absolute().left(0).top(0).bottom(0).w(2).bg(theme
                                    .platform_colors
                                    .for_platform(msg.platform)
                                    .alpha(0.55));
                            }

                            if compact {
                                ui.flow()
                                    .w_fill()
                                    .py(3)
                                    .px(9)
                                    .gap_x(4)
                                    .gap_y(1)
                                    .items_center()
                                    .children(|ui| {
                                        if app.show_timestamp {
                                            ui.text(&time_str)
                                                .text_size(ts_fs)
                                                .text_color(theme.text2);
                                        }
                                        if app.show_avatars {
                                            render_preview_avatar(
                                                ui,
                                                &author_name,
                                                raw_author_color,
                                                compact_av_sz,
                                                scale,
                                            );
                                        }
                                        if app.show_platform_icon {
                                            platform_icon(
                                                ui,
                                                icon_cache,
                                                theme,
                                                msg.platform,
                                                plat_icon_sz,
                                            );
                                        }
                                        if app.show_badges {
                                            render_preview_badges(
                                                ui, theme, msg.badges, raw_fs, scale,
                                            );
                                        }
                                        ui.row().items_center().children(|ui| {
                                            ui.text(&author_name)
                                                .text_size(fs)
                                                .font_semibold()
                                                .text_color(author_color);
                                            ui.text(":").text_size(fs).text_color(theme.text);
                                        });
                                        if let Some(mname) = first_mention {
                                            render_preview_avatar(
                                                ui,
                                                mname,
                                                theme.accent.primary,
                                                compact_av_sz,
                                                scale,
                                            );
                                        }
                                        render_preview_tokens(
                                            ui,
                                            theme,
                                            &tokens,
                                            raw_fs,
                                            fs,
                                            scale,
                                            mention_style,
                                        );
                                    });
                            } else {
                                // Modern 2-column layout
                                let leading = app.show_platform_icon || app.show_avatars;
                                ui.row()
                                    .w_fill()
                                    .py(5)
                                    .px(10)
                                    .gap(8)
                                    .items_start()
                                    .children(|ui| {
                                        if leading {
                                            ui.row().gap(6).items_start().children(|ui| {
                                                if app.show_platform_icon {
                                                    ui.row().mt(5).opacity(0.85).children(|ui| {
                                                        platform_icon(
                                                            ui,
                                                            icon_cache,
                                                            theme,
                                                            msg.platform,
                                                            plat_icon_sz,
                                                        );
                                                    });
                                                }
                                                if app.show_avatars {
                                                    ui.row().mt(1).children(|ui| {
                                                        render_preview_avatar(
                                                            ui,
                                                            &author_name,
                                                            raw_author_color,
                                                            modern_av_sz,
                                                            scale,
                                                        );
                                                    });
                                                }
                                            });
                                        }

                                        ui.column().fill().gap(1).children(|ui| {
                                            ui.flow()
                                                .w_fill()
                                                .gap_x(4)
                                                .gap_y(1)
                                                .items_center()
                                                .children(|ui| {
                                                    if app.show_badges {
                                                        render_preview_badges(
                                                            ui, theme, msg.badges, raw_fs, scale,
                                                        );
                                                    }
                                                    ui.text(&author_name)
                                                        .text_size(fs)
                                                        .font_semibold()
                                                        .text_color(author_color);
                                                    if let Some(mname) = first_mention {
                                                        render_preview_avatar(
                                                            ui,
                                                            mname,
                                                            theme.accent.primary,
                                                            compact_av_sz,
                                                            scale,
                                                        );
                                                    }
                                                    if app.show_timestamp {
                                                        ui.text(&time_str)
                                                            .text_size(ts_fs)
                                                            .text_color(theme.text2);
                                                    }
                                                });
                                            ui.flow()
                                                .w_fill()
                                                .gap_x(4)
                                                .gap_y(1)
                                                .items_center()
                                                .children(|ui| {
                                                    render_preview_tokens(
                                                        ui,
                                                        theme,
                                                        &tokens,
                                                        raw_fs,
                                                        fs,
                                                        scale,
                                                        mention_style,
                                                    );
                                                });
                                        });
                                    });
                            }
                        });

                        if app.show_message_borders && idx + 1 < GPUIX_PREVIEW_MESSAGES.len() {
                            hairline_h(ui, theme.divider);
                        }
                    }
                });
        });
    card_resp.rect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontPickerEntry {
    pub value: String,
    pub label: String,
    pub kind: &'static str,
    pub is_bundled: bool,
    pub is_system: bool,
}

fn kind_matches_bilingual(kind: &str, query_lower: &str) -> bool {
    if kind.to_lowercase().contains(query_lower) {
        return true;
    }
    let ru_tag = match kind {
        "Inherited" => "как в приложении",
        "Bundled" => "встроенный встроенные",
        "Default" => "по умолчанию системный",
        "System" => "системный системные",
        _ => "",
    };
    ru_tag.contains(query_lower)
}

/// Builds the filtered list of font options for `FontPickerModal`.
pub fn build_font_picker_entries(
    target: FontPickerTarget,
    system_fonts: &[String],
    filter: FontFilter,
    query: &str,
) -> Vec<FontPickerEntry> {
    let mut entries = Vec::new();
    if matches!(
        target,
        FontPickerTarget::ChatFont | FontPickerTarget::ChatAppearanceChatFont
    ) {
        entries.push(FontPickerEntry {
            value: CHAT_FONT_INHERIT.to_string(),
            label: "Same as app".to_string(),
            kind: "Inherited",
            is_bundled: true,
            is_system: false,
        });
    }
    entries.push(FontPickerEntry {
        value: "inter".to_string(),
        label: "Inter".to_string(),
        kind: "Bundled",
        is_bundled: true,
        is_system: false,
    });
    entries.push(FontPickerEntry {
        value: "manrope".to_string(),
        label: "Manrope".to_string(),
        kind: "Bundled",
        is_bundled: true,
        is_system: false,
    });
    entries.push(FontPickerEntry {
        value: "system".to_string(),
        label: "System UI".to_string(),
        kind: "Default",
        is_bundled: true,
        is_system: false,
    });
    for family in system_fonts {
        entries.push(FontPickerEntry {
            value: family.clone(),
            label: family.clone(),
            kind: "System",
            is_bundled: false,
            is_system: true,
        });
    }

    let q = query.trim().to_lowercase();
    entries
        .into_iter()
        .filter(|e| {
            let filter_ok = match filter {
                FontFilter::All => true,
                FontFilter::Bundled => e.is_bundled,
                FontFilter::System => e.is_system,
            };
            let query_ok = q.is_empty()
                || e.label.to_lowercase().contains(&q)
                || kind_matches_bilingual(e.kind, &q)
                || (e.value == CHAT_FONT_INHERIT && "как у приложения".contains(&q))
                || (e.value == "system" && "системный".contains(&q));
            filter_ok && query_ok
        })
        .collect()
}

/// Renders the `FontPickerModal` (`ModalKind::FontPicker`, 480px wide).
pub fn render_font_picker_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    active_modal: &mut ModalKind,
    registered_fonts: &RegisteredFonts,
) {
    if !runtime.system_fonts_loaded {
        runtime.refresh_system_fonts();
    }
    let theme = runtime.resolved_theme;
    let (win_w, win_h) = ui.window_size();
    let card_w = 480.0_f32.min((win_w - 32.0).max(280.0));
    let max_h = (win_h * 0.85).clamp(320.0, 580.0);
    let list_h = (max_h - 265.0).clamp(120.0, 264.0);
    let target = settings_ui.font_picker_target;
    let is_chat = target != FontPickerTarget::AppFont;
    let lang = if target == FontPickerTarget::ChatAppearanceChatFont {
        runtime.prefs.app_settings.language
    } else {
        settings_ui
            .draft
            .as_ref()
            .map_or(runtime.prefs.app_settings.language, |d| {
                d.app_settings.language
            })
    };
    let app_font_for_inherit = settings_ui
        .draft
        .as_ref()
        .map(|d| d.app_settings.font_family.clone())
        .unwrap_or_else(|| runtime.prefs.app_settings.font_family.clone());
    let (app_font_display, _) = font_display_label_for(&app_font_for_inherit, false, lang);
    let current_val = match target {
        FontPickerTarget::AppFont => app_font_for_inherit.clone(),
        FontPickerTarget::ChatFont => settings_ui
            .draft
            .as_ref()
            .map(|d| d.app_settings.chat_font_family.clone())
            .unwrap_or_else(|| runtime.prefs.app_settings.chat_font_family.clone()),
        FontPickerTarget::ChatAppearanceChatFont => {
            runtime.prefs.app_settings.chat_font_family.clone()
        }
    };

    let sys_count = runtime.system_fonts.len();
    let entries = build_font_picker_entries(
        target,
        &runtime.system_fonts,
        settings_ui.font_picker_filter,
        &settings_ui.font_picker_search,
    );

    if !entries.is_empty() {
        settings_ui.font_picker_selected_index = settings_ui
            .font_picker_selected_index
            .min(entries.len() - 1);
    } else {
        settings_ui.font_picker_selected_index = 0;
    }

    let mut dismissed = ui.take_key(Key::Escape);
    let mut chosen: Option<String> = None;
    let mut refresh_fonts = false;
    let mut scroll_to_idx: Option<usize> = None;

    if !entries.is_empty() {
        if ui.take_key(Key::Down) {
            let next = (settings_ui.font_picker_selected_index + 1).min(entries.len() - 1);
            settings_ui.font_picker_selected_index = next;
            settings_ui.font_picker_highlighted = Some(entries[next].value.clone());
            scroll_to_idx = Some(next);
        } else if ui.take_key(Key::Up) {
            let next = settings_ui.font_picker_selected_index.saturating_sub(1);
            settings_ui.font_picker_selected_index = next;
            settings_ui.font_picker_highlighted = Some(entries[next].value.clone());
            scroll_to_idx = Some(next);
        } else if ui.take_key(Key::Enter) {
            chosen = Some(
                entries[settings_ui.font_picker_selected_index]
                    .value
                    .clone(),
            );
        }
    }

    let title = if is_chat {
        tr(lang, "Choose Chat Font", "Выбор шрифта чата")
    } else {
        tr(lang, "Choose Application Font", "Выбор шрифта приложения")
    };

    ui.overlay(Place::Fill)
        .fill()
        .bg(theme.semantic.backdrop)
        .center()
        .children(|ui| {
            let (_, card_resp) = ui
                .column()
                .w(card_w)
                .max_h(max_h)
                .bg(theme.dialog)
                .border(1, theme.dialog_border)
                .rounded(14)
                .shadow_lg()
                .overflow_hidden()
                .children_with_response(|ui| {
                    // Header with 30x30 tinted Type icon box + subtitle + Refresh & Close
                    ui.row()
                        .w_fill()
                        .pt(14)
                        .pb(12)
                        .px(16)
                        .gap(10)
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.row().fill().gap(10).items_center().children(|ui| {
                                ui.row()
                                    .size(30, 30)
                                    .rounded(8)
                                    .bg(theme.accent.tint12)
                                    .border(1, theme.accent.primary.alpha(0.3))
                                    .center()
                                    .children(|ui| {
                                        ui_icon(
                                            ui,
                                            &mut runtime.icon_cache,
                                            UiIcon::Type,
                                            15.0,
                                            theme.accent.primary,
                                        );
                                    });
                                ui.column().fill().gap(1).children(|ui| {
                                    ui.text(title)
                                        .text_size(15)
                                        .font_bold()
                                        .text_color(theme.text);
                                    ui.text(tr(
                                        lang,
                                        "Choose a bundled or installed system font.",
                                        "Выберите встроенный или установленный системный шрифт.",
                                    ))
                                    .text_size(11)
                                    .text_color(theme.text2);
                                });
                            });
                            ui.row().gap(4).items_center().children(|ui| {
                                if icon_button(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    UiIcon::Refresh,
                                    28.0,
                                    14.0,
                                    7.0,
                                    false,
                                    false,
                                    Some(tr(
                                        lang,
                                        "Rescan system fonts",
                                        "Обновить список системных шрифтов",
                                    )),
                                )
                                .clicked()
                                {
                                    refresh_fonts = true;
                                }
                                if icon_button(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    UiIcon::Close,
                                    28.0,
                                    16.0,
                                    7.0,
                                    false,
                                    false,
                                    Some(tr(lang, "Close", "Закрыть")),
                                )
                                .clicked()
                                {
                                    dismissed = true;
                                }
                            });
                        });
                    hairline_h(ui, theme.border);

                    // Search + Filter pills + Preview Specimen
                    ui.column().w_fill().px(16).pt(12).pb(10).gap(10).children(|ui| {
                        // Search bar with leading search icon + clear × button
                        let mut search_resp = None;
                        ui.row()
                            .w_fill()
                            .py(7)
                            .px(10)
                            .gap(8)
                            .rounded(8)
                            .bg(theme.surface2)
                            .border(1, theme.border)
                            .focus_within(|s| s.border(1, theme.link))
                            .items_center()
                            .children(|ui| {
                                ui_icon(
                                    ui,
                                    &mut runtime.icon_cache,
                                    UiIcon::Search,
                                    14.0,
                                    theme.text2,
                                );
                                let r = ui
                                    .text_input(&mut settings_ui.font_picker_search)
                                    .placeholder(tr(
                                        lang,
                                        "Search bundled & installed system fonts…",
                                        "Поиск встроенных и системных шрифтов…",
                                    ))
                                    .autofocus()
                                    .unframed()
                                    .w_fill()
                                    .response();
                                search_resp = Some(r);

                                if !settings_ui.font_picker_search.is_empty() {
                                    let (_, clear_r) = ui
                                        .row()
                                        .size(18, 18)
                                        .rounded(9)
                                        .center()
                                        .hover(|s| s.bg(theme.fill_hover))
                                        .children_with_response(|ui| {
                                            ui_icon(
                                                ui,
                                                &mut runtime.icon_cache,
                                                UiIcon::Close,
                                                12.0,
                                                theme.text2,
                                            );
                                        });
                                    if clear_r.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    if clear_r.clicked() {
                                        settings_ui.font_picker_search.clear();
                                        settings_ui.font_picker_selected_index = 0;
                                        settings_ui.font_picker_highlighted =
                                            entries.first().map(|e| e.value.clone());
                                    }
                                }
                            });

                        if let Some(r) = search_resp {
                            if settings_ui.font_picker_focus_search {
                                settings_ui.font_picker_focus_search = false;
                                ui.focus(&r);
                            }
                            if r.changed() {
                                settings_ui.font_picker_selected_index = 0;
                                settings_ui.font_picker_highlighted = None;
                                scroll_to_idx = Some(0);
                            }
                            if r.submitted()
                                && let Some(entry) =
                                    entries.get(settings_ui.font_picker_selected_index)
                            {
                                chosen = Some(entry.value.clone());
                            }
                        }

                        // Filter pills + count
                        let sys_lbl = format!("{} ({sys_count})", tr(lang, "System", "Системные"));
                        ui.row()
                            .w_fill()
                            .justify_between()
                            .items_center()
                            .children(|ui| {
                                if toggle_group(
                                    ui,
                                    &theme,
                                    &mut settings_ui.font_picker_filter,
                                    &[
                                        (FontFilter::All, tr(lang, "All", "Все")),
                                        (FontFilter::Bundled, tr(lang, "Bundled", "Встроенные")),
                                        (FontFilter::System, sys_lbl.as_str()),
                                    ],
                                ) {
                                    settings_ui.font_picker_selected_index = 0;
                                    settings_ui.font_picker_highlighted = None;
                                    scroll_to_idx = Some(0);
                                }
                                ui.text(fonts_count_label(lang, entries.len()))
                                    .text_size(11)
                                    .text_color(theme.text2);
                            });

                        // Live specimen preview
                        if settings_ui.font_picker_highlighted.is_none()
                            && let Some(entry) =
                                entries.get(settings_ui.font_picker_selected_index)
                        {
                            settings_ui.font_picker_highlighted = Some(entry.value.clone());
                        }
                        let preview_name = settings_ui
                            .font_picker_highlighted
                            .as_deref()
                            .or_else(|| {
                                entries
                                    .get(settings_ui.font_picker_selected_index)
                                    .map(|e| e.value.as_str())
                            })
                            .unwrap_or(&current_val);
                        let (spec_lbl, spec_kind) =
                            font_display_label_for(preview_name, is_chat, lang);
                        let specimen_font = if is_chat
                            && (preview_name.trim().is_empty()
                                || preview_name.eq_ignore_ascii_case(CHAT_FONT_INHERIT)
                                || preview_name.eq_ignore_ascii_case("default"))
                        {
                            registered_fonts.resolve_app_font(&app_font_for_inherit)
                        } else {
                            registered_fonts.resolve_preview_font(preview_name)
                        };
                        ui.column()
                            .w_fill()
                            .py(10)
                            .px(12)
                            .gap(6)
                            .rounded(10)
                            .bg(theme.surface)
                            .border(1, theme.border)
                            .children(|ui| {
                                ui.row()
                                    .w_fill()
                                    .justify_between()
                                    .items_center()
                                    .children(|ui| {
                                        ui.text(tr(lang, "PREVIEW", "ПРЕДПРОСМОТР"))
                                            .text_size(10)
                                            .font_bold()
                                            .text_color(theme.text2);
                                        ui.row().gap(6).items_center().children(|ui| {
                                            ui.text(&spec_lbl)
                                                .text_size(11)
                                                .font_semibold()
                                                .text_color(theme.text);
                                            ui.row()
                                                .px(6)
                                                .py(1)
                                                .rounded(999)
                                                .bg(theme.fill)
                                                .border(1, theme.hairline)
                                                .children(|ui| {
                                                    ui.text(spec_kind)
                                                        .text_size(10)
                                                        .font_semibold()
                                                        .text_color(theme.text2);
                                                });
                                        });
                                    });
                                ui.column()
                                    .w_fill()
                                    .py(6)
                                    .px(8)
                                    .gap(3)
                                    .rounded(7)
                                    .bg(theme.bg)
                                    .border(1, theme.divider)
                                    .font(specimen_font)
                                    .children(|ui| {
                                        if is_chat {
                                            ui.flow().w_fill().gap(5).items_center().children(
                                                |ui| {
                                                    ui.text("21:42")
                                                        .text_size(11)
                                                        .text_color(theme.text2);
                                                    ui.row()
                                                        .px(4)
                                                        .py(1)
                                                        .rounded(3)
                                                        .bg(theme.fill_hover)
                                                        .children(|ui| {
                                                            ui.text("MOD")
                                                                .text_size(10)
                                                                .font_bold()
                                                                .text_color(theme.text);
                                                        });
                                                    ui.text("pixelpanda:")
                                                        .text_size(13)
                                                        .font_bold()
                                                        .text_color(Color::hex(0x53FC18));
                                                    ui.text(tr(
                                                        lang,
                                                        "The quick brown fox jumps over 0123456789!",
                                                        "Этот шрифт отлично читается в чате! АаБбВв 0123456789!",
                                                    ))
                                                    .text_size(13)
                                                    .text_color(theme.text);
                                                },
                                            );
                                        } else {
                                            ui.text(tr(
                                                lang,
                                                "TwirChat Desktop — Interface Typography",
                                                "Настройки канала · Основные",
                                            ))
                                            .text_size(14)
                                            .font_bold()
                                            .text_color(theme.text);
                                            ui.text(tr(
                                                lang,
                                                "The quick brown fox jumps over the lazy dog 0123456789.",
                                                "Быстрый переход, вкладки и меню — АаБбВв 0123456789.",
                                            ))
                                            .text_size(12)
                                            .text_color(theme.text2);
                                        }
                                    });
                            });
                    });
                    hairline_h(ui, theme.border);

                    // Virtualized font list
                    ui.column()
                        .w_fill()
                        .px(10)
                        .pt(6)
                        .pb(8)
                        .h(list_h + 14.0)
                        .overflow_hidden()
                        .children(|ui| {
                            if entries.is_empty() {
                                ui.row().fill().center().children(|ui| {
                                    ui.text(tr(
                                        lang,
                                        "No matching fonts",
                                        "Подходящие шрифты не найдены",
                                    ))
                                    .text_size(13)
                                    .text_color(theme.text2);
                                });
                            } else {
                                let list_resp = ui
                                    .list(entries.len())
                                    .estimated_row_height(42)
                                    .scrollbar(Scrollbar::Auto)
                                    .fill()
                                    .show(|ui, idx| {
                                        let entry = &entries[idx];
                                        let selected = entry.value.eq_ignore_ascii_case(&current_val);
                                        let highlighted =
                                            idx == settings_ui.font_picker_selected_index;
                                        let (disp_lbl, disp_kind) =
                                            font_display_label_for(&entry.value, is_chat, lang);
                                        let inherit_detail = (entry.value == CHAT_FONT_INHERIT)
                                            .then(|| match lang {
                                                Language::En => {
                                                    format!("Currently: {app_font_display}")
                                                }
                                                Language::Ru => {
                                                    format!("Сейчас: {app_font_display}")
                                                }
                                            });
                                        let row_bg = if highlighted {
                                            theme.accent.tint15
                                        } else if selected {
                                            theme.fill
                                        } else {
                                            Color::hex(0x000000).alpha(0.0)
                                        };

                                        let (_, row_r) = ui
                                            .row()
                                            .w_fill()
                                            .px(10)
                                            .py(7)
                                            .gap(10)
                                            .rounded(8)
                                            .bg(row_bg)
                                            .hover(|s| s.bg(theme.accent.tint15))
                                            .justify_between()
                                            .items_center()
                                            .children_with_response(|ui| {
                                                ui.column().fill().gap(1).children(|ui| {
                                                    ui.text(&disp_lbl)
                                                        .text_size(14)
                                                        .font_weight(if selected {
                                                            cpui::FontWeight::SEMIBOLD
                                                        } else {
                                                            cpui::FontWeight::NORMAL
                                                        })
                                                        .text_color(if selected {
                                                            theme.accent.primary
                                                        } else {
                                                            theme.text
                                                        })
                                                        .truncate();
                                                    if let Some(detail) = &inherit_detail {
                                                        ui.text(detail)
                                                            .text_size(11)
                                                            .text_color(theme.text2)
                                                            .truncate();
                                                    }
                                                });
                                                ui.row().gap(6).items_center().children(|ui| {
                                                    ui.row()
                                                        .px(6)
                                                        .py(2)
                                                        .rounded(999)
                                                        .bg(if selected || entry.is_bundled {
                                                            theme.accent.tint12
                                                        } else {
                                                            theme.fill
                                                        })
                                                        .border(
                                                            1,
                                                            if selected || entry.is_bundled {
                                                                theme.accent.primary.alpha(0.3)
                                                            } else {
                                                                theme.hairline
                                                            },
                                                        )
                                                        .children(|ui| {
                                                            ui.text(disp_kind)
                                                                .text_size(10)
                                                                .font_semibold()
                                                                .text_color(
                                                                    if selected || entry.is_bundled {
                                                                        theme.accent.primary
                                                                    } else {
                                                                        theme.text2
                                                                    },
                                                                );
                                                        });
                                                    ui.row().size(14, 14).center().children(|ui| {
                                                        if selected {
                                                            ui_icon(
                                                                ui,
                                                                &mut runtime.icon_cache,
                                                                UiIcon::Check,
                                                                14.0,
                                                                theme.accent.primary,
                                                            );
                                                        }
                                                    });
                                                });
                                            });
                                        if row_r.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                            settings_ui.font_picker_selected_index = idx;
                                            settings_ui.font_picker_highlighted =
                                                Some(entry.value.clone());
                                        }
                                        if row_r.clicked() {
                                            chosen = Some(entry.value.clone());
                                        }
                                    });
                                if let Some(target_row) = scroll_to_idx {
                                    ui.scroll_to_row(&list_resp, target_row);
                                }
                            }
                        });
                });

            if clicked_outside_rects(ui, &[card_resp.rect()]) {
                dismissed = true;
            }
        });

    if refresh_fonts {
        runtime.refresh_system_fonts();
    }
    if let Some(val) = chosen {
        match target {
            FontPickerTarget::AppFont => {
                if let Some(d) = settings_ui.draft.as_mut() {
                    d.app_settings.font_family = val;
                }
            }
            FontPickerTarget::ChatFont => {
                if let Some(d) = settings_ui.draft.as_mut() {
                    d.app_settings.chat_font_family = val;
                }
            }
            FontPickerTarget::ChatAppearanceChatFont => {
                runtime.prefs.app_settings.chat_font_family = val.clone();
                runtime.save_app_settings();
                if let Some(d) = settings_ui.draft.as_mut() {
                    d.app_settings.chat_font_family = val;
                }
            }
        }
        *active_modal = if settings_ui.font_picker_return_to_appearance {
            ModalKind::ChatAppearance
        } else {
            ModalKind::None
        };
    } else if dismissed {
        *active_modal = if settings_ui.font_picker_return_to_appearance {
            ModalKind::ChatAppearance
        } else {
            ModalKind::None
        };
    }
}
