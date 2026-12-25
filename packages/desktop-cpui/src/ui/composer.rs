use cpui::{Align, Color, CursorIcon, Key, Place, Response, Side, Ui};

use crate::assets::UiIcon;
use crate::domain::{
    LocalCommandName, MentionCandidate, parse_composer_command, parse_token,
    rank_bare_tab_completions, reconcile_bare_tab_cycle, replace_token, step_bare_tab_completion,
};
use crate::i18n::tr;
use crate::model::{Account, Language, PanelContent, Platform};
use crate::runtime::{AppRuntime, HOME_TAB_ID};
use crate::ui::autocomplete::{build_autocomplete_suggestions, render_autocomplete_popup};
use crate::ui::drawers_modals::{
    handle_composer_clipboard_image, render_channel_points_control,
    render_composer_image_upload_bar, render_rewards_popup,
};
use crate::ui::emote_picker::render_emote_picker;
use crate::ui::pane_header::resolve_panel_channel;
use crate::ui::state::{ModalKind, UiState};
use crate::ui::widgets::{
    avatar_circle, clicked_outside_rects, hairline_h, hairline_v, menu_item_row, platform_icon,
    ui_icon,
};

/// Renders the pane's `ChatInput` composer, optional Reply Preview bar, left `ChatAccountControl`
/// (with sender account picker popover), `EmotePicker`, and `AutocompletePopup`.
pub fn render_composer(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    content: &PanelContent,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let is_home = matches!(content, PanelContent::Main);
    let (watched_ch, buffer_key, pane_account_id) = resolve_panel_channel(runtime, content);

    // Resolve target platform, channel slug, and active sender account.
    let (target_platform, target_channel_slug, watched_id) = if let Some(wc) = &watched_ch {
        (wc.platform, wc.channel_slug.clone(), Some(wc.id.clone()))
    } else if is_home {
        let preferred = ui_state.pane_mut(panel_id).home_send_platform;
        let active_plat = if runtime.active_accounts.contains_key(&preferred) {
            preferred
        } else {
            runtime
                .active_accounts
                .keys()
                .next()
                .copied()
                .unwrap_or(Platform::Twitch)
        };
        let slug = runtime
            .saved_home_channels
            .get(&active_plat)
            .and_then(|v| v.first().cloned())
            .or_else(|| {
                runtime
                    .active_accounts
                    .get(&active_plat)
                    .map(|a| a.username.clone())
            })
            .unwrap_or_default();
        (active_plat, slug, None)
    } else {
        (Platform::Twitch, String::new(), None)
    };

    let sender_account = runtime.resolve_pane_sender(
        target_platform,
        pane_account_id.as_deref(),
        watched_id.as_deref(),
    );
    let can_send = sender_account.is_some() && !target_channel_slug.is_empty();
    let show_target_rail = watched_ch.is_some() || !runtime.active_accounts.is_empty();

    // Build autocomplete suggestions for current draft BEFORE rendering input so Up/Down/Tab/Enter
    // can intercept keys cleanly.
    let current_draft = ui_state.pane_mut(panel_id).composer.text.clone();
    let parsed_tok = parse_token(&current_draft);
    let suggestions = build_autocomplete_suggestions(
        runtime,
        &current_draft,
        target_platform,
        &target_channel_slug,
        buffer_key.as_deref().unwrap_or(HOME_TAB_ID),
        sender_account.as_ref().map(|a| a.platform_user_id.as_str()),
    );
    let has_suggestions = !suggestions.is_empty();

    let was_focused = ui.local((panel_id, "composer_focused"), || false);
    let mut trigger_submit = false;
    let mut keep_input_on_send = false;
    let mut apply_autocomplete_idx: Option<usize> = None;
    let mut do_bare_tab: Option<i8> = None;
    let mut history_step: Option<i8> = None;
    let mut cancel_reply = false;
    let mut toggle_emote_picker = false;
    let mut toggle_sender_menu = false;

    // Intercept special keys when this composer has focus.
    if was_focused {
        if has_suggestions {
            if ui.take_key(Key::Up) {
                let pane = ui_state.pane_mut(panel_id);
                let len = suggestions.len();
                pane.autocomplete_selected = (pane.autocomplete_selected + len - 1) % len;
            } else if ui.take_key(Key::Down) {
                let pane = ui_state.pane_mut(panel_id);
                pane.autocomplete_selected = (pane.autocomplete_selected + 1) % suggestions.len();
            } else if ui.take_key(Key::Tab) || ui.take_key(Key::Enter) {
                let idx = ui_state
                    .pane_mut(panel_id)
                    .autocomplete_selected
                    .min(suggestions.len().saturating_sub(1));
                apply_autocomplete_idx = Some(idx);
            } else if ui.take_key(Key::Escape) {
                ui_state.pane_mut(panel_id).autocomplete_selected = 0;
            }
        } else {
            if ui.take_key(Key::Up) {
                history_step = Some(-1);
            } else if ui.take_key(Key::Down) {
                history_step = Some(1);
            } else if ui.take_key(Key::Tab) {
                do_bare_tab = Some(if ui.input().shift { -1 } else { 1 });
            } else if ui.key_pressed(Key::Escape)
                && ui_state.pane_mut(panel_id).reply_target.is_some()
            {
                cancel_reply = true;
            }
        }
    }

    if let Some(idx) = apply_autocomplete_idx
        && let Some(chosen) = suggestions.get(idx)
    {
        let next = replace_token(&current_draft, chosen);
        let pane = ui_state.pane_mut(panel_id);
        pane.composer.edit(next);
        pane.autocomplete_selected = 0;
        pane.bare_tab_cycle = None;
    }

    if let Some(dir) = history_step {
        let pane = ui_state.pane_mut(panel_id);
        pane.composer.browse_history(dir);
        pane.bare_tab_cycle = None;
    }

    if let Some(dir) = do_bare_tab {
        let emote_catalog = runtime.cosmetics.merged_catalog(
            target_platform,
            &target_channel_slug,
            sender_account.as_ref().map(|a| a.platform_user_id.as_str()),
        );
        let emote_labels: Vec<&str> = emote_catalog.iter().map(|e| e.name.as_str()).collect();
        let mention_candidates =
            build_mention_candidates(runtime, buffer_key.as_deref().unwrap_or(HOME_TAB_ID));
        let pane = ui_state.pane_mut(panel_id);
        let draft_now = pane.composer.text.clone();
        if let Some((next_text, next_cycle)) =
            step_bare_tab_completion(&draft_now, dir, pane.bare_tab_cycle.as_ref(), |q| {
                rank_bare_tab_completions(&emote_labels, &mention_candidates, q)
            })
        {
            pane.composer.edit(next_text);
            pane.bare_tab_cycle = Some(next_cycle);
        }
    }

    let reply_preview = ui_state.pane_mut(panel_id).reply_target.clone();
    let emote_picker_open = ui_state.pane_mut(panel_id).emote_picker_open;
    let sender_menu_open = ui_state.pane_mut(panel_id).sender_menu_open;
    let composer_bg = theme
        .chat_input_background
        .unwrap_or(Color::hex(0x000000).alpha(0.0));
    let top_border_color = if was_focused {
        theme.link
    } else {
        theme.border
    };

    let mut input_resp_opt: Option<Response> = None;
    let mut emote_btn_resp_opt: Option<Response> = None;
    let mut points_btn_resp_opt: Option<Response> = None;
    let mut sender_btn_resp_opt: Option<Response> = None;
    let mut composer_frame_resp_opt: Option<Response> = None;

    let (_, composer_outer_resp) =
        ui.column()
            .w_fill()
            .bg(composer_bg)
            .children_with_response(|ui| {
                // 1px top border (`theme.link` when focused, `theme.border` idle)
                hairline_h(ui, top_border_color);

                // Optional ComposerImageUpload confirmation / progress / retry / deletion-link bar
                render_composer_image_upload_bar(ui, runtime, ui_state, panel_id);

                // Optional Reply Preview Bar (`ref-paused-reply-picker.png`)
                if let Some(reply) = &reply_preview {
                    ui.row()
                        .w_fill()
                        .py(5)
                        .pl(10)
                        .pr(8)
                        .gap(8)
                        .bg(theme.fill)
                        .items_center()
                        .children(|ui| {
                            ui_icon(ui, &mut runtime.icon_cache, UiIcon::Reply, 13.0, theme.link);
                            ui.text(format!(
                                "{}: {}",
                                match lang {
                                    Language::En => format!("Replying to {}", reply.author_name),
                                    Language::Ru => format!("Ответ для {}", reply.author_name),
                                },
                                reply.text_preview
                            ))
                            .text_size(12)
                            .text_color(theme.text2)
                            .truncate()
                            .w_fill();
                            let (_, close_r) = ui
                                .row()
                                .size(20, 20)
                                .rounded(4)
                                .center()
                                .hover(|s| s.bg(theme.fill_hover))
                                .children_with_response(|ui| {
                                    ui_icon(
                                        ui,
                                        &mut runtime.icon_cache,
                                        UiIcon::Close,
                                        16.0,
                                        theme.text2,
                                    );
                                });
                            if close_r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if close_r.clicked() {
                                cancel_reply = true;
                            }
                        });
                    hairline_h(ui, theme.divider);
                }

                // Main composer input row
                let pad_left = if show_target_rail { 6 } else { 12 };
                let (_, frame_resp) = ui
                    .row()
                    .w_fill()
                    .py(4)
                    .pl(pad_left)
                    .pr(6)
                    .gap(6)
                    .items_center()
                    .children_with_response(|ui| {
                        // Left Target Rail (`ChatAccountControl`)
                        if show_target_rail {
                            ui.row().gap(5).pr(5).items_center().children(|ui| {
                                let plat_color =
                                    theme.platform_colors.for_platform(target_platform);
                                let (_, acc_btn) = ui
                                    .stack()
                                    .size(26, 28)
                                    .rounded(5)
                                    .bg(plat_color.alpha(0.16))
                                    .hover(|s| s.bg(plat_color.alpha(0.26)))
                                    .center()
                                    .children_with_response(|ui| {
                                        platform_icon(
                                            ui,
                                            &mut runtime.icon_cache,
                                            &theme,
                                            target_platform,
                                            14.0,
                                        );
                                        if let Some(acc) = &sender_account {
                                            ui.row()
                                                .absolute()
                                                .right(0)
                                                .bottom(1)
                                                .rounded_full()
                                                .border(1, theme.bg)
                                                .children(|ui| {
                                                    let rt_handle = runtime.tokio_rt.handle();
                                                    avatar_circle(
                                                        ui,
                                                        &mut runtime.image_cache,
                                                        Some(rt_handle),
                                                        acc.avatar_url.as_deref(),
                                                        &acc.display_name,
                                                        None,
                                                        12.0,
                                                    );
                                                });
                                        }
                                    });
                                if acc_btn.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                let tip = match (&sender_account, lang) {
                                    (Some(acc), Language::En) => format!(
                                        "Sending as @{} ({})",
                                        acc.username,
                                        target_platform.display_name()
                                    ),
                                    (Some(acc), Language::Ru) => format!(
                                        "Отправка от @{} ({})",
                                        acc.username,
                                        target_platform.display_name()
                                    ),
                                    (None, Language::En) => format!(
                                        "Read-only on {} (click to choose account)",
                                        target_platform.display_name()
                                    ),
                                    (None, Language::Ru) => format!(
                                        "Только чтение ({}) — выберите аккаунт",
                                        target_platform.display_name()
                                    ),
                                };
                                ui.tooltip(&acc_btn, tip);
                                if acc_btn.clicked() {
                                    toggle_sender_menu = true;
                                }
                                sender_btn_resp_opt = Some(acc_btn);

                                hairline_v(ui, 28.0, theme.border);
                            });
                        }

                        // Unframed native text_input
                        let pane = ui_state.pane_mut(panel_id);
                        let mut input_wrap = ui.row().w_fill().min_w(48).items_center();
                        if !can_send {
                            input_wrap = input_wrap.opacity(0.4);
                        }
                        input_wrap.children(|ui| {
                            let placeholder = if can_send || runtime.accounts.is_empty() {
                                tr(lang, "Send a message…", "Написать сообщение…")
                            } else {
                                tr(
                                    lang,
                                    "Sign in to send messages…",
                                    "Войдите, чтобы отправлять сообщения…",
                                )
                            };
                            let r = ui
                                .text_input(&mut pane.composer.text)
                                .placeholder(placeholder)
                                .max_length(500)
                                .small()
                                .unframed()
                                .w_fill()
                                .response();
                            input_resp_opt = Some(r);
                        });

                        // Optional ChannelPointsControl button next to smile on Twitch
                        if target_platform == Platform::Twitch && !target_channel_slug.is_empty() {
                            points_btn_resp_opt = render_channel_points_control(
                                ui,
                                runtime,
                                ui_state,
                                panel_id,
                                &target_channel_slug,
                            );
                        }

                        // Emote Picker button (`28x28`, `smile` 16px)
                        let emote_bg = if emote_picker_open {
                            theme.accent.tint15
                        } else {
                            Color::hex(0x000000).alpha(0.0)
                        };
                        let emote_fg = if emote_picker_open {
                            theme.link
                        } else {
                            theme.text2
                        };
                        let mut emote_box = ui
                            .row()
                            .size(28, 28)
                            .rounded(5)
                            .bg(emote_bg)
                            .center()
                            .hover(|s| s.bg(theme.fill_hover));
                        if !can_send {
                            emote_box = emote_box.opacity(0.35);
                        }
                        let (_, emote_btn) = emote_box.children_with_response(|ui| {
                            ui_icon(ui, &mut runtime.icon_cache, UiIcon::Smile, 16.0, emote_fg);
                        });
                        if emote_btn.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        ui.tooltip(&emote_btn, tr(lang, "Emotes", "Эмоуты"));
                        if emote_btn.clicked() {
                            toggle_emote_picker = true;
                        }
                        emote_btn_resp_opt = Some(emote_btn);

                        // Send button (`28x28`, `send` 15px)
                        let has_text = !ui_state.pane_mut(panel_id).composer.text.trim().is_empty();
                        let send_enabled = can_send && has_text;
                        let send_fg = if send_enabled {
                            theme.accent.primary
                        } else {
                            theme.text2
                        };
                        let mut send_box = ui.row().size(28, 28).rounded(6).center();
                        if send_enabled {
                            send_box = send_box.hover(|s| s.bg(theme.fill_hover));
                        } else {
                            send_box = send_box.opacity(0.45);
                        }
                        let (_, send_btn) = send_box.children_with_response(|ui| {
                            ui_icon(ui, &mut runtime.icon_cache, UiIcon::Send, 15.0, send_fg);
                        });
                        if send_enabled && send_btn.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        ui.tooltip(
                            &send_btn,
                            tr(lang, "Send message (Enter)", "Отправить сообщение (Enter)"),
                        );
                        if send_enabled && send_btn.clicked() {
                            trigger_submit = true;
                        }
                    });
                composer_frame_resp_opt = Some(frame_resp);
            });

    // Apply pending programmatic focus / insertion / paste / submit handling on `input_resp`.
    if let Some(input_resp) = &input_resp_opt {
        let focused_now = input_resp.focused();
        ui.local_mut(
            (panel_id, "composer_focused"),
            || false,
            |slot| *slot = focused_now,
        );

        let pane = ui_state.pane_mut(panel_id);
        if pane.focus_composer_next {
            pane.focus_composer_next = false;
            ui.focus(input_resp);
        }

        if let Some(insert) = pane.pending_insert_text.take() {
            if let Some(sel) = ui.text_selection(input_resp) {
                ui.replace_text(input_resp, sel.range(), &insert);
            } else {
                if !pane.composer.text.is_empty() && !pane.composer.text.ends_with(' ') {
                    pane.composer.text.push(' ');
                }
                pane.composer.text.push_str(&insert);
            }
            ui.focus(input_resp);
        }

        if input_resp.changed() {
            let current = pane.composer.text.clone();
            pane.bare_tab_cycle = reconcile_bare_tab_cycle(pane.bare_tab_cycle.take(), &current);
            pane.autocomplete_selected = 0;
        }

        if input_resp.pasted()
            && let Some(clip_img) = ui.clipboard_image()
        {
            handle_composer_clipboard_image(runtime, ui_state, panel_id, clip_img.png().to_vec());
        }

        if input_resp.submitted() {
            trigger_submit = true;
            keep_input_on_send = ui.input().command;
        }
    }

    if cancel_reply {
        ui_state.pane_mut(panel_id).reply_target = None;
    }
    if toggle_emote_picker {
        let pane = ui_state.pane_mut(panel_id);
        pane.emote_picker_open = !pane.emote_picker_open;
        if pane.emote_picker_open {
            pane.sender_menu_open = false;
        }
    }
    if toggle_sender_menu {
        let pane = ui_state.pane_mut(panel_id);
        pane.sender_menu_open = !pane.sender_menu_open;
        if pane.sender_menu_open {
            pane.emote_picker_open = false;
        }
    }

    // Handle Enter / Send dispatch (local slash commands OR live platform send).
    if trigger_submit {
        let (draft, reply_id) = {
            let pane = ui_state.pane_mut(panel_id);
            (
                pane.composer.text.trim().to_string(),
                pane.reply_target.as_ref().map(|r| r.message_id.clone()),
            )
        };
        if !draft.is_empty() {
            if let Some(local_cmd) = parse_composer_command(&draft) {
                execute_local_command(
                    ui,
                    runtime,
                    ui_state,
                    panel_id,
                    buffer_key.as_deref(),
                    target_platform,
                    &target_channel_slug,
                    local_cmd.name,
                );
                let pane = ui_state.pane_mut(panel_id);
                pane.composer
                    .complete_send(&draft, keep_input_on_send, true);
                pane.reply_target = None;
            } else if let Some(rest) = draft.strip_prefix("/user ") {
                let target_user = rest.trim().trim_start_matches('@').to_string();
                if !target_user.is_empty() {
                    ui_state.modal = ModalKind::UserCard {
                        platform: target_platform,
                        user_id: String::new(),
                        username: target_user.clone(),
                        display_name: target_user,
                        channel_id: target_channel_slug.clone(),
                    };
                }
                ui_state.pane_mut(panel_id).composer.complete_send(
                    &draft,
                    keep_input_on_send,
                    true,
                );
            } else if can_send {
                runtime.send_chat_message(
                    panel_id.to_string(),
                    target_platform,
                    target_channel_slug.clone(),
                    draft.clone(),
                    reply_id,
                    pane_account_id.clone(),
                    watched_id.clone(),
                    keep_input_on_send,
                );
                ui_state.pane_mut(panel_id).reply_target = None;
            } else {
                runtime.push_toast(
                    format!(
                        "Sign in to {} in Platforms to send messages",
                        target_platform.display_name()
                    ),
                    true,
                );
            }
        }
    }

    // Render Autocomplete popup above composer when active & suggestions non-empty.
    if parsed_tok.mode.is_some()
        && has_suggestions
        && let Some(frame_resp) = &composer_frame_resp_opt
        && let Some(clicked_idx) =
            render_autocomplete_popup(ui, runtime, ui_state, panel_id, frame_resp, &suggestions)
        && let Some(chosen) = suggestions.get(clicked_idx)
    {
        let next = replace_token(&ui_state.pane_mut(panel_id).composer.text, chosen);
        let pane = ui_state.pane_mut(panel_id);
        pane.composer.edit(next);
        pane.autocomplete_selected = 0;
        pane.focus_composer_next = true;
    }

    // Render EmotePicker overlay anchored 8px above the composer top edge (`Side::Top, Align::End`).
    if ui_state.pane_mut(panel_id).emote_picker_open
        && let Some(emote_btn) = &emote_btn_resp_opt
    {
        render_emote_picker(
            ui,
            runtime,
            ui_state,
            panel_id,
            &composer_outer_resp,
            emote_btn,
            target_platform,
            &target_channel_slug,
            sender_account.as_ref().map(|a| a.platform_user_id.as_str()),
        );
    }

    // Render RewardsPopup overlay anchored to the channel points control button (`344px`).
    if ui_state.pane_mut(panel_id).rewards_popup_open
        && let Some(points_btn) = &points_btn_resp_opt
    {
        render_rewards_popup(
            ui,
            runtime,
            ui_state,
            panel_id,
            points_btn,
            &target_channel_slug,
        );
    }

    // Render Sender Account Picker popover anchored to the left platform button.
    if sender_menu_open && let Some(sender_btn) = &sender_btn_resp_opt {
        render_sender_account_popover(
            ui,
            runtime,
            ui_state,
            panel_id,
            sender_btn,
            is_home,
            target_platform,
            pane_account_id.as_deref(),
        );
    }
}

pub fn build_mention_candidates(runtime: &AppRuntime, buffer_key: &str) -> Vec<MentionCandidate> {
    runtime
        .recent_authors
        .get(buffer_key)
        .map(|list| {
            list.iter()
                .rev()
                .map(|a| {
                    let insert = a
                        .username
                        .clone()
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| a.display_name.clone());
                    let alias = runtime
                        .user_aliases
                        .get(&(a.platform, a.user_id.clone()))
                        .cloned();
                    MentionCandidate {
                        platform: a.platform,
                        platform_user_id: a.user_id.clone(),
                        display_name: a.display_name.clone(),
                        insert_label: insert,
                        username: a.username.clone(),
                        color: a.color.clone(),
                        avatar_url: a.avatar_url.clone(),
                        current_alias: alias,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn execute_local_command(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    buffer_key: Option<&str>,
    platform: Platform,
    channel_slug: &str,
    cmd: LocalCommandName,
) {
    match cmd {
        LocalCommandName::ClearMessages => {
            if let Some(key) = buffer_key {
                runtime.clear_buffer(key);
            }
        }
        LocalCommandName::Copy => {
            if let Some(key) = buffer_key
                && let Some(last) = runtime.channel_messages.get(key).and_then(|d| d.back())
            {
                ui.copy_text(&last.message.text);
                runtime.push_toast("Copied latest message".to_string(), false);
            }
        }
        LocalCommandName::Pause => {
            ui_state.pane_mut(panel_id).manual_paused = true;
        }
        LocalCommandName::Resume => {
            let p = ui_state.pane_mut(panel_id);
            p.manual_paused = false;
            p.scroll_paused = false;
            p.missed_while_paused = 0;
            p.scroll_to_end_next = true;
        }
        LocalCommandName::Mentions => {
            let p = ui_state.pane_mut(panel_id);
            p.mentions_only = !p.mentions_only;
        }
        LocalCommandName::Search => {
            let p = ui_state.pane_mut(panel_id);
            p.search_open = !p.search_open;
        }
        LocalCommandName::TwirReload | LocalCommandName::JeetbotReload => {
            if !channel_slug.is_empty() {
                runtime.reload_channel_emotes(platform, channel_slug);
                runtime.push_toast("Reloading channel bot commands & emotes".to_string(), false);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_sender_account_popover(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    anchor: &Response,
    is_home: bool,
    platform: Platform,
    current_pane_account_id: Option<&str>,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let mut close = ui.key_pressed(Key::Escape);
    let mut pick_account: Option<Option<String>> = None;
    let mut pick_home_platform: Option<Platform> = None;

    let matching_accounts: Vec<Account> = runtime
        .accounts
        .iter()
        .filter(|a| is_home || a.platform == platform)
        .cloned()
        .collect();

    let place = Place::Anchored {
        anchor: anchor.rect(),
        side: Side::Top,
        align: Align::Start,
    };

    let (_, pop_resp) = ui
        .overlay_for(anchor, place)
        .min_w(210)
        .p(4)
        .bg(theme.popover)
        .border(1, theme.border)
        .rounded(8)
        .shadow_md()
        .children_with_response(|ui| {
            ui.row().px(8).py(5).children(|ui| {
                ui.text(if is_home {
                    tr(lang, "Send Target", "Канал отправки")
                } else {
                    tr(lang, "Sender Account", "Аккаунт отправки")
                })
                .text_size(11)
                .font_semibold()
                .text_color(theme.text2);
            });

            if !is_home {
                let is_default = current_pane_account_id.is_none();
                let label = if is_default {
                    tr(lang, "✓ Platform default", "✓ Аккаунт по умолчанию")
                } else {
                    tr(lang, "Platform default", "Аккаунт по умолчанию")
                };
                if menu_item_row(ui, &mut runtime.icon_cache, &theme, None, label, false).clicked()
                {
                    pick_account = Some(None);
                }
            }

            for acc in &matching_accounts {
                let selected = if is_home {
                    acc.platform == platform
                } else {
                    current_pane_account_id == Some(acc.id.as_str())
                };
                let label = if selected {
                    format!("✓ @{} ({})", acc.username, acc.platform.display_name())
                } else {
                    format!("@{} ({})", acc.username, acc.platform.display_name())
                };
                if menu_item_row(
                    ui,
                    &mut runtime.icon_cache,
                    &theme,
                    Some(UiIcon::for_platform(acc.platform)),
                    &label,
                    false,
                )
                .clicked()
                {
                    if is_home {
                        pick_home_platform = Some(acc.platform);
                    } else {
                        pick_account = Some(Some(acc.id.clone()));
                    }
                }
            }

            if matching_accounts.is_empty() {
                ui.row().px(10).py(6).children(|ui| {
                    ui.text(tr(
                        lang,
                        "No accounts signed in",
                        "Нет подключённых аккаунтов",
                    ))
                    .text_size(12)
                    .text_color(theme.text2);
                });
            }
        });

    if clicked_outside_rects(ui, &[pop_resp.rect(), anchor.rect()]) {
        close = true;
    }

    if let Some(acc_opt) = pick_account {
        runtime.set_pane_sender_account(panel_id, acc_opt);
        close = true;
    }
    if let Some(plat) = pick_home_platform {
        ui_state.pane_mut(panel_id).home_send_platform = plat;
        close = true;
    }
    if close {
        ui_state.pane_mut(panel_id).sender_menu_open = false;
    }
}
