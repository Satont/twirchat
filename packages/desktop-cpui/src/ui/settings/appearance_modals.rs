use cpui::{Color, CursorIcon, Scrollbar, Ui};

use crate::assets::UiIcon;
use crate::model::{
    CHAT_FONT_INHERIT, ChatHeaderAction, ChatTheme, FeedSourceIndicator, MentionAvatarStyle,
    Platform, UsernameDisplayMode,
};
use crate::runtime::AppRuntime;
use crate::ui::settings::general_import::font_display_label;
use crate::ui::settings::{FontFilter, FontPickerTarget, SettingsUiState};
use crate::ui::state::ModalKind;
use crate::ui::widgets::{
    ActionButtonVariant, action_button, form_input, hairline_h, icon_button,
    modal_backdrop_and_card, platform_icon, slider_bar, switch_toggle, toggle_group, ui_icon,
};

const CHAT_FONT_SIZE_MIN: f32 = 10.0;
const CHAT_FONT_SIZE_MAX: f32 = 24.0;

fn header_action_label(action: ChatHeaderAction) -> &'static str {
    match action {
        ChatHeaderAction::History => "History",
        ChatHeaderAction::Activities => "Activities",
        ChatHeaderAction::Whispers => "Whispers",
        ChatHeaderAction::Filters => "Filters",
        ChatHeaderAction::Moderation => "Moderation",
        ChatHeaderAction::Search => "Search",
        ChatHeaderAction::Chatters => "Chatters",
        ChatHeaderAction::Settings => "Appearance",
    }
}

/// Renders the live-saving `ChatAppearanceDialog` (`ModalKind::ChatAppearance`, 780px wide).
pub fn render_chat_appearance_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    active_modal: &mut ModalKind,
) {
    let theme = runtime.resolved_theme;
    let (win_w, _) = ui.window_size();
    let narrow = win_w < 820.0;

    let mut dirty = false;
    let mut open_font_picker = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        780.0,
        "Chat Appearance",
        &mut runtime.icon_cache,
        |ui, icon_cache| {
            let app = &mut runtime.prefs.app_settings;

            ui.scroll()
                .w_fill()
                .max_h(640)
                .scrollbar(Scrollbar::Hover)
                .children(|ui| {
                    ui.column().w_fill().p(20).gap(16).children(|ui| {
                        // Top interactive live chat preview card
                        render_live_chat_preview(ui, icon_cache, &theme, app, narrow);

                        // 2-column body below preview (stacks on narrow)
                        let render_left = |ui: &mut Ui<'_>, app: &mut crate::model::AppSettings, dirty: &mut bool| {
                            ui.column().fill().gap(12).children(|ui| {
                                // Font size slider
                                ui.column()
                                    .w_fill()
                                    .p(12)
                                    .gap(8)
                                    .rounded(10)
                                    .bg(theme.surface)
                                    .border(1, theme.border)
                                    .children(|ui| {
                                        ui.row()
                                            .w_fill()
                                            .justify_between()
                                            .items_center()
                                            .children(|ui| {
                                                ui.text("Chat font size")
                                                    .text_size(13)
                                                    .font_semibold()
                                                    .text_color(theme.text);
                                                ui.text(format!("{}px", app.font_size))
                                                    .text_size(12)
                                                    .font_bold()
                                                    .text_color(theme.accent.primary);
                                            });
                                        let mut fs = f32::from(app.font_size);
                                        if slider_bar(
                                            ui,
                                            &theme,
                                            &mut fs,
                                            CHAT_FONT_SIZE_MIN,
                                            CHAT_FONT_SIZE_MAX,
                                            260.0,
                                        ) {
                                            app.font_size = fs.round() as u16;
                                            *dirty = true;
                                        }
                                        ui.text("Tip: Ctrl + Mouse Wheel over chat also resizes text.")
                                            .text_size(11)
                                            .text_color(theme.text2);
                                    });

                                // 10 Display Switches
                                ui.column()
                                    .w_fill()
                                    .p(12)
                                    .gap(6)
                                    .rounded(10)
                                    .bg(theme.surface)
                                    .border(1, theme.border)
                                    .children(|ui| {
                                        ui.text("Display options")
                                            .text_size(13)
                                            .font_semibold()
                                            .text_color(theme.text);
                                        for (label, hint, flag) in [
                                            ("Platform color stripe", None, &mut app.show_platform_color_stripe),
                                            ("Platform icon", None, &mut app.show_platform_icon),
                                            ("User avatars", None, &mut app.show_avatars),
                                            ("Mentioned user avatar", None, &mut app.show_mention_avatar),
                                            ("User badges", None, &mut app.show_badges),
                                            ("Timestamps", None, &mut app.show_timestamp),
                                            ("Channel label (multi-channel)", None, &mut app.show_channel_label),
                                            ("Message divider borders", None, &mut app.show_message_borders),
                                            ("Emote session cache", None, &mut app.emote_session_cache),
                                            (
                                                "Chat image previews",
                                                Some("Loads external image URLs posted in chat"),
                                                &mut app.show_chat_image_previews,
                                            ),
                                        ] {
                                            ui.row()
                                                .w_fill()
                                                .py(3)
                                                .justify_between()
                                                .items_center()
                                                .children(|ui| {
                                                    ui.column().fill().gap(1).children(|ui| {
                                                        ui.text(label)
                                                            .text_size(12)
                                                            .text_color(theme.text);
                                                        if let Some(h) = hint {
                                                            ui.text(h)
                                                                .text_size(10)
                                                                .text_color(theme.text2);
                                                        }
                                                    });
                                                    if switch_toggle(ui, &theme, flag, true) {
                                                        *dirty = true;
                                                    }
                                                });
                                        }
                                        // Keep show_mention_avatar synced with mention_avatar_style
                                        if !app.show_mention_avatar
                                            && app.mention_avatar_style != MentionAvatarStyle::Off
                                        {
                                            app.mention_avatar_style = MentionAvatarStyle::Off;
                                        } else if app.show_mention_avatar
                                            && app.mention_avatar_style == MentionAvatarStyle::Off
                                        {
                                            app.mention_avatar_style = MentionAvatarStyle::Pill;
                                        }
                                    });

                                // Feed source indicator
                                ui.column()
                                    .w_fill()
                                    .p(12)
                                    .gap(8)
                                    .rounded(10)
                                    .bg(theme.surface)
                                    .border(1, theme.border)
                                    .children(|ui| {
                                        ui.text("Feed source indicator")
                                            .text_size(13)
                                            .font_semibold()
                                            .text_color(theme.text);
                                        if toggle_group(
                                            ui,
                                            &theme,
                                            &mut app.feed_source_indicator,
                                            &[
                                                (FeedSourceIndicator::Channel, "Channel"),
                                                (FeedSourceIndicator::Platform, "Platform"),
                                                (FeedSourceIndicator::Hidden, "Hidden"),
                                            ],
                                        ) {
                                            *dirty = true;
                                        }
                                    });

                                // Mention avatar style pills
                                ui.column()
                                    .w_fill()
                                    .p(12)
                                    .gap(8)
                                    .rounded(10)
                                    .bg(theme.surface)
                                    .border(1, theme.border)
                                    .children(|ui| {
                                        ui.text("Mentioned user avatar style")
                                            .text_size(13)
                                            .font_semibold()
                                            .text_color(theme.text);
                                        if toggle_group(
                                            ui,
                                            &theme,
                                            &mut app.mention_avatar_style,
                                            &[
                                                (MentionAvatarStyle::Pill, "Pill"),
                                                (MentionAvatarStyle::Inline, "Inline"),
                                                (MentionAvatarStyle::Chip, "Chip"),
                                                (MentionAvatarStyle::Off, "Off"),
                                            ],
                                        ) {
                                            app.show_mention_avatar = app.mention_avatar_style
                                                != MentionAvatarStyle::Off;
                                            *dirty = true;
                                        }
                                    });
                            });
                        };

                        let render_right = |ui: &mut Ui<'_>,
                                            icon_cache: &mut crate::assets::IconCache,
                                            app: &mut crate::model::AppSettings,
                                            dirty: &mut bool,
                                            open_fp: &mut bool| {
                            ui.column().fill().gap(12).children(|ui| {
                                // Chat font picker trigger
                                let (font_lbl, font_kind) =
                                    font_display_label(&app.chat_font_family, true);
                                ui.column()
                                    .w_fill()
                                    .p(12)
                                    .gap(8)
                                    .rounded(10)
                                    .bg(theme.surface)
                                    .border(1, theme.border)
                                    .children(|ui| {
                                        ui.row()
                                            .w_fill()
                                            .justify_between()
                                            .items_center()
                                            .children(|ui| {
                                                ui.text("Chat font")
                                                    .text_size(13)
                                                    .font_semibold()
                                                    .text_color(theme.text);
                                                if !app
                                                    .chat_font_family
                                                    .eq_ignore_ascii_case(CHAT_FONT_INHERIT)
                                                    && action_button(
                                                        ui,
                                                        &theme,
                                                        "Reset to app font",
                                                        ActionButtonVariant::Ghost,
                                                        false,
                                                    )
                                                    .clicked()
                                                {
                                                    app.chat_font_family =
                                                        CHAT_FONT_INHERIT.to_string();
                                                    *dirty = true;
                                                }
                                            });
                                        let (_, pick_r) = ui
                                            .row()
                                            .w_fill()
                                            .px(10)
                                            .py(7)
                                            .gap(8)
                                            .rounded(7)
                                            .bg(theme.surface2)
                                            .border(1, theme.border)
                                            .hover(|s| s.border(1, theme.accent.primary))
                                            .justify_between()
                                            .items_center()
                                            .children_with_response(|ui| {
                                                ui.row().gap(8).items_center().children(|ui| {
                                                    ui_icon(
                                                        ui,
                                                        icon_cache,
                                                        UiIcon::Type,
                                                        14.0,
                                                        theme.text2,
                                                    );
                                                    ui.text(&font_lbl)
                                                        .text_size(12)
                                                        .font_medium()
                                                        .text_color(theme.text);
                                                });
                                                ui.row()
                                                    .px(6)
                                                    .py(1)
                                                    .rounded(4)
                                                    .bg(theme.fill)
                                                    .children(|ui| {
                                                        ui.text(font_kind)
                                                            .text_size(10)
                                                            .text_color(theme.text2);
                                                    });
                                            });
                                        if pick_r.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if pick_r.clicked() {
                                            *open_fp = true;
                                        }
                                    });

                                // 8 Pinnable Chat Header Actions chips
                                ui.column()
                                    .w_fill()
                                    .p(12)
                                    .gap(8)
                                    .rounded(10)
                                    .bg(theme.surface)
                                    .border(1, theme.border)
                                    .children(|ui| {
                                        ui.text("Pinned pane header buttons")
                                            .text_size(13)
                                            .font_semibold()
                                            .text_color(theme.text);
                                        ui.text("Pinned buttons appear directly in the pane header toolbar; others stay in the menu.")
                                            .text_size(11)
                                            .text_color(theme.text2);
                                        ui.flow().w_fill().gap(6).children(|ui| {
                                            for action in ChatHeaderAction::ALL {
                                                let pinned =
                                                    app.chat_header_actions.contains(&action);
                                                let (_, chip_r) = ui
                                                    .row()
                                                    .px(9)
                                                    .py(5)
                                                    .gap(5)
                                                    .rounded(999)
                                                    .bg(if pinned {
                                                        theme.accent.tint20
                                                    } else {
                                                        theme.surface2
                                                    })
                                                    .border(
                                                        1,
                                                        if pinned {
                                                            theme.accent.primary
                                                        } else {
                                                            theme.border
                                                        },
                                                    )
                                                    .items_center()
                                                    .children_with_response(|ui| {
                                                        ui.text(header_action_label(action))
                                                            .text_size(11)
                                                            .font_medium()
                                                            .text_color(if pinned {
                                                                theme.link
                                                            } else {
                                                                theme.text2
                                                            });
                                                    });
                                                if chip_r.hovered() {
                                                    ui.set_cursor(CursorIcon::Pointer);
                                                }
                                                if chip_r.clicked() {
                                                    if let Some(pos) = app
                                                        .chat_header_actions
                                                        .iter()
                                                        .position(|&a| a == action)
                                                    {
                                                        app.chat_header_actions.remove(pos);
                                                    } else {
                                                        app.chat_header_actions.push(action);
                                                    }
                                                    *dirty = true;
                                                }
                                            }
                                        });
                                    });

                                // Username display mode (3 rows with CJK example)
                                ui.column()
                                    .w_fill()
                                    .p(12)
                                    .gap(6)
                                    .rounded(10)
                                    .bg(theme.surface)
                                    .border(1, theme.border)
                                    .children(|ui| {
                                        ui.text("Username display")
                                            .text_size(13)
                                            .font_semibold()
                                            .text_color(theme.text);
                                        for (mode, example) in [
                                            (
                                                UsernameDisplayMode::LocalizedAndUsername,
                                                "日本語 (login)",
                                            ),
                                            (UsernameDisplayMode::Localized, "日本語"),
                                            (UsernameDisplayMode::Username, "login"),
                                        ] {
                                            let active = app.username_display_mode == mode;
                                            let (_, r) = ui
                                                .row()
                                                .w_fill()
                                                .px(10)
                                                .py(7)
                                                .rounded(7)
                                                .bg(if active {
                                                    theme.accent.tint15
                                                } else {
                                                    theme.surface2
                                                })
                                                .border(
                                                    1,
                                                    if active {
                                                        theme.accent.primary
                                                    } else {
                                                        theme.border
                                                    },
                                                )
                                                .justify_between()
                                                .items_center()
                                                .children_with_response(|ui| {
                                                    ui.text(example)
                                                        .text_size(12)
                                                        .font_medium()
                                                        .text_color(theme.text);
                                                    if active {
                                                        ui_icon(
                                                            ui,
                                                            icon_cache,
                                                            UiIcon::Check,
                                                            13.0,
                                                            theme.accent.primary,
                                                        );
                                                    }
                                                });
                                            if r.hovered() {
                                                ui.set_cursor(CursorIcon::Pointer);
                                            }
                                            if r.clicked() && !active {
                                                app.username_display_mode = mode;
                                                *dirty = true;
                                            }
                                        }
                                    });

                                // Modern vs Compact visual layout cards
                                ui.column()
                                    .w_fill()
                                    .p(12)
                                    .gap(8)
                                    .rounded(10)
                                    .bg(theme.surface)
                                    .border(1, theme.border)
                                    .children(|ui| {
                                        ui.text("Chat layout")
                                            .text_size(13)
                                            .font_semibold()
                                            .text_color(theme.text);
                                        ui.row().w_fill().gap(8).children(|ui| {
                                            for (mode, title, desc) in [
                                                (
                                                    ChatTheme::Modern,
                                                    "Modern",
                                                    "Roomy padding, airy avatars & clear visual hierarchy",
                                                ),
                                                (
                                                    ChatTheme::Compact,
                                                    "Compact",
                                                    "High-density Chatterino-style rows for fast chat",
                                                ),
                                            ] {
                                                let active = app.chat_theme == mode;
                                                let (_, card_r) = ui
                                                    .column()
                                                    .fill()
                                                    .p(10)
                                                    .gap(6)
                                                    .rounded(8)
                                                    .bg(if active {
                                                        theme.accent.tint15
                                                    } else {
                                                        theme.surface2
                                                    })
                                                    .border(
                                                        1,
                                                        if active {
                                                            theme.accent.primary
                                                        } else {
                                                            theme.border
                                                        },
                                                    )
                                                    .children_with_response(|ui| {
                                                        ui.row()
                                                            .w_fill()
                                                            .justify_between()
                                                            .items_center()
                                                            .children(|ui| {
                                                                ui.text(title)
                                                                    .text_size(13)
                                                                    .font_bold()
                                                                    .text_color(theme.text);
                                                                if active {
                                                                    ui_icon(
                                                                        ui,
                                                                        icon_cache,
                                                                        UiIcon::Check,
                                                                        13.0,
                                                                        theme.accent.primary,
                                                                    );
                                                                }
                                                            });
                                                        // Mini visual lines
                                                        let row_h = if mode == ChatTheme::Modern {
                                                            8
                                                        } else {
                                                            5
                                                        };
                                                        for w_pct in [0.95, 0.78, 0.88] {
                                                            ui.row()
                                                                .w_fill()
                                                                .h(row_h)
                                                                .rounded(3)
                                                                .bg(theme.fill)
                                                                .children(|ui| {
                                                                    ui.row()
                                                                        .w((110.0 * w_pct) as i32)
                                                                        .h(row_h)
                                                                        .rounded(3)
                                                                        .bg(theme.accent.tint25);
                                                                });
                                                        }
                                                        ui.text(desc)
                                                            .text_size(10)
                                                            .text_color(theme.text2);
                                                    });
                                                if card_r.hovered() {
                                                    ui.set_cursor(CursorIcon::Pointer);
                                                }
                                                if card_r.clicked() && !active {
                                                    app.chat_theme = mode;
                                                    *dirty = true;
                                                }
                                            }
                                        });
                                    });
                            });
                        };

                        if narrow {
                            ui.column().w_fill().gap(12).children(|ui| {
                                render_left(ui, app, &mut dirty);
                                render_right(ui, icon_cache, app, &mut dirty, &mut open_font_picker);
                            });
                        } else {
                            ui.row().w_fill().gap(14).items_start().children(|ui| {
                                render_left(ui, app, &mut dirty);
                                render_right(ui, icon_cache, app, &mut dirty, &mut open_font_picker);
                            });
                        }
                    });
                });
        },
    );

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

fn render_live_chat_preview(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &crate::theme::ResolvedTheme,
    app: &crate::model::AppSettings,
    narrow: bool,
) {
    let fs = f32::from(app.font_size);
    let compact = app.chat_theme == ChatTheme::Compact;
    let pad_y = if compact { 3.0 } else { 7.0 };

    ui.column()
        .w_fill()
        .rounded(10)
        .bg(theme.bg)
        .border(1, theme.border)
        .children(|ui| {
            ui.row()
                .w_fill()
                .px(12)
                .py(7)
                .bg(theme.surface)
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        ui.row().size(7, 7).rounded_full().bg(Color::hex(0x22C55E));
                        ui.text("Live preview")
                            .text_size(11)
                            .font_semibold()
                            .text_color(theme.text2);
                    });
                    ui.text(format!(
                        "{} · {}px",
                        if compact { "Compact" } else { "Modern" },
                        app.font_size
                    ))
                    .text_size(11)
                    .text_color(theme.text2);
                });
            hairline_h(ui, theme.border);

            let sample_rows = [
                (
                    Platform::Twitch,
                    "21:42:10",
                    "pixelpanda",
                    "pixelpanda",
                    Color::hex(0x9146FF),
                    "This live chat preview updates immediately!",
                    false,
                ),
                (
                    Platform::Kick,
                    "21:42:14",
                    "日本語",
                    "jp_viewer",
                    Color::hex(0x53FC18),
                    "@pixelpanda clean native CPUI rendering!",
                    true,
                ),
                (
                    Platform::YouTube,
                    "21:42:19",
                    "StreamMod",
                    "streammod",
                    Color::hex(0xFF5555),
                    "Check out Modern vs Compact spacing below.",
                    false,
                ),
            ];

            ui.column()
                .w_fill()
                .py(4)
                .max_h(if narrow { 170 } else { 210 })
                .children(|ui| {
                    for (idx, (plat, ts, disp, login, col, body, is_mention)) in
                        sample_rows.iter().enumerate()
                    {
                        if idx > 0 && app.show_message_borders {
                            hairline_h(ui, theme.divider);
                        }
                        let row_bg = if *is_mention {
                            theme.accent.tint10
                        } else {
                            Color::hex(0x000000).alpha(0.0)
                        };
                        ui.row().w_fill().bg(row_bg).items_stretch().children(|ui| {
                            if app.show_platform_color_stripe {
                                ui.column()
                                    .w(3)
                                    .bg(theme.platform_colors.for_platform(*plat));
                            }
                            ui.flow()
                                .fill()
                                .px(10)
                                .py(pad_y)
                                .gap_x(5)
                                .gap_y(2)
                                .items_center()
                                .children(|ui| {
                                    if app.show_timestamp {
                                        ui.text(*ts)
                                            .text_size((fs - 2.0).max(9.0))
                                            .text_color(theme.text2);
                                    }
                                    if app.show_platform_icon {
                                        platform_icon(ui, icon_cache, theme, *plat, 13.0);
                                    }
                                    if app.show_channel_label
                                        && app.feed_source_indicator != FeedSourceIndicator::Hidden
                                    {
                                        ui.text(match app.feed_source_indicator {
                                            FeedSourceIndicator::Channel => "#main",
                                            FeedSourceIndicator::Platform => plat.display_name(),
                                            FeedSourceIndicator::Hidden => "",
                                        })
                                        .text_size((fs - 2.0).max(9.0))
                                        .text_color(theme.text2);
                                    }
                                    if app.show_avatars {
                                        ui.row()
                                            .size(16, 16)
                                            .rounded_full()
                                            .bg(*col)
                                            .center()
                                            .children(|ui| {
                                                ui.text(&disp[..1])
                                                    .text_size(8)
                                                    .font_bold()
                                                    .text_color(Color::hex(0xFFFFFF));
                                            });
                                    }
                                    if app.show_badges {
                                        ui.row()
                                            .px(4)
                                            .py(1)
                                            .rounded(3)
                                            .bg(Color::hex(0x22C55E))
                                            .children(|ui| {
                                                ui.text("MOD")
                                                    .text_size(8)
                                                    .font_bold()
                                                    .text_color(Color::hex(0x000000));
                                            });
                                    }
                                    let author_str = if *disp == *login {
                                        format!("{disp}:")
                                    } else {
                                        match app.username_display_mode {
                                            UsernameDisplayMode::LocalizedAndUsername => {
                                                format!("{disp} ({login}):")
                                            }
                                            UsernameDisplayMode::Localized => format!("{disp}:"),
                                            UsernameDisplayMode::Username => format!("{login}:"),
                                        }
                                    };
                                    ui.text(author_str)
                                        .text_size(fs)
                                        .font_semibold()
                                        .text_color(*col);
                                    ui.text(*body).text_size(fs).text_color(theme.text);
                                });
                        });
                    }
                });
        });
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontPickerEntry {
    pub value: String,
    pub label: String,
    pub kind: &'static str,
    pub is_bundled: bool,
    pub is_system: bool,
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
                || e.kind.to_lowercase().contains(&q);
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
) {
    if !runtime.system_fonts_loaded {
        runtime.refresh_system_fonts();
    }
    let theme = runtime.resolved_theme;
    let target = settings_ui.font_picker_target;
    let is_chat = target != FontPickerTarget::AppFont;
    let current_val = match target {
        FontPickerTarget::AppFont => settings_ui
            .draft
            .as_ref()
            .map(|d| d.app_settings.font_family.clone())
            .unwrap_or_else(|| runtime.prefs.app_settings.font_family.clone()),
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

    let mut chosen: Option<String> = None;
    let mut refresh_fonts = false;

    let title = if is_chat {
        "Choose Chat Font"
    } else {
        "Choose Application Font"
    };

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        480.0,
        title,
        &mut runtime.icon_cache,
        |ui, icon_cache| {
            ui.column().w_fill().p(14).gap(10).children(|ui| {
                // Search + Refresh row
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.row().fill().children(|ui| {
                        form_input(
                            ui,
                            &theme,
                            &mut settings_ui.font_picker_search,
                            "Search bundled & installed system fonts...",
                        );
                    });
                    if icon_button(
                        ui,
                        icon_cache,
                        &theme,
                        UiIcon::Refresh,
                        28.0,
                        14.0,
                        6.0,
                        false,
                        false,
                        Some("Rescan system fonts"),
                    )
                    .clicked()
                    {
                        refresh_fonts = true;
                    }
                });

                // Filter pills: All / Bundled / System (N)
                let sys_lbl = format!("System ({sys_count})");
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        toggle_group(
                            ui,
                            &theme,
                            &mut settings_ui.font_picker_filter,
                            &[
                                (FontFilter::All, "All"),
                                (FontFilter::Bundled, "Bundled"),
                                (FontFilter::System, sys_lbl.as_str()),
                            ],
                        );
                        ui.text(format!("{} fonts", entries.len()))
                            .text_size(11)
                            .text_color(theme.text2);
                    });

                // Live specimen preview
                let preview_name = settings_ui
                    .font_picker_highlighted
                    .as_deref()
                    .unwrap_or(&current_val);
                let (spec_lbl, _) = font_display_label(preview_name, is_chat);
                ui.column()
                    .w_fill()
                    .p(10)
                    .gap(4)
                    .rounded(8)
                    .bg(theme.bg)
                    .border(1, theme.border)
                    .children(|ui| {
                        ui.text(format!("Specimen · {spec_lbl}"))
                            .text_size(10)
                            .font_bold()
                            .text_color(theme.accent.primary);
                        if is_chat {
                            ui.flow().w_fill().gap(5).items_center().children(|ui| {
                                ui.text("21:42").text_size(11).text_color(theme.text2);
                                ui.text("[MOD]")
                                    .text_size(10)
                                    .font_bold()
                                    .text_color(Color::hex(0x22C55E));
                                ui.text("pixelpanda:")
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(theme.accent.primary);
                                ui.text("The quick brown fox jumps over 0123456789!")
                                    .text_size(13)
                                    .text_color(theme.text);
                            });
                        } else {
                            ui.text("TwirChat Desktop — Interface Typography")
                                .text_size(14)
                                .font_semibold()
                                .text_color(theme.text);
                            ui.text("The quick brown fox jumps over the lazy dog 0123456789.")
                                .text_size(12)
                                .text_color(theme.text2);
                        }
                    });

                // Virtualized / scrollable font list
                ui.column()
                    .w_fill()
                    .h(280)
                    .overflow_hidden()
                    .children(|ui| {
                        ui.list(entries.len())
                            .estimated_row_height(38)
                            .scrollbar(Scrollbar::Hover)
                            .fill()
                            .show(|ui, idx| {
                                let entry = &entries[idx];
                                let selected = entry.value.eq_ignore_ascii_case(&current_val);
                                let (_, row_r) = ui
                                    .row()
                                    .w_fill()
                                    .px(10)
                                    .py(8)
                                    .rounded(6)
                                    .bg(if selected {
                                        theme.accent.tint15
                                    } else {
                                        Color::hex(0x000000).alpha(0.0)
                                    })
                                    .hover(|s| s.bg(theme.fill_hover))
                                    .justify_between()
                                    .items_center()
                                    .children_with_response(|ui| {
                                        ui.row().gap(8).items_center().fill().children(|ui| {
                                            ui.text(&entry.label)
                                                .text_size(13)
                                                .font_medium()
                                                .text_color(theme.text)
                                                .truncate();
                                            ui.row()
                                                .px(6)
                                                .py(1)
                                                .rounded(4)
                                                .bg(theme.fill)
                                                .children(|ui| {
                                                    ui.text(entry.kind)
                                                        .text_size(10)
                                                        .text_color(theme.text2);
                                                });
                                        });
                                        if selected {
                                            ui_icon(
                                                ui,
                                                icon_cache,
                                                UiIcon::Check,
                                                14.0,
                                                theme.accent.primary,
                                            );
                                        }
                                    });
                                if row_r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                    settings_ui.font_picker_highlighted = Some(entry.value.clone());
                                }
                                if row_r.clicked() {
                                    chosen = Some(entry.value.clone());
                                }
                            });
                    });
            });
        },
    );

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
