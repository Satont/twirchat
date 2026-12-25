use cpui::{Key, Place, Scrollbar, Ui};

use crate::assets::UiIcon;
use crate::i18n::tr;
use crate::integrations::channel_stream_url;
use crate::model::{IgnoreTarget, ModerationAction, Platform};
use crate::runtime::AppRuntime;
use crate::ui::drawers_modals::{
    render_add_channel_modal, render_chat_history_panel, render_chatters_dialog,
    render_diagnostics_modal, render_feed_sources_modal, render_search_all_chats_dialog,
    render_tab_selector_modal, render_twitch_activities_panel, render_whisper_conversations_dialog,
};
use crate::ui::state::{ModalKind, ReplyTarget, UiState};
use crate::ui::user_card::render_user_card_dialog;
use crate::ui::widgets::{
    ActionButtonVariant, action_button, clicked_outside_rects, color_picker_widget,
    form_input_autofocus, format_reply_preview_snippet, format_timestamp, hairline_h,
    menu_item_row, menu_item_row_enabled, modal_backdrop_and_card,
};

const TAB_COLOR_PRESETS: &[&str] = &[
    "#9146ff", "#53fc18", "#ff0000", "#0077ff", "#a78bfa", "#f59e0b", "#ec4899", "#06b6d4",
    "#22c55e", "#ef4444",
];

/// Renders the full `MessageActionsMenu` when a user right-clicks a message or clicks its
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
    let (win_w, win_h) = ui.window_size();
    let menu_w = 236.0;
    let menu_max_h = 460.0_f32.min((win_h - 16.0).max(160.0));
    let clamped_x = target.anchor_x.clamp(8.0, (win_w - menu_w - 8.0).max(8.0));
    let clamped_y = target
        .anchor_y
        .clamp(8.0, (win_h - menu_max_h - 8.0).max(8.0));

    let msg_plat = target.message.platform;
    let msg_uid = target.message.author.id.clone();
    let msg_uname = target
        .message
        .author
        .username
        .clone()
        .unwrap_or_else(|| target.message.author.display_name.clone());
    let can_moderate = runtime.active_accounts.contains_key(&msg_plat);
    let is_ignored = runtime.prefs.chat_rules.ignores.iter().any(|r| {
        r.enabled
            && r.target == IgnoreTarget::User
            && r.platform.is_none_or(|p| p == msg_plat)
            && ((!msg_uid.is_empty() && r.user_id.as_deref() == Some(msg_uid.as_str()))
                || r.pattern.eq_ignore_ascii_case(&msg_uname))
    });

    let selected_text = crate::ui::chat_view::selection::selected_text_for_pane(&target.pane_id)
        .or_else(|| {
            crate::ui::chat_view::selection::has_active_selection()
                .and_then(|pid| crate::ui::chat_view::selection::selected_text_for_pane(&pid))
        });

    let mut close = ui.take_key(Key::Escape);
    let mut chosen: Option<MsgMenuChoice> = None;

    let (_, menu_resp) = ui
        .overlay(Place::At(clamped_x, clamped_y))
        .w(menu_w)
        .max_h(menu_max_h)
        .p(4)
        .bg(theme.popover)
        .border(1, theme.border)
        .rounded(8)
        .shadow_md()
        .overflow_hidden()
        .children_with_response(|ui| {
            ui.scroll()
                .w_fill()
                .max_h((menu_max_h - 10.0).max(140.0))
                .scrollbar(Scrollbar::Hover)
                .children(|ui| {
                    if selected_text.is_some()
                        && menu_item_row_enabled(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            Some(UiIcon::Copy),
                            tr(lang, "Copy selected text", "Копировать выделенный текст"),
                            false,
                            true,
                        )
                        .clicked()
                    {
                        chosen = Some(MsgMenuChoice::CopySelectedText);
                    }
                    let items: &[(Option<UiIcon>, &str, bool, bool, MsgMenuChoice)] = &[
                        (
                            Some(UiIcon::Reply),
                            tr(lang, "Reply", "Ответить"),
                            false,
                            true,
                            MsgMenuChoice::Reply,
                        ),
                        (
                            Some(UiIcon::Copy),
                            tr(lang, "Copy message", "Скопировать сообщение"),
                            false,
                            true,
                            MsgMenuChoice::CopyMessage,
                        ),
                        (
                            Some(UiIcon::Copy),
                            tr(lang, "Copy full message", "Скопировать сообщение целиком"),
                            false,
                            true,
                            MsgMenuChoice::CopyFullMessage,
                        ),
                        (
                            Some(UiIcon::Copy),
                            tr(lang, "Copy message ID", "Скопировать ID сообщения"),
                            false,
                            true,
                            MsgMenuChoice::CopyId,
                        ),
                        (
                            Some(UiIcon::Copy),
                            tr(lang, "Copy timestamp (ISO)", "Скопировать время (ISO)"),
                            false,
                            true,
                            MsgMenuChoice::CopyTimestamp,
                        ),
                        (
                            Some(UiIcon::Copy),
                            tr(lang, "Copy message JSON", "Скопировать JSON сообщения"),
                            false,
                            true,
                            MsgMenuChoice::CopyJson,
                        ),
                        (
                            Some(UiIcon::Copy),
                            tr(lang, "Copy username", "Скопировать имя пользователя"),
                            false,
                            true,
                            MsgMenuChoice::CopyUsername,
                        ),
                        (
                            Some(UiIcon::Copy),
                            tr(lang, "Copy user ID", "Скопировать ID пользователя"),
                            false,
                            !msg_uid.is_empty(),
                            MsgMenuChoice::CopyUserId,
                        ),
                        (
                            Some(UiIcon::Users),
                            tr(lang, "Open user card", "Открыть карточку пользователя"),
                            false,
                            true,
                            MsgMenuChoice::OpenUserCard,
                        ),
                        (
                            Some(UiIcon::Search),
                            tr(
                                lang,
                                "Find messages from user",
                                "Найти сообщения пользователя",
                            ),
                            false,
                            true,
                            MsgMenuChoice::FindUserMessages,
                        ),
                        (
                            Some(UiIcon::Globe),
                            tr(lang, "Translate message", "Перевести сообщение"),
                            false,
                            true,
                            MsgMenuChoice::Translate,
                        ),
                        (
                            Some(UiIcon::Chat),
                            tr(lang, "Mention user", "Упомянуть пользователя"),
                            false,
                            true,
                            MsgMenuChoice::MentionUser,
                        ),
                        (
                            Some(UiIcon::Plus),
                            tr(lang, "Open channel tab", "Открыть вкладку канала"),
                            false,
                            true,
                            MsgMenuChoice::GoToChannel,
                        ),
                        (
                            Some(UiIcon::ExternalLink),
                            tr(lang, "Open stream in browser", "Открыть стрим в браузере"),
                            false,
                            true,
                            MsgMenuChoice::OpenStream,
                        ),
                        (
                            Some(UiIcon::Trash),
                            tr(lang, "Delete message", "Удалить сообщение"),
                            true,
                            can_moderate,
                            MsgMenuChoice::DeleteMessage,
                        ),
                        (
                            Some(UiIcon::Clock),
                            tr(lang, "Timeout 1m", "Тайм-аут 1 мин"),
                            false,
                            can_moderate,
                            MsgMenuChoice::Timeout(60),
                        ),
                        (
                            Some(UiIcon::Clock),
                            tr(lang, "Timeout 5m", "Тайм-аут 5 мин"),
                            false,
                            can_moderate,
                            MsgMenuChoice::Timeout(300),
                        ),
                        (
                            Some(UiIcon::Clock),
                            tr(lang, "Timeout 10m", "Тайм-аут 10 мин"),
                            false,
                            can_moderate,
                            MsgMenuChoice::Timeout(600),
                        ),
                        (
                            Some(UiIcon::Clock),
                            tr(lang, "Timeout 1h", "Тайм-аут 1 ч"),
                            false,
                            can_moderate,
                            MsgMenuChoice::Timeout(3600),
                        ),
                        (
                            Some(UiIcon::Ban),
                            tr(lang, "Ban user", "Забанить пользователя"),
                            true,
                            can_moderate,
                            MsgMenuChoice::Ban,
                        ),
                        (
                            Some(UiIcon::Eye),
                            if is_ignored {
                                tr(lang, "Unignore user", "Убрать из игнора")
                            } else {
                                tr(lang, "Ignore user", "Игнорировать пользователя")
                            },
                            !is_ignored,
                            true,
                            MsgMenuChoice::ToggleIgnoreUser,
                        ),
                        (
                            Some(UiIcon::Star),
                            tr(lang, "Highlight user", "Подсветить пользователя"),
                            false,
                            true,
                            MsgMenuChoice::HighlightUser,
                        ),
                        (
                            Some(UiIcon::Ban),
                            tr(lang, "Block on Twitch", "Заблокировать на Twitch"),
                            true,
                            msg_plat == Platform::Twitch && can_moderate && !msg_uid.is_empty(),
                            MsgMenuChoice::BlockUser,
                        ),
                        (
                            Some(UiIcon::Pin),
                            tr(lang, "Pin message", "Закрепить сообщение"),
                            false,
                            msg_plat == Platform::Twitch
                                && runtime.twitch_web_or_points_session().is_some(),
                            MsgMenuChoice::PinMessage,
                        ),
                    ];
                    let menu_custom_cmds: Vec<(String, String)> = runtime
                        .prefs
                        .custom_commands
                        .iter()
                        .filter(|c| {
                            c.show_in_message_menu
                                && c.platform.is_none_or(|p| p == msg_plat)
                                && c.channel
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .is_none_or(|ch| {
                                        msg_plat
                                            .normalize_channel_id(ch)
                                            .eq_ignore_ascii_case(&target.message.channel_id)
                                    })
                        })
                        .map(|c| (c.name.clone(), c.template.clone()))
                        .collect();
                    for (idx, (icon, label, danger, enabled, choice)) in items.iter().enumerate() {
                        if idx == 14 || idx == 20 {
                            ui.row()
                                .my(3)
                                .w_fill()
                                .children(|ui| hairline_h(ui, theme.border));
                        }
                        if menu_item_row_enabled(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            *icon,
                            label,
                            *danger,
                            *enabled,
                        )
                        .clicked()
                            && *enabled
                        {
                            chosen = Some(choice.clone());
                        }
                    }
                    if !menu_custom_cmds.is_empty() {
                        ui.row()
                            .my(3)
                            .w_fill()
                            .children(|ui| hairline_h(ui, theme.border));
                        for (cname, template) in menu_custom_cmds {
                            let label = format!("/{}", cname.trim_start_matches('/'));
                            if menu_item_row_enabled(
                                ui,
                                &mut runtime.icon_cache,
                                &theme,
                                Some(UiIcon::Chat),
                                &label,
                                false,
                                true,
                            )
                            .clicked()
                            {
                                chosen = Some(MsgMenuChoice::RunCustomCommand(template));
                            }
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
            MsgMenuChoice::CopySelectedText => {
                if let Some(sel) = selected_text {
                    ui.copy_text(&sel);
                    runtime.push_toast(
                        tr(lang, "Copied selected text", "Выделенный текст скопирован").to_string(),
                        false,
                    );
                }
            }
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
                runtime.push_toast(
                    tr(lang, "Copied message", "Сообщение скопировано").to_string(),
                    false,
                );
            }
            MsgMenuChoice::CopyFullMessage => {
                let iso = chrono::DateTime::from_timestamp_millis(msg.timestamp_ms)
                    .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
                    .unwrap_or_else(|| {
                        format_timestamp(
                            msg.timestamp_ms,
                            runtime.prefs.app_settings.timestamp_format,
                        )
                    });
                let full = format!(
                    "[{iso}] #{} {}: {}",
                    msg.channel_id, msg.author.display_name, msg.text
                );
                ui.copy_text(&full);
                runtime.push_toast(
                    tr(lang, "Copied full message", "Полное сообщение скопировано").to_string(),
                    false,
                );
            }
            MsgMenuChoice::CopyId => {
                ui.copy_text(&msg.id);
                runtime.push_toast(
                    tr(lang, "Copied message ID", "ID сообщения скопирован").to_string(),
                    false,
                );
            }
            MsgMenuChoice::CopyTimestamp => {
                let iso = chrono::DateTime::from_timestamp_millis(msg.timestamp_ms)
                    .map(|dt| dt.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
                    .unwrap_or_else(|| msg.timestamp_ms.to_string());
                ui.copy_text(&iso);
                runtime.push_toast(
                    tr(lang, "Copied timestamp", "Время скопировано").to_string(),
                    false,
                );
            }
            MsgMenuChoice::CopyJson => {
                if let Ok(json) = serde_json::to_string_pretty(&msg) {
                    ui.copy_text(&json);
                    runtime.push_toast(
                        tr(lang, "Copied message JSON", "JSON сообщения скопирован").to_string(),
                        false,
                    );
                }
            }
            MsgMenuChoice::CopyUsername => {
                ui.copy_text(&uname);
                runtime.push_toast(format!("Copied @{uname}"), false);
            }
            MsgMenuChoice::CopyUserId => {
                ui.copy_text(&msg.author.id);
                runtime.push_toast(
                    tr(lang, "Copied user ID", "ID пользователя скопирован").to_string(),
                    false,
                );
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
            MsgMenuChoice::FindUserMessages => {
                let pane = ui_state.pane_mut(&target.pane_id);
                pane.search_open = true;
                pane.update_search_query(format!("from:\"{uname}\""));
                pane.focus_search_next = true;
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
            MsgMenuChoice::ToggleIgnoreUser => {
                if is_ignored {
                    runtime.prefs.chat_rules.ignores.retain(|r| {
                        !(r.target == IgnoreTarget::User
                            && r.platform.is_none_or(|p| p == msg.platform)
                            && ((!msg.author.id.is_empty()
                                && r.user_id.as_deref() == Some(msg.author.id.as_str()))
                                || r.pattern.eq_ignore_ascii_case(&uname)))
                    });
                    let _ = runtime
                        .settings_store
                        .save_chat_rules(&runtime.prefs.chat_rules);
                    runtime.rebuild_rules_engine();
                    runtime.push_toast(format!("Unignored user @{uname}"), false);
                } else {
                    runtime.add_quick_ignore_user(msg.platform, &msg.author.id, &uname);
                }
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
            MsgMenuChoice::BlockUser => {
                runtime.send_chat_message(
                    target.pane_id.clone(),
                    Platform::Twitch,
                    msg.channel_id.clone(),
                    format!("/block {uname}"),
                    None,
                    None,
                    None,
                    false,
                );
            }
            MsgMenuChoice::PinMessage => {
                if let (Some(sess), Ok(gql), Some(creds)) = (
                    runtime.twitch_web_or_points_session(),
                    runtime.twitch_gql_client(),
                    runtime.twitch_helix_credentials(),
                ) {
                    let helix = runtime.coordinator.helix().clone();
                    let slug = msg.channel_id.clone();
                    let mid = msg.id.clone();
                    runtime.tokio_rt.spawn(async move {
                        if let Ok(bid) = helix.resolve_user_id(&creds, &slug).await {
                            let _ = gql
                                .pin_chat_message_with_duration(&sess, &bid, &mid, Some(1200))
                                .await;
                        }
                    });
                    runtime.refresh_pinned_messages_now();
                    runtime.push_toast(
                        tr(lang, "Pinned message", "Сообщение закреплено").to_string(),
                        false,
                    );
                }
            }
            MsgMenuChoice::RunCustomCommand(template) => {
                let sender = runtime
                    .active_accounts
                    .get(&msg.platform)
                    .map(|a| a.username.clone())
                    .unwrap_or_default();
                let expanded = crate::domain::render_custom_command_template(
                    &template,
                    &uname,
                    &msg.channel_id,
                    &sender,
                    Some(&uname),
                );
                if !expanded.is_empty() {
                    runtime.send_chat_message(
                        target.pane_id.clone(),
                        msg.platform,
                        msg.channel_id.clone(),
                        expanded,
                        None,
                        None,
                        None,
                        false,
                    );
                }
            }
        }
    }

    if close {
        ui_state.message_menu = None;
    }
}

#[derive(Clone)]
enum MsgMenuChoice {
    CopySelectedText,
    Reply,
    CopyMessage,
    CopyFullMessage,
    CopyId,
    CopyTimestamp,
    CopyJson,
    CopyUsername,
    CopyUserId,
    OpenUserCard,
    FindUserMessages,
    Translate,
    MentionUser,
    GoToChannel,
    OpenStream,
    DeleteMessage,
    Timeout(u32),
    Ban,
    ToggleIgnoreUser,
    HighlightUser,
    BlockUser,
    PinMessage,
    RunCustomCommand(String),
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
    let open_ids = &runtime.prefs.chat_tabs.open_ids;
    let tab_pos = open_ids.iter().position(|id| id == &ctx.tab_id);
    let can_move_left = !is_locked && tab_pos.is_some_and(|p| p > 0);
    let can_move_right = !is_locked && tab_pos.is_some_and(|p| p + 1 < open_ids.len());
    let can_close = !is_locked;

    let (win_w, win_h) = ui.window_size();
    let menu_w = 210.0;
    let menu_h = 210.0;
    let clamped_x = ctx.anchor_x.clamp(8.0, (win_w - menu_w - 8.0).max(8.0));
    let clamped_y = ctx.anchor_y.clamp(8.0, (win_h - menu_h - 8.0).max(8.0));

    let mut close = ui.take_key(Key::Escape);
    let mut act: Option<TabMenuAction> = None;

    let (_, resp) = ui
        .overlay(Place::At(clamped_x, clamped_y))
        .w(menu_w)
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
            if menu_item_row_enabled(
                ui,
                &mut runtime.icon_cache,
                &theme,
                Some(UiIcon::ChevronLeft),
                tr(lang, "Move left", "Переместить влево"),
                false,
                can_move_left,
            )
            .clicked()
                && can_move_left
            {
                act = Some(TabMenuAction::MoveLeft);
            }
            if menu_item_row_enabled(
                ui,
                &mut runtime.icon_cache,
                &theme,
                Some(UiIcon::ChevronRight),
                tr(lang, "Move right", "Переместить вправо"),
                false,
                can_move_right,
            )
            .clicked()
                && can_move_right
            {
                act = Some(TabMenuAction::MoveRight);
            }
            ui.row()
                .my(3)
                .w_fill()
                .children(|ui| hairline_h(ui, theme.border));
            if menu_item_row_enabled(
                ui,
                &mut runtime.icon_cache,
                &theme,
                Some(UiIcon::Close),
                tr(lang, "Close tab", "Закрыть вкладку"),
                true,
                can_close,
            )
            .clicked()
                && can_close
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
        ModalKind::FeedSources {
            panel_id,
            split_direction,
        } => render_feed_sources_modal(ui, runtime, ui_state, &panel_id, split_direction),
        ModalKind::Chatters {
            platform,
            channel_id,
        } => render_chatters_dialog(ui, runtime, ui_state, platform, &channel_id),
        ModalKind::TwitchActivities { channel_id } => {
            render_twitch_activities_panel(ui, runtime, ui_state, &channel_id)
        }
        ModalKind::Whispers => render_whisper_conversations_dialog(ui, runtime, ui_state),
        ModalKind::Diagnostics => render_diagnostics_modal(ui, runtime, ui_state),
        ModalKind::Changelog { version, notes } => {
            crate::ui::drawers_modals::render_changelog_modal(
                ui, runtime, ui_state, &version, &notes,
            )
        }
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
        runtime.cancel_twitch_auth();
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
                let r = form_input_autofocus(
                    ui,
                    &theme,
                    &mut ui_state.tab_rename_title,
                    tr(lang, "Tab name…", "Название вкладки…"),
                    &mut ui_state.focus_modal_input_next,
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
    let mut confirm = ui.take_key(Key::Enter);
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
