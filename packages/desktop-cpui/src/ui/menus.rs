use cpui::{Key, Place, Scrollbar, Ui};

use crate::assets::UiIcon;
use crate::i18n::tr;
use crate::integrations::channel_stream_url;
use crate::model::ModerationAction;
use crate::runtime::AppRuntime;
use crate::ui::drawers_modals::{
    render_add_channel_modal, render_chat_history_panel, render_chatters_dialog,
    render_diagnostics_modal, render_feed_sources_modal, render_search_all_chats_dialog,
    render_tab_selector_modal, render_twitch_activities_panel, render_whisper_conversations_dialog,
};
use crate::ui::state::{ModalKind, ReplyTarget, UiState};
use crate::ui::user_card::render_user_card_dialog;
use crate::ui::widgets::{
    ActionButtonVariant, action_button, clicked_outside_rects, color_picker_widget, form_input,
    format_reply_preview_snippet, hairline_h, menu_item_row, modal_backdrop_and_card,
};

const TAB_COLOR_PRESETS: &[&str] = &[
    "#9146ff", "#53fc18", "#ff0000", "#0077ff", "#a78bfa", "#f59e0b", "#ec4899", "#06b6d4",
    "#22c55e", "#ef4444",
];

/// Renders the full 17-item `MessageActionsMenu` when a user right-clicks a message or clicks its
/// `moreVertical` hover action.
pub fn render_message_actions_menu(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
) {
    let Some(target) = ui_state.message_menu.clone() else {
        return;
    };
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let mut close = ui.key_pressed(Key::Escape);
    let mut chosen: Option<MsgMenuChoice> = None;

    let (_, menu_resp) = ui
        .overlay(Place::At(target.anchor_x, target.anchor_y))
        .w(220)
        .max_h(430)
        .p(4)
        .bg(theme.popover)
        .border(1, theme.border)
        .rounded(8)
        .shadow_md()
        .overflow_hidden()
        .children_with_response(|ui| {
            ui.scroll()
                .w_fill()
                .max_h(420)
                .scrollbar(Scrollbar::Hover)
                .children(|ui| {
                    let items: &[(Option<UiIcon>, &str, bool, MsgMenuChoice)] = &[
                        (
                            Some(UiIcon::Reply),
                            tr(lang, "Reply", "Ответить"),
                            false,
                            MsgMenuChoice::Reply,
                        ),
                        (
                            Some(UiIcon::Copy),
                            tr(lang, "Copy message", "Скопировать сообщение"),
                            false,
                            MsgMenuChoice::CopyMessage,
                        ),
                        (
                            Some(UiIcon::Copy),
                            tr(lang, "Copy message ID", "Скопировать ID сообщения"),
                            false,
                            MsgMenuChoice::CopyId,
                        ),
                        (
                            Some(UiIcon::Copy),
                            tr(lang, "Copy username", "Скопировать имя пользователя"),
                            false,
                            MsgMenuChoice::CopyUsername,
                        ),
                        (
                            Some(UiIcon::Users),
                            tr(lang, "Open user card", "Открыть карточку пользователя"),
                            false,
                            MsgMenuChoice::OpenUserCard,
                        ),
                        (
                            Some(UiIcon::Globe),
                            tr(lang, "Translate message", "Перевести сообщение"),
                            false,
                            MsgMenuChoice::Translate,
                        ),
                        (
                            Some(UiIcon::Chat),
                            tr(lang, "Mention user", "Упомянуть пользователя"),
                            false,
                            MsgMenuChoice::MentionUser,
                        ),
                        (
                            Some(UiIcon::Plus),
                            tr(lang, "Open channel tab", "Открыть вкладку канала"),
                            false,
                            MsgMenuChoice::GoToChannel,
                        ),
                        (
                            Some(UiIcon::ExternalLink),
                            tr(lang, "Open stream in browser", "Открыть стрим в браузере"),
                            false,
                            MsgMenuChoice::OpenStream,
                        ),
                        (
                            Some(UiIcon::Trash),
                            tr(lang, "Delete message", "Удалить сообщение"),
                            true,
                            MsgMenuChoice::DeleteMessage,
                        ),
                        (
                            Some(UiIcon::Clock),
                            tr(lang, "Timeout 1m", "Тайм-аут 1 мин"),
                            false,
                            MsgMenuChoice::Timeout(60),
                        ),
                        (
                            Some(UiIcon::Clock),
                            tr(lang, "Timeout 5m", "Тайм-аут 5 мин"),
                            false,
                            MsgMenuChoice::Timeout(300),
                        ),
                        (
                            Some(UiIcon::Clock),
                            tr(lang, "Timeout 10m", "Тайм-аут 10 мин"),
                            false,
                            MsgMenuChoice::Timeout(600),
                        ),
                        (
                            Some(UiIcon::Clock),
                            tr(lang, "Timeout 1h", "Тайм-аут 1 ч"),
                            false,
                            MsgMenuChoice::Timeout(3600),
                        ),
                        (
                            Some(UiIcon::Ban),
                            tr(lang, "Ban user", "Забанить пользователя"),
                            true,
                            MsgMenuChoice::Ban,
                        ),
                        (
                            Some(UiIcon::Eye),
                            tr(lang, "Ignore user", "Игнорировать пользователя"),
                            true,
                            MsgMenuChoice::IgnoreUser,
                        ),
                        (
                            Some(UiIcon::Star),
                            tr(lang, "Highlight user", "Подсветить пользователя"),
                            false,
                            MsgMenuChoice::HighlightUser,
                        ),
                    ];
                    for (idx, (icon, label, danger, choice)) in items.iter().enumerate() {
                        if idx == 9 || idx == 15 {
                            ui.row()
                                .my(3)
                                .w_fill()
                                .children(|ui| hairline_h(ui, theme.border));
                        }
                        if menu_item_row(ui, &mut runtime.icon_cache, &theme, *icon, label, *danger)
                            .clicked()
                        {
                            chosen = Some(*choice);
                        }
                    }
                });
        });

    if clicked_outside_rects(ui, &[menu_resp.rect()]) {
        close = true;
    }

    if let Some(choice) = chosen {
        close = true;
        let msg = target.message;
        let uname = msg
            .author
            .username
            .clone()
            .unwrap_or_else(|| msg.author.display_name.clone());
        match choice {
            MsgMenuChoice::Reply => {
                let pane = ui_state.pane_mut(&target.pane_id);
                pane.reply_target = Some(ReplyTarget {
                    message_id: msg.id,
                    author_name: msg.author.display_name,
                    text_preview: format_reply_preview_snippet(&msg.text),
                });
                pane.focus_composer_next = true;
            }
            MsgMenuChoice::CopyMessage => {
                ui.copy_text(&msg.text);
                runtime.push_toast("Copied message".to_string(), false);
            }
            MsgMenuChoice::CopyId => {
                ui.copy_text(&msg.id);
                runtime.push_toast("Copied message ID".to_string(), false);
            }
            MsgMenuChoice::CopyUsername => {
                ui.copy_text(&uname);
                runtime.push_toast(format!("Copied @{uname}"), false);
            }
            MsgMenuChoice::OpenUserCard => {
                ui_state.modal = ModalKind::UserCard {
                    platform: msg.platform,
                    user_id: msg.author.id,
                    username: uname,
                    display_name: msg.author.display_name,
                    channel_id: msg.channel_id,
                };
            }
            MsgMenuChoice::Translate => {
                runtime.translate_message(&msg);
            }
            MsgMenuChoice::MentionUser => {
                let pane = ui_state.pane_mut(&target.pane_id);
                pane.pending_insert_text = Some(format!("@{uname} "));
            }
            MsgMenuChoice::GoToChannel => {
                let _ = runtime.add_watched_channel(msg.platform, &msg.channel_id, true, None);
            }
            MsgMenuChoice::OpenStream => {
                let url = channel_stream_url(msg.platform, &msg.channel_id);
                runtime.open_url_in_browser(url);
            }
            MsgMenuChoice::DeleteMessage => {
                runtime.moderate_message(
                    msg.platform,
                    msg.channel_id,
                    ModerationAction::DeleteMessage,
                    Some(msg.author.id),
                    Some(msg.id),
                    None,
                    None,
                    None,
                    None,
                );
            }
            MsgMenuChoice::Timeout(secs) => {
                runtime.moderate_message(
                    msg.platform,
                    msg.channel_id,
                    ModerationAction::Timeout,
                    Some(msg.author.id),
                    Some(msg.id),
                    Some(secs),
                    None,
                    None,
                    None,
                );
            }
            MsgMenuChoice::Ban => {
                runtime.moderate_message(
                    msg.platform,
                    msg.channel_id,
                    ModerationAction::Ban,
                    Some(msg.author.id),
                    Some(msg.id),
                    None,
                    None,
                    None,
                    None,
                );
            }
            MsgMenuChoice::IgnoreUser => {
                runtime.add_quick_ignore_user(msg.platform, &msg.author.id, &uname);
            }
            MsgMenuChoice::HighlightUser => {
                runtime
                    .prefs
                    .chat_rules
                    .highlights
                    .push(crate::model::HighlightRule {
                        id: format!("hl-{}", uuid::Uuid::new_v4()),
                        name: Some(format!("Highlight {uname}")),
                        pattern: uname.clone(),
                        enabled: true,
                        regex: false,
                        case_sensitive: false,
                        whole_word: true,
                        target: crate::model::HighlightTarget::User,
                        color: "#a78bfa".to_string(),
                        mentions: true,
                        sound: false,
                        flash: false,
                    });
                let _ = runtime
                    .settings_store
                    .save_chat_rules(&runtime.prefs.chat_rules);
                runtime.rebuild_rules_engine();
                runtime.push_toast(format!("Highlighted user @{uname}"), false);
            }
        }
    }

    if close {
        ui_state.message_menu = None;
    }
}

#[derive(Clone, Copy)]
enum MsgMenuChoice {
    Reply,
    CopyMessage,
    CopyId,
    CopyUsername,
    OpenUserCard,
    Translate,
    MentionUser,
    GoToChannel,
    OpenStream,
    DeleteMessage,
    Timeout(u32),
    Ban,
    IgnoreUser,
    HighlightUser,
}

/// Renders the right-click Tab Context Menu (`Rename / Color`, `Duplicate`, `Lock/Unlock`,
/// `Move Left`, `Move Right`, `Close`).
pub fn render_tab_context_menu(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let Some(ctx) = ui_state.tab_context_menu.clone() else {
        return;
    };
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let is_locked = runtime
        .prefs
        .chat_tabs
        .metadata
        .get(&ctx.tab_id)
        .is_some_and(|m| m.locked);

    let mut close = ui.key_pressed(Key::Escape);
    let mut act: Option<TabMenuAction> = None;

    let (_, resp) = ui
        .overlay(Place::At(ctx.anchor_x, ctx.anchor_y))
        .w(210)
        .p(4)
        .bg(theme.popover)
        .border(1, theme.border)
        .rounded(7)
        .shadow_md()
        .children_with_response(|ui| {
            if menu_item_row(
                ui,
                &mut runtime.icon_cache,
                &theme,
                Some(UiIcon::Edit),
                tr(lang, "Rename / Color", "Переименовать / цвет…"),
                false,
            )
            .clicked()
            {
                act = Some(TabMenuAction::RenameColor);
            }
            if menu_item_row(
                ui,
                &mut runtime.icon_cache,
                &theme,
                Some(UiIcon::Copy),
                tr(lang, "Duplicate tab", "Дублировать вкладку"),
                false,
            )
            .clicked()
            {
                act = Some(TabMenuAction::Duplicate);
            }
            if menu_item_row(
                ui,
                &mut runtime.icon_cache,
                &theme,
                Some(if is_locked {
                    UiIcon::Unlock
                } else {
                    UiIcon::Lock
                }),
                if is_locked {
                    tr(lang, "Unlock tab", "Разблокировать вкладку")
                } else {
                    tr(lang, "Lock tab", "Заблокировать вкладку")
                },
                false,
            )
            .clicked()
            {
                act = Some(TabMenuAction::ToggleLock);
            }
            if menu_item_row(
                ui,
                &mut runtime.icon_cache,
                &theme,
                Some(UiIcon::ChevronLeft),
                tr(lang, "Move left", "Переместить влево"),
                false,
            )
            .clicked()
            {
                act = Some(TabMenuAction::MoveLeft);
            }
            if menu_item_row(
                ui,
                &mut runtime.icon_cache,
                &theme,
                Some(UiIcon::ChevronRight),
                tr(lang, "Move right", "Переместить вправо"),
                false,
            )
            .clicked()
            {
                act = Some(TabMenuAction::MoveRight);
            }
            ui.row()
                .my(3)
                .w_fill()
                .children(|ui| hairline_h(ui, theme.border));
            if menu_item_row(
                ui,
                &mut runtime.icon_cache,
                &theme,
                Some(UiIcon::Close),
                tr(lang, "Close tab", "Закрыть вкладку"),
                true,
            )
            .clicked()
            {
                act = Some(TabMenuAction::Close);
            }
        });

    if clicked_outside_rects(ui, &[resp.rect()]) {
        close = true;
    }

    if let Some(choice) = act {
        close = true;
        match choice {
            TabMenuAction::RenameColor => {
                let meta = runtime
                    .prefs
                    .chat_tabs
                    .metadata
                    .get(&ctx.tab_id)
                    .cloned()
                    .unwrap_or_default();
                ui_state.open_tab_rename(
                    ctx.tab_id,
                    meta.title.unwrap_or_default(),
                    meta.color.unwrap_or_default(),
                );
            }
            TabMenuAction::Duplicate => runtime.duplicate_tab(&ctx.tab_id),
            TabMenuAction::ToggleLock => runtime.toggle_lock_tab(&ctx.tab_id),
            TabMenuAction::MoveLeft => runtime.move_tab(&ctx.tab_id, -1),
            TabMenuAction::MoveRight => runtime.move_tab(&ctx.tab_id, 1),
            TabMenuAction::Close => {
                if is_locked {
                    runtime.push_toast("Unlock tab before closing".to_string(), false);
                } else {
                    ui_state.modal = ModalKind::ConfirmCloseTab { tab_id: ctx.tab_id };
                }
            }
        }
    }

    if close {
        ui_state.tab_context_menu = None;
    }
}

enum TabMenuAction {
    RenameColor,
    Duplicate,
    ToggleLock,
    MoveLeft,
    MoveRight,
    Close,
}

/// Renders active global modals (`AddChannel`, `TwitchDeviceCode`, `TabRenameColor`,
/// `ConfirmCloseTab`, plus functional views for Wave 5.2-extensible modals).
pub fn render_active_modal(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let modal = ui_state.modal.clone();
    match modal {
        ModalKind::None => {}
        ModalKind::AddChannel {
            target_panel_id,
            split_direction,
        } => render_add_channel_modal(ui, runtime, ui_state, target_panel_id, split_direction),
        ModalKind::TwitchDeviceCode => render_twitch_device_code_modal(ui, runtime, ui_state),
        ModalKind::TabRenameColor { tab_id } => {
            render_tab_rename_color_modal(ui, runtime, ui_state, &tab_id)
        }
        ModalKind::ConfirmCloseTab { tab_id } => {
            render_confirm_close_tab_modal(ui, runtime, ui_state, &tab_id)
        }
        ModalKind::TabSelector => render_tab_selector_modal(ui, runtime, ui_state),
        ModalKind::SearchAllChats => render_search_all_chats_dialog(ui, runtime, ui_state),
        ModalKind::UserCard {
            platform,
            user_id,
            username,
            display_name,
            channel_id,
        } => render_user_card_dialog(
            ui,
            runtime,
            ui_state,
            platform,
            &user_id,
            &username,
            &display_name,
            &channel_id,
        ),
        ModalKind::ChatHistory {
            platform,
            channel_id,
        } => render_chat_history_panel(ui, runtime, ui_state, platform, channel_id.as_deref()),
        ModalKind::FeedSources { panel_id } => {
            render_feed_sources_modal(ui, runtime, ui_state, &panel_id)
        }
        ModalKind::Chatters {
            platform,
            channel_id,
        } => render_chatters_dialog(ui, runtime, ui_state, platform, &channel_id),
        ModalKind::TwitchActivities { channel_id } => {
            render_twitch_activities_panel(ui, runtime, ui_state, &channel_id)
        }
        ModalKind::Whispers => render_whisper_conversations_dialog(ui, runtime, ui_state),
        ModalKind::Diagnostics => render_diagnostics_modal(ui, runtime, ui_state),
        ModalKind::ChatAppearance => crate::ui::settings_view::render_chat_appearance_modal(
            ui,
            runtime,
            &mut ui_state.settings_ui,
            &mut ui_state.modal,
            &ui_state.registered_fonts,
        ),
        ModalKind::FontPicker => crate::ui::settings_view::render_font_picker_modal(
            ui,
            runtime,
            &mut ui_state.settings_ui,
            &mut ui_state.modal,
            &ui_state.registered_fonts,
        ),
    }
}

fn render_twitch_device_code_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let prompt = runtime.pending_device_code.clone();
    let mut copy_code = false;
    let mut open_url: Option<String> = None;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        420.0,
        tr(lang, "Twitch Device Sign-In", "Подключить Twitch"),
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column()
                .w_fill()
                .p(16)
                .gap(12)
                .items_center()
                .children(|ui| {
                    if let Some(p) = &prompt {
                        ui.text(tr(
                            lang,
                            "Enter this code on Twitch to finish signing in:",
                            "Подтвердите код на Twitch и разрешите доступ TwirChat в браузере:",
                        ))
                        .text_size(13)
                        .text_color(theme.text2);
                        ui.row()
                            .px(20)
                            .py(12)
                            .rounded(10)
                            .bg(theme.surface2)
                            .border(1, theme.accent.tint45)
                            .center()
                            .children(|ui| {
                                ui.text(&p.user_code)
                                    .text_size(24)
                                    .font_bold()
                                    .text_color(theme.link);
                            });
                        ui.text(&p.url).text_size(12).text_color(theme.text2);
                        ui.row().gap(8).children(|ui| {
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Copy Code", "Скопировать код"),
                                ActionButtonVariant::Default,
                                false,
                            )
                            .clicked()
                            {
                                copy_code = true;
                            }
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Open Browser", "Открыть Twitch"),
                                ActionButtonVariant::Accent,
                                false,
                            )
                            .clicked()
                            {
                                open_url = Some(p.url.clone());
                            }
                        });
                    } else {
                        ui.text(tr(
                            lang,
                            "Waiting for Twitch authorization…",
                            "Ожидание подтверждения на Twitch…",
                        ))
                        .text_size(13)
                        .text_color(theme.text2);
                    }
                });
        },
    );

    if copy_code && let Some(p) = &prompt {
        ui.copy_text(&p.user_code);
        runtime.push_toast(
            tr(lang, "Copied Twitch device code", "Код Twitch скопирован").to_string(),
            false,
        );
    }
    if let Some(url) = open_url {
        runtime.open_url_in_browser(url);
    }
    if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

fn render_tab_rename_color_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    tab_id: &str,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let mut save = false;
    let mut cancel = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        400.0,
        tr(lang, "Rename & Color Tab", "Внешний вид вкладки"),
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(16).gap(12).children(|ui| {
                ui.text(tr(
                    lang,
                    "Custom tab label (leave blank for default)",
                    "Название вкладки (оставьте пустым для стандартного)",
                ))
                .text_size(12)
                .text_color(theme.text2);
                let r = form_input(
                    ui,
                    &theme,
                    &mut ui_state.tab_rename_title,
                    tr(lang, "Tab name…", "Название вкладки…"),
                );
                if r.submitted() {
                    save = true;
                }

                ui.text(tr(lang, "Tab indicator color", "Цвет вкладки"))
                    .text_size(12)
                    .text_color(theme.text2);
                color_picker_widget(
                    ui,
                    &theme,
                    &mut ui_state.tab_rename_color,
                    TAB_COLOR_PRESETS,
                );

                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Cancel", "Отмена"),
                        ActionButtonVariant::Ghost,
                        false,
                    )
                    .clicked()
                    {
                        cancel = true;
                    }
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Save", "Сохранить"),
                        ActionButtonVariant::Accent,
                        false,
                    )
                    .clicked()
                    {
                        save = true;
                    }
                });
            });
        },
    );

    if save {
        runtime.rename_and_color_tab(
            tab_id,
            Some(ui_state.tab_rename_title.clone()),
            Some(ui_state.tab_rename_color.clone()),
        );
        ui_state.modal = ModalKind::None;
    } else if dismissed || cancel {
        ui_state.modal = ModalKind::None;
    }
}

fn render_confirm_close_tab_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    tab_id: &str,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let mut confirm = false;
    let mut cancel = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        360.0,
        tr(lang, "Close Tab", "Закрыть вкладку чата?"),
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(16).gap(12).children(|ui| {
                ui.text(tr(
                    lang,
                    "Close this chat tab? You can reopen it anytime with Ctrl+Shift+T.",
                    "Закрыть эту вкладку чата? Её можно открыть снова сочетанием Ctrl+Shift+T.",
                ))
                .text_size(13)
                .text_color(theme.text2);
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Cancel", "Отмена"),
                        ActionButtonVariant::Default,
                        false,
                    )
                    .clicked()
                    {
                        cancel = true;
                    }
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Close Tab", "Закрыть вкладку"),
                        ActionButtonVariant::Danger,
                        false,
                    )
                    .clicked()
                    {
                        confirm = true;
                    }
                });
            });
        },
    );

    if confirm {
        ui_state.pending_cache_trim = true;
        runtime.close_tab(tab_id);
        ui_state.modal = ModalKind::None;
    } else if dismissed || cancel {
        ui_state.modal = ModalKind::None;
    }
}
