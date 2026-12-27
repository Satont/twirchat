use cpui::{Align, Color, CursorIcon, Key, Place, Response, Side, Ui};

use crate::assets::UiIcon;
use crate::domain::{
    LocalCommandName, MentionCandidate, parse_composer_command, parse_token,
    rank_bare_tab_completions, reconcile_bare_tab_cycle, replace_token, step_bare_tab_completion,
};
use crate::i18n::tr;
use crate::model::{Account, Language, PanelContent, Platform, WatchedChannel};
use crate::runtime::{AppRuntime, HOME_TAB_ID, channel_buffer_key};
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

const HOME_PLATFORM_ORDER: [Platform; 4] = [
    Platform::Twitch,
    Platform::Kick,
    Platform::YouTube,
    Platform::VkPlay,
];

/// Resolves the target channel slug for `PanelContent::Main` ("My channels"):
/// prefers the signed-in `active_accounts` username first, falling back to `saved_home_channels`
/// only when no active account exists for that platform.
pub fn resolve_home_target_channel(runtime: &AppRuntime, platform: Platform) -> String {
    runtime
        .home_target_channel_for_platform(platform)
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// Resolves the active send targets `(Platform, channel_slug, watched_channel_id)` for a pane
/// (`Main` multi-target own channels, `Feed` selected source, or `Watched` channel).
pub fn resolve_pane_send_targets(
    runtime: &AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    content: &PanelContent,
) -> Vec<(Platform, String, Option<String>)> {
    match content {
        PanelContent::Main => {
            let reply_platform = ui_state
                .pane_mut(panel_id)
                .reply_target
                .as_ref()
                .and_then(|r| find_message_platform(runtime, &r.message_id));

            if let Some(rp) = reply_platform {
                let slug = resolve_home_target_channel(runtime, rp);
                if !slug.is_empty() && runtime.active_accounts.contains_key(&rp) {
                    return vec![(rp, slug, None)];
                }
                return Vec::new();
            }

            let mut out = Vec::new();
            for plat in HOME_PLATFORM_ORDER {
                if runtime.active_accounts.contains_key(&plat)
                    && !runtime.is_home_platform_disabled(plat)
                {
                    let slug = resolve_home_target_channel(runtime, plat);
                    if !slug.is_empty() {
                        out.push((plat, slug, None));
                    }
                }
            }
            out
        }
        PanelContent::Feed { sources } => {
            let selected_id = ui_state
                .pane_mut(panel_id)
                .composer
                .active_watched_channel_id
                .clone();
            let chosen = selected_id
                .as_deref()
                .and_then(|sid| sources.iter().find(|s| s.channel_id == sid))
                .or_else(|| sources.first())
                .and_then(|s| runtime.watched_channel_by_id(&s.channel_id).cloned());
            if let Some(wc) = chosen {
                vec![(wc.platform, wc.channel_slug, Some(wc.id))]
            } else {
                Vec::new()
            }
        }
        PanelContent::Watched { channel_id, .. } => {
            if let Some(wc) = runtime.watched_channel_by_id(channel_id).cloned() {
                vec![(wc.platform, wc.channel_slug, Some(wc.id))]
            } else {
                Vec::new()
            }
        }
        PanelContent::Empty => Vec::new(),
    }
}

fn find_message_platform(runtime: &AppRuntime, message_id: &str) -> Option<Platform> {
    if let Some(home_msgs) = runtime.channel_messages.get(HOME_TAB_ID)
        && let Some(row) = home_msgs.iter().rev().find(|r| r.message.id == message_id)
    {
        return Some(row.message.platform);
    }
    for deque in runtime.channel_messages.values() {
        if let Some(row) = deque.iter().rev().find(|r| r.message.id == message_id) {
            return Some(row.message.platform);
        }
    }
    None
}

/// Flattens multiline composer text (`\r?\n+` -> `" "`) and trims outer whitespace for wire send.
pub fn flatten_composer_message(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_newline_run = false;
    for ch in raw.chars() {
        if ch == '\r' || ch == '\n' {
            if !in_newline_run {
                out.push(' ');
                in_newline_run = true;
            }
        } else {
            in_newline_run = false;
            out.push(ch);
        }
    }
    out.trim().to_string()
}

fn platform_char_limit(platform: Platform) -> usize {
    match platform {
        Platform::YouTube => 200,
        _ => 500,
    }
}

/// Renders the pane's `ChatInput` composer, optional Reply Preview bar, left `ChatAccountControl`
/// (with sender account picker popover / Home multi-platform target chips / Feed target picker),
/// `EmotePicker`, and `AutocompletePopup`.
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
    let is_feed = matches!(content, PanelContent::Feed { .. });
    let modal_open = !matches!(ui_state.modal, ModalKind::None)
        || ui_state.dialogs_ui.image_preview_window.is_some();

    let (base_watched_ch, base_buffer_key, pane_account_id) =
        resolve_panel_channel(runtime, content);

    // Resolve Feed watched channel sources and active selection.
    let feed_channels: Vec<WatchedChannel> = if let PanelContent::Feed { sources } = content {
        sources
            .iter()
            .filter_map(|s| runtime.watched_channel_by_id(&s.channel_id).cloned())
            .collect()
    } else {
        Vec::new()
    };

    let selected_feed_ch: Option<WatchedChannel> = if is_feed {
        let cur_id = ui_state
            .pane_mut(panel_id)
            .composer
            .active_watched_channel_id
            .clone();
        let chosen = cur_id
            .as_deref()
            .and_then(|sid| feed_channels.iter().find(|wc| wc.id == sid).cloned())
            .or_else(|| feed_channels.first().cloned());
        if let Some(ref wc) = chosen {
            ui_state
                .pane_mut(panel_id)
                .composer
                .active_watched_channel_id = Some(wc.id.clone());
        }
        chosen
    } else {
        None
    };

    let watched_ch = if is_feed {
        selected_feed_ch.clone()
    } else {
        base_watched_ch
    };
    let buffer_key = if is_feed {
        selected_feed_ch
            .as_ref()
            .map(|wc| channel_buffer_key(wc.platform, &wc.buffer_channel_id()))
            .or(base_buffer_key)
    } else {
        base_buffer_key
    };

    let send_targets = resolve_pane_send_targets(runtime, ui_state, panel_id, content);

    // Resolve primary platform, channel slug, and active sender account for autocomplete / emotes / char limit.
    let (target_platform, target_channel_slug, watched_id) = if let Some(wc) = &watched_ch {
        (wc.platform, wc.channel_slug.clone(), Some(wc.id.clone()))
    } else if is_home {
        let primary_plat = send_targets.first().map(|(p, _, _)| *p).unwrap_or_else(|| {
            let preferred = ui_state.pane_mut(panel_id).home_send_platform;
            if runtime.active_accounts.contains_key(&preferred) {
                preferred
            } else {
                HOME_PLATFORM_ORDER
                    .into_iter()
                    .find(|p| runtime.active_accounts.contains_key(p))
                    .unwrap_or(Platform::Twitch)
            }
        });
        let slug = resolve_home_target_channel(runtime, primary_plat);
        (primary_plat, slug, None)
    } else {
        (Platform::Twitch, String::new(), None)
    };

    let sender_account = runtime.resolve_pane_sender(
        target_platform,
        pane_account_id.as_deref(),
        watched_id.as_deref(),
    );
    let plugin_can_send = watched_ch
        .as_ref()
        .and_then(|wc| wc.plugin_platform.as_deref())
        .is_some_and(|pp| runtime.plugin_transport_can_send(pp));
    let can_send = if is_home {
        !send_targets.is_empty()
    } else if target_platform == Platform::Plugin {
        plugin_can_send && !target_channel_slug.is_empty()
    } else {
        sender_account.is_some() && !target_channel_slug.is_empty()
    };

    let char_limit = if is_home && !send_targets.is_empty() {
        send_targets
            .iter()
            .map(|(p, _, _)| platform_char_limit(*p))
            .min()
            .unwrap_or(500)
    } else {
        platform_char_limit(target_platform)
    };

    let connected_home_platforms: Vec<Platform> = if is_home {
        HOME_PLATFORM_ORDER
            .into_iter()
            .filter(|p| runtime.active_accounts.contains_key(p))
            .collect()
    } else {
        Vec::new()
    };
    let show_home_chips = is_home && !connected_home_platforms.is_empty();
    let show_feed_picker = is_feed && !feed_channels.is_empty();
    let show_target_rail = show_home_chips
        || show_feed_picker
        || watched_ch.is_some()
        || !runtime.active_accounts.is_empty();

    // Build autocomplete suggestions for current draft BEFORE rendering input so Up/Down/Tab/Enter
    // can intercept keys cleanly. Suppress while browsing history or manually dismissed.
    let (current_draft, suppress_autocomplete, bot_filter) = {
        let pane = ui_state.pane_mut(panel_id);
        (
            pane.composer.text.clone(),
            pane.composer.history_index.is_some() || pane.autocomplete_dismissed || modal_open,
            pane.autocomplete_bot_filter,
        )
    };
    let parsed_tok = parse_token(&current_draft);
    let autocomplete_result = if suppress_autocomplete {
        crate::ui::autocomplete::AutocompleteSuggestionsResult::default()
    } else {
        build_autocomplete_suggestions(
            runtime,
            &current_draft,
            target_platform,
            &target_channel_slug,
            buffer_key.as_deref().unwrap_or(HOME_TAB_ID),
            sender_account.as_ref().map(|a| a.platform_user_id.as_str()),
            bot_filter,
        )
    };
    let suggestions = &autocomplete_result.suggestions;
    let has_suggestions = !suggestions.is_empty();

    let was_focused = ui.local((panel_id, "composer_focused"), || false);
    let mut trigger_submit = false;
    let mut keep_input_on_send = false;
    let mut focus_after_send_click = false;
    let mut apply_autocomplete_idx: Option<usize> = None;
    let mut do_bare_tab: Option<i8> = None;
    let mut history_step: Option<i8> = None;
    let mut cancel_reply = false;
    let mut toggle_emote_picker = false;
    let mut toggle_sender_menu = false;
    let mut toggle_feed_menu = false;
    let mut toggle_home_chip: Option<Platform> = None;

    // Intercept special keys when this composer has focus AND no modal is open.
    if was_focused && !modal_open {
        if has_suggestions {
            if ui.take_key(Key::Up) {
                let pane = ui_state.pane_mut(panel_id);
                let len = suggestions.len();
                pane.autocomplete_selected = (pane.autocomplete_selected + len - 1) % len;
            } else if ui.take_key(Key::Down) {
                let pane = ui_state.pane_mut(panel_id);
                pane.autocomplete_selected = (pane.autocomplete_selected + 1) % suggestions.len();
            } else if ui.take_key(Key::Tab) {
                if ui.input().shift {
                    let pane = ui_state.pane_mut(panel_id);
                    let len = suggestions.len();
                    pane.autocomplete_selected = (pane.autocomplete_selected + len - 1) % len;
                } else {
                    let idx = ui_state
                        .pane_mut(panel_id)
                        .autocomplete_selected
                        .min(suggestions.len().saturating_sub(1));
                    apply_autocomplete_idx = Some(idx);
                }
            } else if ui.take_key(Key::Enter) {
                let idx = ui_state
                    .pane_mut(panel_id)
                    .autocomplete_selected
                    .min(suggestions.len().saturating_sub(1));
                apply_autocomplete_idx = Some(idx);
            } else if ui.take_key(Key::Escape) {
                let pane = ui_state.pane_mut(panel_id);
                pane.autocomplete_dismissed = true;
                pane.autocomplete_selected = 0;
                pane.autocomplete_bot_filter = None;
            }
        } else {
            let is_single_line = !current_draft.contains('\n');
            let browsing_history = ui_state.pane_mut(panel_id).composer.history_index.is_some();
            let alt_history = ui.input().alt && !ui.input().shift && !ui.input().command;
            let plain_nav = !ui.input().shift && !ui.input().command;

            if (alt_history || (plain_nav && (is_single_line || browsing_history)))
                && ui.take_key(Key::Up)
            {
                history_step = Some(-1);
            } else if (alt_history || (plain_nav && (is_single_line || browsing_history)))
                && ui.take_key(Key::Down)
            {
                history_step = Some(1);
            } else if ui.take_key(Key::Tab) {
                do_bare_tab = Some(if ui.input().shift { -1 } else { 1 });
            } else if !ui.input().shift && ui.take_key(Key::Enter) {
                trigger_submit = true;
                keep_input_on_send = ui.input().command;
            } else if ui_state.pane_mut(panel_id).reply_target.is_some() && ui.take_key(Key::Escape)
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
        pane.autocomplete_dismissed = false;
        pane.autocomplete_bot_filter = None;
        pane.bare_tab_cycle = None;
        pane.move_caret_to_end_next = true;
    }

    if let Some(dir) = history_step {
        let pane = ui_state.pane_mut(panel_id);
        let before = pane.composer.text.clone();
        pane.composer.browse_history(dir);
        pane.bare_tab_cycle = None;
        if pane.composer.text != before {
            pane.move_caret_to_end_next = true;
        }
    }

    if let Some(dir) = do_bare_tab {
        let emote_catalog = runtime.cosmetics.merged_catalog(
            target_platform,
            &target_channel_slug,
            sender_account.as_ref().map(|a| a.platform_user_id.as_str()),
        );
        let emote_labels: Vec<&str> = emote_catalog
            .iter()
            .filter(|e| !e.locked)
            .map(|e| e.name.as_str())
            .collect();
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
            pane.move_caret_to_end_next = true;
        }
    }

    let reply_preview = ui_state.pane_mut(panel_id).reply_target.clone();
    let reply_platform = reply_preview
        .as_ref()
        .and_then(|r| find_message_platform(runtime, &r.message_id));
    let emote_picker_open = ui_state.pane_mut(panel_id).emote_picker_open;
    let sender_menu_open = ui_state.pane_mut(panel_id).sender_menu_open;
    let feed_menu_open = ui_state.pane_mut(panel_id).feed_target_menu_open;
    let home_disabled = runtime.prefs.home_composer_disabled_platforms.clone();

    let composer_bg = theme
        .chat_input_background
        .unwrap_or(Color::hex(0x000000).alpha(0.0));
    let top_border_color = if was_focused && !modal_open {
        theme.link
    } else {
        theme.border
    };

    let char_count = ui_state.pane_mut(panel_id).composer.text.chars().count();
    let over_limit = char_count > char_limit;
    let show_char_counter = char_count > char_limit.saturating_sub(50);

    let mut input_resp_opt: Option<Response> = None;
    let mut emote_btn_resp_opt: Option<Response> = None;
    let mut points_btn_resp_opt: Option<Response> = None;
    let mut sender_btn_resp_opt: Option<Response> = None;
    let mut feed_btn_resp_opt: Option<Response> = None;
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

                // Optional Reply Preview Bar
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

                // Stable keyed main composer input row so toggling Reply / Image bars never
                // changes the text input widget's Id or drops keyboard focus.
                ui.key("composer_input_row", |ui| {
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
                            // Left Target Rail
                            if show_home_chips {
                                // Multi-platform toggleable target chips for Home ("My channels")
                                ui.row().gap(4).pr(4).items_center().children(|ui| {
                                    for &plat in &connected_home_platforms {
                                        let constrained = reply_platform.is_some();
                                        let enabled = if let Some(rp) = reply_platform {
                                            plat == rp
                                        } else {
                                            !home_disabled.contains(&plat)
                                        };
                                        let pc = theme.platform_colors.for_platform(plat);
                                        let bg = if enabled {
                                            pc.alpha(0.20)
                                        } else {
                                            theme.fill
                                        };
                                        let border = if enabled {
                                            pc.alpha(0.55)
                                        } else {
                                            theme.border
                                        };
                                        let mut chip = ui
                                            .row()
                                            .size(26, 26)
                                            .rounded(5)
                                            .bg(bg)
                                            .border(1, border)
                                            .center();
                                        if !enabled {
                                            chip = chip.opacity(0.4);
                                        } else if !constrained {
                                            chip = chip.hover(|s| s.bg(pc.alpha(0.30)));
                                        }
                                        let (_, chip_r) = chip.children_with_response(|ui| {
                                            platform_icon(
                                                ui,
                                                &mut runtime.icon_cache,
                                                &theme,
                                                plat,
                                                14.0,
                                            );
                                        });
                                        if !constrained && chip_r.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if ui.tooltip_active(&chip_r) {
                                            let slug = resolve_home_target_channel(runtime, plat);
                                            let tip = match lang {
                                                Language::En => {
                                                    if enabled {
                                                        format!(
                                                            "Sending to #{slug} ({}) — click to toggle",
                                                            plat.display_name()
                                                        )
                                                    } else {
                                                        format!(
                                                            "Muted #{slug} ({}) — click to enable",
                                                            plat.display_name()
                                                        )
                                                    }
                                                }
                                                Language::Ru => {
                                                    if enabled {
                                                        format!(
                                                            "Отправка в #{slug} ({}) — нажмите для переключения",
                                                            plat.display_name()
                                                        )
                                                    } else {
                                                        format!(
                                                            "Отключено #{slug} ({}) — нажмите чтобы включить",
                                                            plat.display_name()
                                                        )
                                                    }
                                                }
                                            };
                                            ui.tooltip(&chip_r, tip);
                                        }
                                        if !constrained && chip_r.clicked() {
                                            toggle_home_chip = Some(plat);
                                        }
                                    }
                                    hairline_v(ui, 26.0, theme.border);
                                });
                            } else if show_feed_picker {
                                // Combined Feed target channel picker pill
                                ui.row().gap(4).pr(4).items_center().children(|ui| {
                                    let active_wc = selected_feed_ch.as_ref();
                                    let (_, pick_btn) = ui
                                        .row()
                                        .h(26)
                                        .px(7)
                                        .gap(5)
                                        .rounded(5)
                                        .bg(theme.fill)
                                        .border(1, theme.border)
                                        .hover(|s| s.bg(theme.fill_hover))
                                        .items_center()
                                        .children_with_response(|ui| {
                                            if let Some(wc) = active_wc {
                                                platform_icon(
                                                    ui,
                                                    &mut runtime.icon_cache,
                                                    &theme,
                                                    wc.platform,
                                                    13.0,
                                                );
                                                ui.text(&wc.display_name)
                                                    .text_size(11)
                                                    .font_semibold()
                                                    .text_color(theme.text)
                                                    .truncate();
                                            }
                                            ui_icon(
                                                ui,
                                                &mut runtime.icon_cache,
                                                UiIcon::ChevronDown,
                                                11.0,
                                                theme.text2,
                                            );
                                        });
                                    if pick_btn.hovered() {
                                        ui.set_cursor(CursorIcon::Pointer);
                                    }
                                    ui.tooltip(
                                        &pick_btn,
                                        tr(
                                            lang,
                                            "Choose target channel in feed",
                                            "Выберите канал для отправки в ленте",
                                        ),
                                    );
                                    if pick_btn.clicked() {
                                        toggle_feed_menu = true;
                                    }
                                    feed_btn_resp_opt = Some(pick_btn);
                                    hairline_v(ui, 26.0, theme.border);
                                });
                            } else if show_target_rail {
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

                            // Unframed multiline textarea (`rows(1)` .. `max_rows(5)`) supporting Shift+Enter
                            let pane = ui_state.pane_mut(panel_id);
                            let mut input_wrap = ui.row().w_fill().min_w(48).items_center();
                            if !can_send {
                                input_wrap = input_wrap.opacity(0.4);
                            }
                            input_wrap.children(|ui| {
                                let placeholder = if can_send || runtime.accounts.is_empty() {
                                    tr(lang, "Typing message...", "Введите сообщение...")
                                } else {
                                    tr(
                                        lang,
                                        "Sign in to send messages…",
                                        "Войдите, чтобы отправлять сообщения…",
                                    )
                                };
                                let r = ui
                                    .textarea(&mut pane.composer.text)
                                    .multiline(1)
                                    .max_rows(5)
                                    .scrollbar(cpui::Scrollbar::Never)
                                    .placeholder(placeholder)
                                    .small()
                                    .unframed()
                                    .w_fill()
                                    .response();
                                input_resp_opt = Some(r);
                            });

                            // Character limit counter when approaching or exceeding platform limit
                            if show_char_counter {
                                ui.text(format!("{char_count}/{char_limit}"))
                                    .text_size(11)
                                    .font_semibold()
                                    .text_color(if over_limit {
                                        theme.danger_text
                                    } else {
                                        theme.text2
                                    });
                            }

                            // Optional ChannelPointsControl button next to smile on Twitch
                            if target_platform == Platform::Twitch
                                && !target_channel_slug.is_empty()
                            {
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
                                ui_icon(
                                    ui,
                                    &mut runtime.icon_cache,
                                    UiIcon::Smile,
                                    16.0,
                                    emote_fg,
                                );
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
                            let has_text =
                                !flatten_composer_message(&ui_state.pane_mut(panel_id).composer.text)
                                    .is_empty();
                            let send_enabled = can_send && has_text && !over_limit;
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
                                focus_after_send_click = true;
                            }
                        });
                    composer_frame_resp_opt = Some(frame_resp);
                });
            });

    // Apply Home platform chip toggle (persisted immediately to SQLite for GPUIX parity)
    if let Some(plat) = toggle_home_chip {
        let now_enabled = runtime.toggle_home_composer_platform(plat);
        if now_enabled {
            ui_state.pane_mut(panel_id).home_send_platform = plat;
        }
    }

    // Apply pending programmatic focus / insertion / caret-to-end / paste / submit handling on `input_resp`.
    if let Some(input_resp) = &input_resp_opt {
        let focused_now = input_resp.focused();
        if focused_now && !modal_open {
            ui_state.focused_pane_id = Some(panel_id.to_string());
        }
        if focused_now != was_focused {
            ui.local_mut(
                (panel_id, "composer_focused"),
                || false,
                |slot| *slot = focused_now,
            );
        }

        let pane = ui_state.pane_mut(panel_id);
        pane.composer_has_text_selection = focused_now
            && !modal_open
            && ui
                .text_selection(input_resp)
                .is_some_and(|sel| !sel.range().is_empty());
        if (pane.focus_composer_next || focus_after_send_click) && !modal_open {
            pane.focus_composer_next = false;
            ui.focus(input_resp);
        }

        if let Some(insert) = pane.pending_insert_text.take() {
            if let Some(sel) = ui.text_selection(input_resp) {
                let start = sel.range().start;
                ui.replace_text(input_resp, sel.range(), &insert);
                let new_end = start + insert.len();
                ui.select_text(input_resp, new_end..new_end);
            } else {
                if !pane.composer.text.is_empty() && !pane.composer.text.ends_with(' ') {
                    pane.composer.text.push(' ');
                }
                pane.composer.text.push_str(&insert);
                let end = pane.composer.text.len();
                ui.select_text(input_resp, end..end);
            }
            pane.composer.history_index = None;
            pane.autocomplete_dismissed = false;
            if !modal_open {
                ui.focus(input_resp);
            }
        }

        if pane.move_caret_to_end_next {
            pane.move_caret_to_end_next = false;
            let end = pane.composer.text.len();
            ui.select_text(input_resp, end..end);
        }

        if input_resp.changed() {
            let current = pane.composer.text.clone();
            pane.composer.history_index = None;
            pane.autocomplete_dismissed = false;
            pane.bare_tab_cycle = reconcile_bare_tab_cycle(pane.bare_tab_cycle.take(), &current);
            pane.autocomplete_selected = 0;
        }

        if !modal_open && input_resp.pasted() {
            let clip_img = ui.clipboard_image().map(|img| img.png().to_vec());
            let clip_text = ui.clipboard_text();
            if runtime.prefs.image_uploader.enabled {
                let has_file_uris = clip_text.as_deref().is_some_and(|t| {
                    !crate::integrations::parse_clipboard_image_file_uris(t).is_empty()
                });
                if !has_file_uris && let Some(png_bytes) = clip_img {
                    handle_composer_clipboard_image(runtime, ui_state, panel_id, png_bytes);
                } else if clip_img.is_some()
                    || has_file_uris
                    || clip_text.as_deref().is_none_or(|t| t.trim().is_empty())
                {
                    runtime.prepare_clipboard_upload(panel_id.to_string(), clip_img, clip_text);
                }
            } else if let Some(png_bytes) = clip_img {
                handle_composer_clipboard_image(runtime, ui_state, panel_id, png_bytes);
            }
        }
    } else {
        ui_state.pane_mut(panel_id).composer_has_text_selection = false;
    }

    if cancel_reply {
        ui_state.pane_mut(panel_id).reply_target = None;
    }
    if toggle_emote_picker {
        let pane = ui_state.pane_mut(panel_id);
        pane.emote_picker_open = !pane.emote_picker_open;
        if pane.emote_picker_open {
            pane.sender_menu_open = false;
            pane.feed_target_menu_open = false;
        }
    }
    if toggle_sender_menu {
        let pane = ui_state.pane_mut(panel_id);
        pane.sender_menu_open = !pane.sender_menu_open;
        if pane.sender_menu_open {
            pane.emote_picker_open = false;
            pane.feed_target_menu_open = false;
        }
    }
    if toggle_feed_menu {
        let pane = ui_state.pane_mut(panel_id);
        pane.feed_target_menu_open = !pane.feed_target_menu_open;
        if pane.feed_target_menu_open {
            pane.emote_picker_open = false;
            pane.sender_menu_open = false;
        }
    }

    // Handle Enter / Send dispatch (local slash commands OR live platform send).
    if trigger_submit && !over_limit {
        let (raw_draft, wire_text, reply_id) = {
            let pane = ui_state.pane_mut(panel_id);
            let raw = pane.composer.text.clone();
            let wire = flatten_composer_message(&raw);
            (
                raw,
                wire,
                pane.reply_target.as_ref().map(|r| r.message_id.clone()),
            )
        };
        if !wire_text.is_empty() {
            let sender_login = sender_account
                .as_ref()
                .map(|a| a.username.as_str())
                .unwrap_or("");
            let wire_text = crate::domain::expand_custom_command(
                &wire_text,
                &runtime.prefs.custom_commands,
                target_platform,
                &target_channel_slug,
                sender_login,
            )
            .unwrap_or(wire_text);

            if let Some(local_cmd) = parse_composer_command(&wire_text) {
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
                    .complete_send(&raw_draft, keep_input_on_send, true);
                pane.reply_target = None;
            } else if let Some(whisper_body) =
                crate::domain::parse_reply_whisper_command(&wire_text)
            {
                runtime.reply_last_whisper(whisper_body);
                let pane = ui_state.pane_mut(panel_id);
                pane.composer
                    .complete_send(&raw_draft, keep_input_on_send, true);
                pane.reply_target = None;
            } else if let Some(auto_lang) = crate::domain::parse_autotranslate_command(&wire_text) {
                runtime.set_channel_autotranslate_override(
                    target_platform,
                    &target_channel_slug,
                    auto_lang,
                );
                let pane = ui_state.pane_mut(panel_id);
                pane.composer
                    .complete_send(&raw_draft, keep_input_on_send, true);
                pane.reply_target = None;
            } else if let Some((tl_lang, tl_body)) =
                crate::domain::parse_translation_slash_command(&wire_text)
            {
                if can_send {
                    {
                        let pane = ui_state.pane_mut(panel_id);
                        if !keep_input_on_send && pane.composer.text != wire_text {
                            pane.composer.text = wire_text.clone();
                        }
                        pane.reply_target = None;
                    }
                    if is_home {
                        for (plat, slug, wid) in send_targets {
                            runtime.send_chat_message_with_translation_override(
                                panel_id.to_string(),
                                plat,
                                slug,
                                tl_body.clone(),
                                reply_id.clone(),
                                None,
                                wid,
                                keep_input_on_send,
                                Some(tl_lang.clone()),
                            );
                        }
                    } else {
                        runtime.send_chat_message_with_translation_override(
                            panel_id.to_string(),
                            target_platform,
                            target_channel_slug.clone(),
                            tl_body,
                            reply_id,
                            pane_account_id.clone(),
                            watched_id.clone(),
                            keep_input_on_send,
                            Some(tl_lang),
                        );
                    }
                } else {
                    runtime.push_toast(
                        format!(
                            "Sign in to {} in Platforms to send messages",
                            target_platform.display_name()
                        ),
                        true,
                    );
                }
            } else if let Some(rest) = wire_text.strip_prefix("/user ") {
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
                    &raw_draft,
                    keep_input_on_send,
                    true,
                );
            } else if let Some(cmd_body) = wire_text.strip_prefix('/')
                && let Some(cmd_name) = cmd_body.split_whitespace().next()
                && runtime.has_plugin_command(cmd_name)
            {
                let args: Vec<String> = cmd_body
                    .split_whitespace()
                    .skip(1)
                    .map(str::to_string)
                    .collect();
                let channel = if !target_channel_slug.is_empty() {
                    let plat_str = watched_ch
                        .as_ref()
                        .and_then(|wc| wc.plugin_platform.clone())
                        .unwrap_or_else(|| target_platform.as_str().to_string());
                    let display = watched_ch
                        .as_ref()
                        .map(|wc| wc.display_name.clone())
                        .unwrap_or_else(|| target_channel_slug.clone());
                    Some(crate::integrations::PluginChannel {
                        platform: plat_str,
                        id: target_channel_slug.clone(),
                        name: display,
                        watched_channel_id: watched_id.clone(),
                    })
                } else {
                    None
                };
                runtime.invoke_plugin_command(cmd_name, wire_text.clone(), args, channel);
                let pane = ui_state.pane_mut(panel_id);
                pane.composer
                    .complete_send(&raw_draft, keep_input_on_send, true);
                pane.reply_target = None;
            } else if can_send {
                // Normalize composer text to wire_text before async send so `complete_send` matches
                // cleanly even when multiline or outer whitespace was flattened.
                {
                    let pane = ui_state.pane_mut(panel_id);
                    if !keep_input_on_send && pane.composer.text != wire_text {
                        pane.composer.text = wire_text.clone();
                    }
                    pane.reply_target = None;
                }
                if is_home {
                    for (plat, slug, wid) in send_targets {
                        runtime.send_chat_message(
                            panel_id.to_string(),
                            plat,
                            slug,
                            wire_text.clone(),
                            reply_id.clone(),
                            None,
                            wid,
                            keep_input_on_send,
                        );
                    }
                } else if target_platform == Platform::Plugin {
                    if let Some(wid) = watched_id.as_deref() {
                        runtime.send_plugin_transport_message(
                            panel_id.to_string(),
                            wid,
                            wire_text,
                            keep_input_on_send,
                        );
                    }
                } else {
                    runtime.send_chat_message(
                        panel_id.to_string(),
                        target_platform,
                        target_channel_slug.clone(),
                        wire_text,
                        reply_id,
                        pane_account_id.clone(),
                        watched_id.clone(),
                        keep_input_on_send,
                    );
                }
            } else if target_platform == Platform::Plugin {
                runtime.push_toast(
                    tr(
                        lang,
                        "This plugin channel is read-only",
                        "Этот канал плагина доступен только для чтения",
                    )
                    .to_string(),
                    true,
                );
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
        && !modal_open
        && let Some(frame_resp) = &composer_frame_resp_opt
        && let Some(clicked_idx) = render_autocomplete_popup(
            ui,
            runtime,
            ui_state,
            panel_id,
            frame_resp,
            &autocomplete_result,
        )
        && let Some(chosen) = suggestions.get(clicked_idx)
    {
        let next = replace_token(&ui_state.pane_mut(panel_id).composer.text, chosen);
        let pane = ui_state.pane_mut(panel_id);
        pane.composer.edit(next);
        pane.autocomplete_selected = 0;
        pane.autocomplete_dismissed = false;
        pane.autocomplete_bot_filter = None;
        pane.focus_composer_next = true;
        pane.move_caret_to_end_next = true;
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

    // Render Feed target channel picker popover
    if feed_menu_open && let Some(feed_btn) = &feed_btn_resp_opt {
        render_feed_target_popover(
            ui,
            runtime,
            ui_state,
            panel_id,
            feed_btn,
            &feed_channels,
            selected_feed_ch.as_ref().map(|w| w.id.as_str()),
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
                        .user_alias(a.platform, &a.user_id)
                        .map(str::to_string);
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
            if p.search_open {
                p.focus_search_next = true;
            }
        }
        LocalCommandName::TwirReload | LocalCommandName::JeetbotReload => {
            if !channel_slug.is_empty() {
                runtime.reload_bot_commands_uncached(platform, channel_slug);
                runtime.push_toast("Reloading channel bot commands & emotes".to_string(), false);
            }
        }
    }
}

fn render_feed_target_popover(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    anchor: &Response,
    sources: &[WatchedChannel],
    selected_id: Option<&str>,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let mut close = ui.take_key(Key::Escape);
    let mut pick_channel: Option<String> = None;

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
                ui.text(tr(lang, "Send to channel", "Канал отправки"))
                    .text_size(11)
                    .font_semibold()
                    .text_color(theme.text2);
            });

            for wc in sources {
                let is_sel = selected_id == Some(wc.id.as_str());
                let label = if is_sel {
                    format!("✓ {}", wc.display_name)
                } else {
                    wc.display_name.clone()
                };
                if menu_item_row(
                    ui,
                    &mut runtime.icon_cache,
                    &theme,
                    Some(UiIcon::for_platform(wc.platform)),
                    &label,
                    false,
                )
                .clicked()
                {
                    pick_channel = Some(wc.id.clone());
                }
            }
        });

    if clicked_outside_rects(ui, &[pop_resp.rect(), anchor.rect()]) {
        close = true;
    }

    if let Some(cid) = pick_channel {
        ui_state
            .pane_mut(panel_id)
            .composer
            .active_watched_channel_id = Some(cid);
        close = true;
    }
    if close {
        ui_state.pane_mut(panel_id).feed_target_menu_open = false;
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
    let mut close = ui.take_key(Key::Escape);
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
