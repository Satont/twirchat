use cpui::{CursorIcon, Key, Place, Scrollbar, Ui};

use crate::assets::UiIcon;
use crate::integrations::channel_stream_url;
use crate::model::{
    ChatTheme, ModerationAction, PanelContent, Platform, SplitDirection, TabStyle, ThemePreset,
    ThemeSelection,
};
use crate::runtime::{AppRuntime, HOME_TAB_ID};
use crate::ui::state::{ActiveMainView, ModalKind, ReplyTarget, UiState};
use crate::ui::widgets::{
    ActionButtonVariant, action_button, color_picker_widget, form_input, hairline_h, menu_item_row,
    modal_backdrop_and_card, platform_icon, switch_toggle, toggle_group,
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
                        (Some(UiIcon::Reply), "Reply", false, MsgMenuChoice::Reply),
                        (
                            Some(UiIcon::Copy),
                            "Copy message",
                            false,
                            MsgMenuChoice::CopyMessage,
                        ),
                        (
                            Some(UiIcon::Copy),
                            "Copy message ID",
                            false,
                            MsgMenuChoice::CopyId,
                        ),
                        (
                            Some(UiIcon::Copy),
                            "Copy username",
                            false,
                            MsgMenuChoice::CopyUsername,
                        ),
                        (
                            Some(UiIcon::Users),
                            "Open user card",
                            false,
                            MsgMenuChoice::OpenUserCard,
                        ),
                        (
                            Some(UiIcon::Globe),
                            "Translate message",
                            false,
                            MsgMenuChoice::Translate,
                        ),
                        (
                            Some(UiIcon::Chat),
                            "Mention user",
                            false,
                            MsgMenuChoice::MentionUser,
                        ),
                        (
                            Some(UiIcon::Plus),
                            "Open channel tab",
                            false,
                            MsgMenuChoice::GoToChannel,
                        ),
                        (
                            Some(UiIcon::ExternalLink),
                            "Open stream in browser",
                            false,
                            MsgMenuChoice::OpenStream,
                        ),
                        (
                            Some(UiIcon::Trash),
                            "Delete message",
                            true,
                            MsgMenuChoice::DeleteMessage,
                        ),
                        (
                            Some(UiIcon::Clock),
                            "Timeout 1m",
                            false,
                            MsgMenuChoice::Timeout(60),
                        ),
                        (
                            Some(UiIcon::Clock),
                            "Timeout 5m",
                            false,
                            MsgMenuChoice::Timeout(300),
                        ),
                        (
                            Some(UiIcon::Clock),
                            "Timeout 10m",
                            false,
                            MsgMenuChoice::Timeout(600),
                        ),
                        (
                            Some(UiIcon::Clock),
                            "Timeout 1h",
                            false,
                            MsgMenuChoice::Timeout(3600),
                        ),
                        (Some(UiIcon::Ban), "Ban user", true, MsgMenuChoice::Ban),
                        (
                            Some(UiIcon::Eye),
                            "Ignore user",
                            true,
                            MsgMenuChoice::IgnoreUser,
                        ),
                        (
                            Some(UiIcon::Star),
                            "Highlight user",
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

    if ui.input().pressed && !menu_resp.hovered() {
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
                    text_preview: msg.text.chars().take(120).collect(),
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
        .w(190)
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
                "Rename / Color",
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
                "Duplicate tab",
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
                if is_locked { "Unlock tab" } else { "Lock tab" },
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
                "Move left",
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
                "Move right",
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
                "Close tab",
                true,
            )
            .clicked()
            {
                act = Some(TabMenuAction::Close);
            }
        });

    if ui.input().pressed && !resp.hovered() {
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
        ModalKind::SearchAllChats => render_search_all_chats_modal(ui, runtime, ui_state),
        ModalKind::UserCard {
            platform,
            user_id,
            username,
            display_name,
            channel_id,
        } => render_basic_user_card_modal(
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
        } => render_basic_history_modal(ui, runtime, ui_state, platform, channel_id.as_deref()),
        ModalKind::FeedSources { panel_id } => {
            render_feed_sources_modal(ui, runtime, ui_state, &panel_id)
        }
        ModalKind::Chatters {
            platform,
            channel_id,
        } => render_chatters_modal(ui, runtime, ui_state, platform, &channel_id),
        ModalKind::Whispers => render_whispers_modal(ui, runtime, ui_state),
        ModalKind::ChatAppearance
        | ModalKind::FontPicker
        | ModalKind::TwitchActivities { .. }
        | ModalKind::Diagnostics => {
            let theme = runtime.resolved_theme;
            let title = match modal {
                ModalKind::ChatAppearance => "Chat Appearance",
                ModalKind::FontPicker => "Font Picker",
                ModalKind::TwitchActivities { .. } => "Twitch Activities",
                ModalKind::Diagnostics => "Diagnostics",
                _ => "Modal",
            };
            let summary = format!(
                "Active tabs: {} · Watched channels: {} · Accounts: {}",
                runtime.all_open_tab_ids().len(),
                runtime.watched_channels.len(),
                runtime.accounts.len()
            );
            let dismissed = modal_backdrop_and_card(
                ui,
                &theme,
                440.0,
                title,
                &mut runtime.icon_cache,
                |ui, _| {
                    ui.column().w_fill().p(16).gap(10).children(|ui| {
                        ui.text(&summary).text_size(12).text_color(theme.text2);
                    });
                },
            );
            if dismissed {
                ui_state.modal = ModalKind::None;
            }
        }
    }
}

fn render_add_channel_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    target_panel_id: Option<String>,
    split_direction: Option<SplitDirection>,
) {
    let theme = runtime.resolved_theme;
    let title = match (&target_panel_id, split_direction) {
        (Some(_), Some(_)) => "Split Pane With Channel",
        (Some(_), None) => "Change Pane Channel",
        _ => "Add Channel",
    };

    let mut submit = false;
    let mut cancel = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        420.0,
        title,
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(16).gap(12).children(|ui| {
                ui.text("Platform")
                    .text_size(12)
                    .font_medium()
                    .text_color(theme.text2);

                toggle_group(
                    ui,
                    &theme,
                    &mut ui_state.add_channel_platform,
                    &[
                        (Platform::Twitch, "Twitch"),
                        (Platform::Kick, "Kick"),
                        (Platform::YouTube, "YouTube"),
                        (Platform::VkPlay, "VK Play"),
                    ],
                );

                ui.text("Channel login / handle")
                    .text_size(12)
                    .font_medium()
                    .text_color(theme.text2);

                let input_resp = form_input(
                    ui,
                    &theme,
                    &mut ui_state.add_channel_input,
                    "e.g. satont, forsen, @channel...",
                );
                if input_resp.submitted() {
                    submit = true;
                }

                if let Some(err) = &ui_state.add_channel_error {
                    ui.text(err).text_size(12).text_color(theme.danger_text);
                }

                ui.row().w_fill().mt(4).gap(8).justify_end().children(|ui| {
                    if action_button(ui, &theme, "Cancel", ActionButtonVariant::Ghost, false)
                        .clicked()
                    {
                        cancel = true;
                    }
                    let disabled = ui_state.add_channel_input.trim().is_empty();
                    if action_button(
                        ui,
                        &theme,
                        if split_direction.is_some() {
                            "Split & Open"
                        } else {
                            "Open Channel"
                        },
                        ActionButtonVariant::Accent,
                        disabled,
                    )
                    .clicked()
                        && !disabled
                    {
                        submit = true;
                    }
                });
            });
        },
    );

    if submit {
        let plat = ui_state.add_channel_platform;
        let slug = ui_state.add_channel_input.trim().to_string();
        match (target_panel_id, split_direction) {
            (Some(pid), Some(dir)) => match runtime.add_watched_channel(plat, &slug, false, None) {
                Ok(wc) => {
                    let _ =
                        runtime.split_pane(&pid, dir, PanelContent::watched(wc.id, wc.account_id));
                    ui_state.modal = ModalKind::None;
                }
                Err(err) => ui_state.add_channel_error = Some(err),
            },
            (Some(pid), None) => {
                match runtime.add_watched_channel(plat, &slug, false, Some(&pid)) {
                    Ok(_) => ui_state.modal = ModalKind::None,
                    Err(err) => ui_state.add_channel_error = Some(err),
                }
            }
            (None, _) => match runtime.add_watched_channel(plat, &slug, true, None) {
                Ok(_) => {
                    ui_state.main_view = ActiveMainView::Chat;
                    ui_state.modal = ModalKind::None;
                }
                Err(err) => ui_state.add_channel_error = Some(err),
            },
        }
    } else if dismissed || cancel {
        ui_state.modal = ModalKind::None;
    }
}

fn render_twitch_device_code_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
) {
    let theme = runtime.resolved_theme;
    let prompt = runtime.pending_device_code.clone();
    let mut copy_code = false;
    let mut open_url: Option<String> = None;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        420.0,
        "Twitch Device Sign-In",
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column()
                .w_fill()
                .p(16)
                .gap(12)
                .items_center()
                .children(|ui| {
                    if let Some(p) = &prompt {
                        ui.text("Enter this code on Twitch to finish signing in:")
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
                                "Copy Code",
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
                                "Open Browser",
                                ActionButtonVariant::Accent,
                                false,
                            )
                            .clicked()
                            {
                                open_url = Some(p.url.clone());
                            }
                        });
                    } else {
                        ui.text("Waiting for Twitch authorization...")
                            .text_size(13)
                            .text_color(theme.text2);
                    }
                });
        },
    );

    if copy_code && let Some(p) = &prompt {
        ui.copy_text(&p.user_code);
        runtime.push_toast("Copied Twitch device code".to_string(), false);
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
    let mut save = false;
    let mut cancel = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        400.0,
        "Rename & Color Tab",
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(16).gap(12).children(|ui| {
                ui.text("Custom tab label (leave blank for default)")
                    .text_size(12)
                    .text_color(theme.text2);
                let r = form_input(ui, &theme, &mut ui_state.tab_rename_title, "Tab name...");
                if r.submitted() {
                    save = true;
                }

                ui.text("Tab indicator color")
                    .text_size(12)
                    .text_color(theme.text2);
                color_picker_widget(
                    ui,
                    &theme,
                    &mut ui_state.tab_rename_color,
                    TAB_COLOR_PRESETS,
                );

                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if action_button(ui, &theme, "Cancel", ActionButtonVariant::Ghost, false)
                        .clicked()
                    {
                        cancel = true;
                    }
                    if action_button(ui, &theme, "Save", ActionButtonVariant::Accent, false)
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
    let mut confirm = false;
    let mut cancel = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        360.0,
        "Close Tab",
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(16).gap(12).children(|ui| {
                ui.text("Close this chat tab? You can reopen it anytime with Ctrl+Shift+T.")
                    .text_size(13)
                    .text_color(theme.text2);
                ui.row().w_fill().gap(8).justify_end().children(|ui| {
                    if action_button(ui, &theme, "Cancel", ActionButtonVariant::Default, false)
                        .clicked()
                    {
                        cancel = true;
                    }
                    if action_button(ui, &theme, "Close Tab", ActionButtonVariant::Danger, false)
                        .clicked()
                    {
                        confirm = true;
                    }
                });
            });
        },
    );

    if confirm {
        runtime.close_tab(tab_id);
        ui_state.modal = ModalKind::None;
    } else if dismissed || cancel {
        ui_state.modal = ModalKind::None;
    }
}

fn render_tab_selector_modal(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let theme = runtime.resolved_theme;
    let tab_entries: Vec<(String, String)> = runtime
        .all_open_tab_ids()
        .into_iter()
        .map(|tab_id| {
            let label = if tab_id == HOME_TAB_ID {
                "My channels".to_string()
            } else {
                runtime
                    .watched_channel_by_id(&tab_id)
                    .map(|w| w.display_name.clone())
                    .unwrap_or_else(|| tab_id.clone())
            };
            (tab_id, label)
        })
        .collect();
    let mut picked: Option<String> = None;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        420.0,
        "Switch Tab (Ctrl+L)",
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(14).gap(8).children(|ui| {
                form_input(
                    ui,
                    &theme,
                    &mut ui_state.quick_switcher_query,
                    "Filter tabs...",
                );
                let q = ui_state.quick_switcher_query.to_lowercase();
                for (tab_id, label) in &tab_entries {
                    if !q.is_empty() && !label.to_lowercase().contains(&q) {
                        continue;
                    }
                    let (_, r) = ui
                        .row()
                        .w_fill()
                        .px(10)
                        .py(7)
                        .rounded(6)
                        .hover(|s| s.bg(theme.fill_hover))
                        .children_with_response(|ui| {
                            ui.text(label).text_size(13).text_color(theme.text);
                        });
                    if r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if r.clicked() {
                        picked = Some(tab_id.clone());
                    }
                }
            });
        },
    );

    if let Some(id) = picked {
        runtime.select_tab(&id);
        ui_state.main_view = ActiveMainView::Chat;
        ui_state.modal = ModalKind::None;
    } else if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

fn render_search_all_chats_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
) {
    let theme = runtime.resolved_theme;
    let query = ui_state.global_search_query.clone();
    let compiled = crate::domain::CompiledSearchQuery::compile(&query);

    let mut matches = Vec::new();
    if !query.trim().is_empty() {
        for deque in runtime.channel_messages.values() {
            for row in deque.iter().rev() {
                if compiled.matches(&row.message, &Default::default()) {
                    matches.push(row.message.clone());
                    if matches.len() >= 50 {
                        break;
                    }
                }
            }
            if matches.len() >= 50 {
                break;
            }
        }
    }

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        560.0,
        "Search All Chats",
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(14).gap(10).children(|ui| {
                form_input(
                    ui,
                    &theme,
                    &mut ui_state.global_search_query,
                    "Search across all open channels...",
                );
                ui.scroll()
                    .w_fill()
                    .h(320)
                    .scrollbar(Scrollbar::Hover)
                    .children(|ui| {
                        ui.column().w_fill().gap(4).children(|ui| {
                            if matches.is_empty() {
                                ui.text("Type to search loaded messages across channels.")
                                    .text_size(12)
                                    .text_color(theme.text2);
                            } else {
                                for m in &matches {
                                    ui.row()
                                        .w_fill()
                                        .px(8)
                                        .py(5)
                                        .gap(6)
                                        .rounded(5)
                                        .bg(theme.fill)
                                        .children(|ui| {
                                            ui.text(format!("#{}", m.channel_id))
                                                .text_size(11)
                                                .text_color(theme.link);
                                            ui.text(format!("{}:", m.author.display_name))
                                                .text_size(12)
                                                .font_bold()
                                                .text_color(theme.text);
                                            ui.text(&m.text)
                                                .text_size(12)
                                                .text_color(theme.text)
                                                .truncate()
                                                .w_fill();
                                        });
                                }
                            }
                        });
                    });
            });
        },
    );

    if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_basic_user_card_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    platform: Platform,
    user_id: &str,
    username: &str,
    display_name: &str,
    channel_id: &str,
) {
    let theme = runtime.resolved_theme;
    let history = if !user_id.is_empty() {
        runtime
            .message_store
            .get_by_user(platform, user_id, Some(25), None)
            .map(|p| p.messages)
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut open_browser = false;
    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        460.0,
        &format!("{display_name} (@{username})"),
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(16).gap(10).children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text(format!(
                            "{} · #{channel_id} · ID: {}",
                            platform.display_name(),
                            if user_id.is_empty() { "—" } else { user_id }
                        ))
                        .text_size(12)
                        .text_color(theme.text2);
                        if action_button(
                            ui,
                            &theme,
                            "Open Profile",
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                        {
                            open_browser = true;
                        }
                    });
                hairline_h(ui, theme.border);
                ui.text(format!("Recent local messages ({})", history.len()))
                    .text_size(12)
                    .font_semibold()
                    .text_color(theme.text);
                ui.scroll()
                    .w_fill()
                    .h(220)
                    .scrollbar(Scrollbar::Hover)
                    .children(|ui| {
                        ui.column().w_fill().gap(4).children(|ui| {
                            for m in history.iter().rev() {
                                ui.text(&m.text).text_size(12).text_color(theme.text);
                            }
                        });
                    });
            });
        },
    );

    if open_browser {
        let url = channel_stream_url(platform, username);
        runtime.open_url_in_browser(url);
    }
    if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

fn render_basic_history_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    platform: Option<Platform>,
    channel_id: Option<&str>,
) {
    let theme = runtime.resolved_theme;
    let messages = runtime
        .message_store
        .search(
            &crate::store::ChatHistoryQuery {
                platform,
                channel_id: channel_id.map(str::to_string),
                limit: Some(100),
                ..Default::default()
            },
            false,
        )
        .map(|p| p.messages)
        .unwrap_or_default();

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        560.0,
        "Local Chat History",
        &mut runtime.icon_cache,
        |ui, _| {
            ui.scroll()
                .w_fill()
                .h(360)
                .scrollbar(Scrollbar::Hover)
                .children(|ui| {
                    ui.column().w_fill().p(14).gap(4).children(|ui| {
                        if messages.is_empty() {
                            ui.text("No persisted SQLite messages yet for this channel.")
                                .text_size(12)
                                .text_color(theme.text2);
                        } else {
                            for m in &messages {
                                ui.row().w_fill().gap(6).children(|ui| {
                                    ui.text(format!("{}:", m.author.display_name))
                                        .text_size(12)
                                        .font_bold()
                                        .text_color(theme.text);
                                    ui.text(&m.text)
                                        .text_size(12)
                                        .text_color(theme.text)
                                        .truncate()
                                        .w_fill();
                                });
                            }
                        }
                    });
                });
        },
    );

    if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

fn render_feed_sources_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
) {
    let theme = runtime.resolved_theme;
    let watched = runtime.watched_channels.clone();
    let current_ids: Vec<String> = runtime
        .active_layout()
        .root
        .find_node(panel_id)
        .and_then(|n| match n {
            crate::model::LayoutNode::Panel { content, .. } => Some(
                content
                    .watched_sources()
                    .into_iter()
                    .map(|s| s.channel_id)
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default();

    let mut toggle_id: Option<String> = None;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        420.0,
        "Combine Channels in Pane",
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(14).gap(8).children(|ui| {
                if watched.is_empty() {
                    ui.text("Add watched channels first to combine them.")
                        .text_size(12)
                        .text_color(theme.text2);
                } else {
                    for wc in &watched {
                        let mut enabled = current_ids.contains(&wc.id);
                        ui.row()
                            .w_fill()
                            .justify_between()
                            .items_center()
                            .py(4)
                            .children(|ui| {
                                ui.text(format!(
                                    "{} ({})",
                                    wc.display_name,
                                    wc.platform.display_name()
                                ))
                                .text_size(13)
                                .text_color(theme.text);
                                if switch_toggle(ui, &theme, &mut enabled, true) {
                                    toggle_id = Some(wc.id.clone());
                                }
                            });
                    }
                }
            });
        },
    );

    if let Some(tid) = toggle_id {
        let mut next = current_ids;
        if let Some(pos) = next.iter().position(|id| id == &tid) {
            next.remove(pos);
        } else {
            next.push(tid);
        }
        let sources = next
            .into_iter()
            .map(|channel_id| crate::model::WatchedPaneSource {
                channel_id,
                account_id: None,
            })
            .collect();
        runtime
            .active_layout_mut()
            .root
            .replace_panel(panel_id, PanelContent::from_sources(sources));
        runtime.persist_active_layout();
        runtime.sync_active_watched_connections();
    }
    if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

fn render_chatters_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    platform: Platform,
    channel_id: &str,
) {
    let theme = runtime.resolved_theme;
    let key = crate::runtime::channel_buffer_key(platform, channel_id);
    let authors = runtime
        .recent_authors
        .get(&key)
        .cloned()
        .unwrap_or_default();

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        380.0,
        &format!("Recent Chatters in #{channel_id}"),
        &mut runtime.icon_cache,
        |ui, _| {
            ui.scroll()
                .w_fill()
                .h(300)
                .scrollbar(Scrollbar::Hover)
                .children(|ui| {
                    ui.column().w_fill().p(14).gap(6).children(|ui| {
                        if authors.is_empty() {
                            ui.text("No recent chatters recorded in this session yet.")
                                .text_size(12)
                                .text_color(theme.text2);
                        } else {
                            for a in authors.iter().rev() {
                                ui.text(&a.display_name)
                                    .text_size(13)
                                    .text_color(theme.text);
                            }
                        }
                    });
                });
        },
    );
    if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

fn render_whispers_modal(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let theme = runtime.resolved_theme;
    let whispers = runtime.whispers.clone();

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        460.0,
        "Twitch Whispers",
        &mut runtime.icon_cache,
        |ui, _| {
            ui.scroll()
                .w_fill()
                .h(300)
                .scrollbar(Scrollbar::Hover)
                .children(|ui| {
                    ui.column().w_fill().p(14).gap(6).children(|ui| {
                        if whispers.is_empty() {
                            ui.text("No whispers received in this session.")
                                .text_size(12)
                                .text_color(theme.text2);
                        } else {
                            for w in whispers.iter().rev() {
                                ui.text(format!("{}: {}", w.from_user_name, w.text))
                                    .text_size(12)
                                    .text_color(theme.text);
                            }
                        }
                    });
                });
        },
    );
    if dismissed {
        ui_state.modal = ModalKind::None;
    }
}

/// Functional Wave 5.1 Platforms view (sign in to Twitch/Kick/YouTube/VK Play, switch active
/// accounts, anonymous mode, remove accounts). Wave 5.2 will expand with full provider management.
pub fn render_platforms_view(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let theme = runtime.resolved_theme;
    let accounts = runtime.accounts.clone();
    let active_accounts = runtime.active_accounts.clone();

    let mut login_platform: Option<Platform> = None;
    let mut set_active: Option<(Platform, Option<String>)> = None;
    let mut remove_id: Option<String> = None;

    ui.scroll()
        .fill()
        .bg(theme.bg)
        .scrollbar(Scrollbar::Hover)
        .children(|ui| {
            ui.column().w_fill().max_w(780).p(24).gap(16).children(|ui| {
                ui.row().w_fill().justify_between().items_center().children(|ui| {
                    ui.column().gap(4).children(|ui| {
                        ui.text("Platforms & Accounts")
                            .text_size(18)
                            .font_semibold()
                            .text_color(theme.text);
                        ui.text("Connect your streaming accounts to chat, moderate, and sync cosmetics.")
                            .text_size(13)
                            .text_color(theme.text2);
                    });
                    if action_button(
                        ui,
                        &theme,
                        "Back to Chat",
                        ActionButtonVariant::Default,
                        false,
                    )
                    .clicked()
                    {
                        ui_state.main_view = ActiveMainView::Chat;
                    }
                });

                for platform in Platform::ALL {
                    let plat_accounts: Vec<_> = accounts
                        .iter()
                        .filter(|a| a.platform == platform)
                        .cloned()
                        .collect();
                    let active_id = active_accounts.get(&platform).map(|a| a.id.clone());

                    ui.column()
                        .w_fill()
                        .p(16)
                        .gap(10)
                        .rounded(10)
                        .bg(theme.surface)
                        .border(1, theme.border)
                        .children(|ui| {
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.row().gap(8).items_center().children(|ui| {
                                        platform_icon(
                                            ui,
                                            &mut runtime.icon_cache,
                                            &theme,
                                            platform,
                                            18.0,
                                        );
                                        ui.text(platform.display_name())
                                            .text_size(14)
                                            .font_semibold()
                                            .text_color(theme.text);
                                    });
                                    if action_button(
                                        ui,
                                        &theme,
                                        &format!("Connect {}", platform.display_name()),
                                        ActionButtonVariant::Accent,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        login_platform = Some(platform);
                                    }
                                });

                            if plat_accounts.is_empty() {
                                ui.text("No accounts connected.")
                                    .text_size(12)
                                    .text_color(theme.text2);
                            } else {
                                for acc in &plat_accounts {
                                    let is_active = active_id.as_deref() == Some(acc.id.as_str());
                                    ui.row()
                                        .w_fill()
                                        .p(8)
                                        .rounded(6)
                                        .bg(theme.surface2)
                                        .justify_between()
                                        .items_center()
                                        .children(|ui| {
                                            ui.text(format!(
                                                "{} (@{}){}",
                                                acc.display_name,
                                                acc.username,
                                                if is_active { " · Active" } else { "" }
                                            ))
                                            .text_size(13)
                                            .text_color(if is_active {
                                                theme.success_text
                                            } else {
                                                theme.text
                                            });
                                            ui.row().gap(6).children(|ui| {
                                                if !is_active
                                                    && action_button(
                                                        ui,
                                                        &theme,
                                                        "Set Active",
                                                        ActionButtonVariant::Default,
                                                        false,
                                                    )
                                                    .clicked()
                                                {
                                                    set_active =
                                                        Some((platform, Some(acc.id.clone())));
                                                }
                                                if is_active
                                                    && action_button(
                                                        ui,
                                                        &theme,
                                                        "Anonymous",
                                                        ActionButtonVariant::Ghost,
                                                        false,
                                                    )
                                                    .clicked()
                                                {
                                                    set_active = Some((platform, None));
                                                }
                                                if action_button(
                                                    ui,
                                                    &theme,
                                                    "Remove",
                                                    ActionButtonVariant::Danger,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    remove_id = Some(acc.id.clone());
                                                }
                                            });
                                        });
                                }
                            }
                        });
                }
            });
        });

    if let Some(p) = login_platform {
        runtime.start_oauth_login(p);
    }
    if let Some((p, id)) = set_active {
        runtime.set_active_account(p, id.as_deref());
    }
    if let Some(id) = remove_id {
        runtime.remove_account(&id);
    }
}

/// Functional Wave 5.1 Settings view (Chat theme Modern/Compact, Theme Dark/Light, Tab style,
/// timestamps, avatars, badges, borders, OBS button). Wave 5.2 will expand into all 15 categories.
pub fn render_settings_view(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let theme = runtime.resolved_theme;
    let mut dirty = false;

    ui.scroll()
        .fill()
        .bg(theme.bg)
        .scrollbar(Scrollbar::Hover)
        .children(|ui| {
            ui.column()
                .w_fill()
                .max_w(720)
                .p(24)
                .gap(16)
                .children(|ui| {
                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.text("Settings")
                                .text_size(18)
                                .font_semibold()
                                .text_color(theme.text);
                            if action_button(
                                ui,
                                &theme,
                                "Back to Chat",
                                ActionButtonVariant::Default,
                                false,
                            )
                            .clicked()
                            {
                                ui_state.main_view = ActiveMainView::Chat;
                            }
                        });

                    ui.column()
                        .w_fill()
                        .p(16)
                        .gap(12)
                        .rounded(10)
                        .bg(theme.surface)
                        .border(1, theme.border)
                        .children(|ui| {
                            ui.text("Appearance")
                                .text_size(14)
                                .font_semibold()
                                .text_color(theme.text);

                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text("Chat layout").text_size(13).text_color(theme.text);
                                    if toggle_group(
                                        ui,
                                        &theme,
                                        &mut runtime.prefs.app_settings.chat_theme,
                                        &[
                                            (ChatTheme::Modern, "Modern"),
                                            (ChatTheme::Compact, "Compact"),
                                        ],
                                    ) {
                                        dirty = true;
                                    }
                                });

                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text("Tab style").text_size(13).text_color(theme.text);
                                    if toggle_group(
                                        ui,
                                        &theme,
                                        &mut runtime.prefs.app_settings.tab_style,
                                        &[
                                            (TabStyle::Normal, "Normal"),
                                            (TabStyle::Compact, "Compact"),
                                        ],
                                    ) {
                                        dirty = true;
                                    }
                                });

                            let mut is_light = runtime.prefs.app_settings.theme
                                == ThemeSelection::Preset(ThemePreset::Light);
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text("Light theme").text_size(13).text_color(theme.text);
                                    if switch_toggle(ui, &theme, &mut is_light, false) {
                                        runtime.prefs.app_settings.theme =
                                            ThemeSelection::Preset(if is_light {
                                                ThemePreset::Light
                                            } else {
                                                ThemePreset::Dark
                                            });
                                        dirty = true;
                                    }
                                });

                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text("Show timestamps")
                                        .text_size(13)
                                        .text_color(theme.text);
                                    if switch_toggle(
                                        ui,
                                        &theme,
                                        &mut runtime.prefs.app_settings.show_timestamp,
                                        false,
                                    ) {
                                        dirty = true;
                                    }
                                });

                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text("Show avatars").text_size(13).text_color(theme.text);
                                    if switch_toggle(
                                        ui,
                                        &theme,
                                        &mut runtime.prefs.app_settings.show_avatars,
                                        false,
                                    ) {
                                        dirty = true;
                                    }
                                });

                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text("Show badges").text_size(13).text_color(theme.text);
                                    if switch_toggle(
                                        ui,
                                        &theme,
                                        &mut runtime.prefs.app_settings.show_badges,
                                        false,
                                    ) {
                                        dirty = true;
                                    }
                                });

                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text("Show message borders")
                                        .text_size(13)
                                        .text_color(theme.text);
                                    if switch_toggle(
                                        ui,
                                        &theme,
                                        &mut runtime.prefs.app_settings.show_message_borders,
                                        false,
                                    ) {
                                        dirty = true;
                                    }
                                });

                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text("Show OBS Remote button in nav")
                                        .text_size(13)
                                        .text_color(theme.text);
                                    if switch_toggle(
                                        ui,
                                        &theme,
                                        &mut runtime.prefs.app_settings.show_obs_remote_button,
                                        false,
                                    ) {
                                        dirty = true;
                                    }
                                });
                        });
                });
        });

    if dirty {
        runtime.save_app_settings();
    }
}

/// Functional Wave 5.1 OBS Remote view entry point (expanded in Wave 5.2).
pub fn render_obs_remote_view(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let theme = runtime.resolved_theme;
    ui.column()
        .fill()
        .bg(theme.bg)
        .p(24)
        .gap(14)
        .children(|ui| {
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.text("OBS Studio Remote")
                        .text_size(18)
                        .font_semibold()
                        .text_color(theme.text);
                    if action_button(
                        ui,
                        &theme,
                        "Back to Chat",
                        ActionButtonVariant::Default,
                        false,
                    )
                    .clicked()
                    {
                        ui_state.main_view = ActiveMainView::Chat;
                    }
                });
            ui.column()
                .w(420)
                .p(16)
                .gap(10)
                .rounded(10)
                .bg(theme.surface)
                .border(1, theme.border)
                .children(|ui| {
                    ui.text("OBS WebSocket v5 Host")
                        .text_size(12)
                        .text_color(theme.text2);
                    form_input(ui, &theme, &mut ui_state.obs_host_input, "127.0.0.1");
                    ui.text("Port").text_size(12).text_color(theme.text2);
                    form_input(ui, &theme, &mut ui_state.obs_port_input, "4455");
                    ui.text("Password").text_size(12).text_color(theme.text2);
                    form_input(ui, &theme, &mut ui_state.obs_password_input, "Optional");
                    ui.text(if runtime.obs_snapshot.is_some() {
                        "Connected to OBS WebSocket"
                    } else {
                        "Disconnected"
                    })
                    .text_size(12)
                    .text_color(theme.text2);
                });
        });
}
