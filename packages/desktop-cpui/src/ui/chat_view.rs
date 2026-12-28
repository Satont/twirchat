#[path = "selection.rs"]
pub mod selection;

use std::sync::Arc;

use cpui::{Key, Scrollbar, Shortcut, Style, Ui};

use crate::assets::UiIcon;
use crate::domain::{FilterContext, SearchDetails};
use crate::i18n::{resume_live_pill, tr};
use crate::model::{ChatTheme, NoticeKind, PanelContent};
use crate::runtime::{AppRuntime, EnrichedChatRow, HOME_TAB_ID, channel_buffer_key};
use crate::theme::clamp_app_font_size;
use crate::ui::autoscroll::step_pane_autoscroll;
use crate::ui::drawers_modals::{
    ChatThreadTarget, render_chat_thread_drawer, render_whisper_thread_drawer,
};
use crate::ui::message_row::{RowAction, render_message_row};
use crate::ui::pane_header::resolve_panel_channel;
use crate::ui::state::{
    ActiveMainView, MessageMenuTarget, ModalKind, PaneFilteredCacheKey, PaneSourceSig, ReplyTarget,
    UiState,
};
use crate::ui::widgets::{format_reply_preview_snippet, styled_button, ui_icon};

/// Pure visibility predicate shared by `render_chat_view` and tests: hides Twitch Join/Part
/// notices when `show_twitch_join_part` is disabled, hides hidden non-placeholder rows, and
/// filters non-highlighted/donation rows when `mentions_only` is active.
pub fn row_passes_base_visibility(
    row: &EnrichedChatRow,
    show_twitch_join_part: bool,
    mentions_only: bool,
) -> bool {
    if !show_twitch_join_part
        && row
            .message
            .metadata
            .as_ref()
            .and_then(|m| m.twitch_notice.as_ref())
            .is_some_and(|n| matches!(n.kind, NoticeKind::Join | NoticeKind::Part))
    {
        return false;
    }
    if row.classification.hidden && !row.classification.placeholder {
        return false;
    }
    if mentions_only
        && (row.donation.is_some()
            || !(row.classification.mention || row.classification.highlighted))
    {
        return false;
    }
    true
}

/// Renders the virtualized chat message feed, empty state, and floating Paused / Resume pill.
pub fn render_chat_view(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    content: &PanelContent,
) {
    let theme = runtime.resolved_theme;
    let is_home = matches!(content, PanelContent::Main);
    let is_feed = matches!(content, PanelContent::Feed { .. });
    let (watched_ch, buffer_key, pane_account_id) = resolve_panel_channel(runtime, content);

    if matches!(content, PanelContent::Empty) {
        render_empty_pane_state(ui, runtime, ui_state, panel_id);
        return;
    }

    // Compute cheap revision signature for this pane's message source(s) so steady-state and
    // animation frames perform ZERO EnrichedChatRow clones and ZERO Vec allocations!
    let (source_sig, buffer_revision, raw_total) = match content {
        PanelContent::Main => (
            PaneSourceSig::Main,
            runtime.buffer_revision(HOME_TAB_ID),
            runtime
                .channel_messages
                .get(HOME_TAB_ID)
                .map_or(0, |d| d.len()),
        ),
        PanelContent::Watched { .. } => {
            let key = buffer_key.as_deref().unwrap_or("");
            (
                PaneSourceSig::Watched(key.to_string()),
                runtime.buffer_revision(key),
                runtime.channel_messages.get(key).map_or(0, |d| d.len()),
            )
        }
        PanelContent::Feed { sources } => {
            let mut keys = Vec::with_capacity(sources.len());
            let mut rev_acc: u64 = 0;
            let mut total = 0usize;
            for src in sources {
                if let Some(wc) = runtime.watched_channel_by_id(&src.channel_id) {
                    let key = channel_buffer_key(wc.platform, &wc.buffer_channel_id());
                    let r = runtime.buffer_revision(&key);
                    rev_acc = rev_acc.wrapping_mul(31).wrapping_add(r.wrapping_add(1));
                    total += runtime.channel_messages.get(&key).map_or(0, |d| d.len());
                    keys.push(key);
                }
            }
            (PaneSourceSig::Feed(keys), rev_acc, total)
        }
        PanelContent::Empty => (PaneSourceSig::Main, 0, 0),
    };

    // Default logged-out startup empty state on Home (`ref-default-startup.png`).
    if is_home
        && runtime.accounts.is_empty()
        && runtime.prefs.home_plugin_channels.is_empty()
        && raw_total == 0
    {
        render_home_empty_state(ui, runtime, ui_state);
        return;
    }

    let has_pane_filters = runtime
        .prefs
        .chat_rules
        .pane_filters
        .get(panel_id)
        .is_some_and(|v| !v.is_empty());
    let show_twitch_join_part = runtime.effective_app_settings().show_twitch_join_part;

    let selection_paused = selection::is_pane_selection_paused(panel_id);
    let autoscroll_active_here = ui_state.is_autoscroll_active_for(panel_id);

    let (
        mentions_only,
        search_active,
        search_query_rev,
        pane_or_selection_paused,
        is_paused,
        scroll_to_end_next,
        scroll_to_top_next,
        scroll_page_delta,
        scroll_to_message_id,
        revealed_message_id,
        pane_has_popup,
        cache_hit,
    ) = {
        let pane = ui_state.pane_mut(panel_id);
        let pane_or_selection_paused = pane.is_paused() || selection_paused;
        let paused_now = pane_or_selection_paused || autoscroll_active_here;
        if paused_now {
            if raw_total > pane.last_seen_total {
                pane.missed_while_paused += raw_total - pane.last_seen_total;
            }
        } else {
            pane.missed_while_paused = 0;
        }
        pane.last_seen_total = raw_total;
        let search_active = pane.search_open && !pane.compiled_search.is_empty();
        let expected_key = PaneFilteredCacheKey {
            source: source_sig,
            buffer_revision,
            rules_revision: runtime.rules_revision,
            search_active,
            search_query_rev: pane.search_query_rev,
            mentions_only: pane.mentions_only,
            has_pane_filters,
            show_twitch_join_part,
        };
        // Freeze `filtered_cache.rows` while a selection is active/armed/dragging so `row_idx`
        // indices stay valid across live traffic and offscreen virtualized middle rows!
        let frozen_for_selection = selection_paused && !pane.filtered_cache.rows.is_empty();
        let hit = frozen_for_selection || pane.filtered_cache.key.as_ref() == Some(&expected_key);
        if !hit {
            pane.filtered_cache.key = Some(expected_key);
            pane.filtered_cache.raw_total = raw_total;
        }
        let pane_has_popup = pane.emote_picker_open || pane.rewards_popup_open;
        (
            pane.mentions_only,
            search_active,
            pane.search_query_rev,
            pane_or_selection_paused,
            paused_now,
            pane.scroll_to_end_next,
            pane.scroll_to_top_next,
            pane.scroll_page_delta,
            pane.scroll_to_message_id.take(),
            pane.revealed_message_id.clone(),
            pane_has_popup,
            hit,
        )
    };
    let _ = search_query_rev;

    // Cache hit: single Arc pointer bump — ZERO EnrichedChatRow clones, ZERO Vec allocations!
    let visible_rows: Arc<Vec<Arc<EnrichedChatRow>>> = if cache_hit {
        Arc::clone(&ui_state.pane_mut(panel_id).filtered_cache.rows)
    } else {
        let pane_compiled_search = &ui_state.pane_mut(panel_id).compiled_search;
        let filter_row = |row: &Arc<EnrichedChatRow>| -> bool {
            if !row_passes_base_visibility(row, show_twitch_join_part, mentions_only) {
                return false;
            }
            if search_active {
                let details = SearchDetails {
                    highlighted: Some(row.classification.highlighted),
                    similar: Some(row.similarity.similar),
                    deleted: Some(row.moderation.is_some()),
                    ..Default::default()
                };
                if !pane_compiled_search.matches(&row.message, &details) {
                    return false;
                }
            }
            if has_pane_filters {
                let ctx = FilterContext {
                    channel_name: Some(row.message.channel_id.clone()),
                    highlighted: Some(row.classification.highlighted),
                    deleted: Some(row.moderation.is_some()),
                    similar: Some(row.similarity.similar),
                    ..Default::default()
                };
                if !runtime
                    .rules_engine
                    .matches_pane_filters(&row.message, panel_id, &ctx)
                {
                    return false;
                }
            }
            true
        };

        let built: Vec<Arc<EnrichedChatRow>> = match content {
            PanelContent::Main => runtime
                .channel_messages
                .get(HOME_TAB_ID)
                .map(|d| d.iter().filter(|r| filter_row(r)).cloned().collect())
                .unwrap_or_default(),
            PanelContent::Watched { .. } => buffer_key
                .as_deref()
                .and_then(|k| runtime.channel_messages.get(k))
                .map(|d| d.iter().filter(|r| filter_row(r)).cloned().collect())
                .unwrap_or_default(),
            PanelContent::Feed { sources } => {
                let mut merged = Vec::new();
                for src in sources {
                    if let Some(wc) = runtime.watched_channel_by_id(&src.channel_id) {
                        let key = channel_buffer_key(wc.platform, &wc.buffer_channel_id());
                        if let Some(deque) = runtime.channel_messages.get(&key) {
                            merged.extend(deque.iter().filter(|r| filter_row(r)).cloned());
                        }
                    }
                }
                merged.sort_by_key(|r| (r.message.timestamp_ms, r.row_key));
                merged
            }
            PanelContent::Empty => Vec::new(),
        };
        let shared = Arc::new(built);
        ui_state.pane_mut(panel_id).filtered_cache.rows = Arc::clone(&shared);
        shared
    };

    let all_rows_snapshot: Vec<Arc<EnrichedChatRow>> =
        if ui_state.pane_mut(panel_id).open_thread.is_some() {
            match content {
                PanelContent::Main => runtime
                    .channel_messages
                    .get(HOME_TAB_ID)
                    .map(|d| d.iter().cloned().collect())
                    .unwrap_or_default(),
                PanelContent::Watched { .. } => buffer_key
                    .as_deref()
                    .and_then(|k| runtime.channel_messages.get(k))
                    .map(|d| d.iter().cloned().collect())
                    .unwrap_or_default(),
                PanelContent::Feed { sources } => {
                    let mut merged = Vec::new();
                    for src in sources {
                        if let Some(wc) = runtime.watched_channel_by_id(&src.channel_id) {
                            let key = channel_buffer_key(wc.platform, &wc.buffer_channel_id());
                            if let Some(deque) = runtime.channel_messages.get(&key) {
                                merged.extend(deque.iter().cloned());
                            }
                        }
                    }
                    merged.sort_by_key(|r| (r.message.timestamp_ms, r.row_key));
                    merged
                }
                PanelContent::Empty => Vec::new(),
            }
        } else {
            Vec::new()
        };

    let (modern, show_ts, ts_fmt, username_mode, lang, chat_font_kind, ui_text_scale) = {
        let eff = runtime.effective_app_settings();
        (
            eff.chat_theme == ChatTheme::Modern,
            eff.show_timestamp,
            eff.timestamp_format,
            eff.username_display_mode,
            eff.language,
            ui_state
                .registered_fonts
                .resolve_chat_font(&eff.chat_font_family, &eff.font_family),
            f32::from(clamp_app_font_size(eff.app_font_size)) / 14.0,
        )
    };
    let est_height = if modern { 52 } else { 28 };
    let show_platform_context = is_home || is_feed;
    let pane_mod_mode = ui_state.pane_mut(panel_id).moderation_mode;
    let copied_row_key = ui_state.pane_mut(panel_id).copied_row_key;
    let missed = ui_state.pane_mut(panel_id).missed_while_paused;
    let open_menu_row_key = ui_state
        .message_menu
        .as_ref()
        .filter(|m| m.pane_id == panel_id)
        .map(|m| m.row_key);

    let popup_or_modal_open = !matches!(ui_state.modal, ModalKind::None)
        || ui_state.dialogs_ui.image_preview_window.is_some()
        || pane_has_popup;
    let message_menu_open = ui_state.message_menu.is_some();
    let autoscroll_blocks_selection =
        ui_state.autoscroll.is_some() || ui_state.autoscroll_consumed_frame;

    let sel_fmt = selection::SelectionRowFormat {
        compact: !modern,
        show_ts,
        ts_fmt,
        username_mode,
        lang,
        user_aliases: &runtime.user_aliases,
    };
    let selection::BeginFrameResult {
        ctx: mut sel_ctx,
        edge_scroll_delta,
    } = selection::begin_pane_selection_frame(
        ui,
        panel_id,
        &visible_rows,
        &sel_fmt,
        theme.accent.primary.alpha(0.35),
        runtime.prefs.chat_pause.double_click_links,
        popup_or_modal_open || autoscroll_blocks_selection,
        message_menu_open,
    );

    // Self-contained Ctrl+C (Latin 'c' & Cyrillic 'с') and Escape handling for active chat
    // selection when no text input is focused.
    let composer_focused = ui.local((panel_id, "composer_focused"), || false);
    if !composer_focused
        && !popup_or_modal_open
        && let Some(selected_text) = selection::selected_text_for_pane(panel_id)
    {
        let copy_pressed = ui.key_pressed(Key::Copy)
            || ui.shortcut_pressed(Shortcut::command('c'))
            || ui.shortcut_pressed(Shortcut::command('с'));
        if copy_pressed {
            ui.take_key(Key::Copy);
            ui.copy_text(&selected_text);
        } else if !message_menu_open && ui.key_pressed(Key::Escape) {
            ui.take_key(Key::Escape);
            selection::clear_pane_selection(panel_id);
            sel_ctx.active_range = None;
            sel_ctx.has_active_selection = false;
        }
    }

    let mut pending_actions: Vec<RowAction> = Vec::new();
    let mut resume_clicked = false;
    let mut list_is_at_end = true;
    let mut pointer_in_list = false;

    ui.stack().fill().children(|ui| {
        let mut list = ui
            .list(visible_rows.len())
            .estimated_row_height(est_height)
            .scrollbar(Scrollbar::Hover)
            .style(Style::column().fill().justify_end());
        if !is_paused {
            list = list.stick_to_end();
        }
        let list_resp = list.row_key(|i| visible_rows[i].row_key).show(|ui, i| {
            let row = &visible_rows[i];
            let menu_open_for_row = open_menu_row_key == Some(row.row_key);
            if let Some(action) = render_message_row(
                ui,
                runtime,
                row,
                i,
                show_platform_context,
                is_feed,
                pane_mod_mode,
                copied_row_key,
                revealed_message_id.as_deref(),
                menu_open_for_row,
                chat_font_kind,
                ui_text_scale,
                lang,
                &mut sel_ctx,
            ) {
                pending_actions.push(action);
            }
        });

        // Subtle 5px `theme.scrollbar` thumb overlay whenever the feed overflows (idle state),
        // yielding to CPUI's native interactive scrollbar on hover/drag.
        pointer_in_list = list_resp.hovered();
        if !pointer_in_list
            && let Some(m) = ui.scroll_metrics(&list_resp)
            && m.extent > m.viewport + 1.0
            && m.viewport > 24.0
        {
            let track = (m.viewport - 4.0).max(24.0);
            let thumb_h = ((m.viewport / m.extent) * track).clamp(24.0, track);
            let thumb_y = 2.0 + (track - thumb_h) * m.progress();
            ui.row()
                .absolute()
                .right(1)
                .top(thumb_y)
                .w(5)
                .h(thumb_h)
                .rounded_full()
                .bg(theme.scrollbar);
        }

        let over_link = ui.input().pointer.is_some_and(|(px, py)| {
            sel_ctx.frame_units.iter().any(|u| {
                u.is_link
                    && u.rect.w > 0.0
                    && u.rect.h > 0.0
                    && px >= u.rect.x
                    && px <= u.rect.x + u.rect.w
                    && py >= u.rect.y
                    && py <= u.rect.y + u.rect.h
            })
        });
        let autoscroll_blocked = popup_or_modal_open
            || message_menu_open
            || ui_state.divider_drag.is_some()
            || ui_state.tab_drag.is_some()
            || ui_state.pane_drag.is_some();
        let autoscroll_outcome = step_pane_autoscroll(
            ui,
            ui_state,
            panel_id,
            &list_resp,
            &sel_ctx.frame_excluded,
            over_link,
            autoscroll_blocked,
        );

        if autoscroll_outcome.active {
            list_is_at_end = autoscroll_outcome
                .scrolled_at_end
                .unwrap_or_else(|| ui.is_scrolled_to_end(&list_resp));
        } else {
            if edge_scroll_delta.abs() > 0.01 {
                let cur = ui.scroll_offset(&list_resp);
                ui.set_scroll_offset(&list_resp, (cur + edge_scroll_delta).max(0.0));
                ui.request_repaint();
            } else if scroll_to_end_next {
                ui.scroll_to_end(&list_resp);
            } else if scroll_to_top_next {
                ui.set_scroll_offset(&list_resp, 0.0);
            } else if let Some(target_mid) = scroll_to_message_id.as_deref()
                && let Some(idx) = visible_rows.iter().position(|r| r.message.id == target_mid)
            {
                ui.scroll_to_row(&list_resp, idx);
            } else if scroll_page_delta != 0 {
                let cur = ui.scroll_offset(&list_resp);
                let step = ui
                    .scroll_metrics(&list_resp)
                    .map(|m| (m.viewport * 0.8).max(160.0))
                    .unwrap_or(280.0);
                ui.set_scroll_offset(
                    &list_resp,
                    (cur + step * f32::from(scroll_page_delta)).max(0.0),
                );
            }
            list_is_at_end = ui.is_scrolled_to_end(&list_resp);
        }

        // Floating Paused / Resume live chat pill (`ref-paused-reply-picker.png`).
        if pane_or_selection_paused || !list_is_at_end {
            let label = resume_live_pill(lang, missed);
            let scale = ui.scale_factor();
            let chevron_bmp = runtime
                .icon_cache
                .get_color(UiIcon::ChevronDown, 14.0, scale, theme.text)
                .ok();
            let mut pill_clicked = false;
            let (_, wrap_resp) = ui
                .row()
                .absolute()
                .bottom(14)
                .justify_self_center()
                .rounded(20)
                .shadow_md()
                .children_with_response(|ui| {
                    if styled_button(
                        ui,
                        &label,
                        theme.popover,
                        theme.surface2,
                        theme.text,
                        Some(theme.dialog_border),
                        14.0,
                        6.0,
                        12.0,
                        20.0,
                        false,
                        false,
                        chevron_bmp.as_ref(),
                    )
                    .clicked()
                    {
                        pill_clicked = true;
                    }
                });
            sel_ctx.exclude_rect(wrap_resp.rect());
            if pill_clicked {
                selection::clear_pane_selection(panel_id);
                ui.scroll_to_end(&list_resp);
                resume_clicked = true;
            }
        }

        selection::end_pane_selection_frame(
            ui,
            panel_id,
            sel_ctx,
            list_resp.rect(),
            popup_or_modal_open
                || message_menu_open
                || ui_state.autoscroll.is_some()
                || ui_state.autoscroll_consumed_frame,
        );

        // Pane-anchored ChatThreadPanel & WhisperThreadPanel drawers (bottom-right)
        render_chat_thread_drawer(ui, runtime, ui_state, panel_id, &all_rows_snapshot);
        render_whisper_thread_drawer(ui, runtime, ui_state, panel_id);
    });

    // Update scroll/pause state (including ChatPausePreferences hover & modifier pause)
    // and trigger cache trim when returning from paused to live tail.
    let mut resumed_to_live = false;
    let chat_pause_prefs = runtime.prefs.chat_pause.clone();
    let modifier_held = {
        let inp = ui.input();
        (chat_pause_prefs.pause_on_ctrl && inp.ctrl)
            || (chat_pause_prefs.pause_on_alt && inp.alt)
            || (chat_pause_prefs.pause_on_shift && inp.shift)
            || (chat_pause_prefs.pause_on_meta && inp.meta)
    };
    {
        let pane = ui_state.pane_mut(panel_id);
        pane.scroll_to_end_next = false;
        pane.scroll_to_top_next = false;
        pane.scroll_page_delta = 0;
        pane.modifier_paused = pointer_in_list && modifier_held;
        if chat_pause_prefs.hover_seconds < 0 {
            pane.hover_sticky_paused = pointer_in_list;
            pane.hover_paused_until = None;
        } else if chat_pause_prefs.hover_seconds > 0 {
            pane.hover_sticky_paused = false;
            if pointer_in_list {
                pane.hover_paused_until = Some(
                    std::time::Instant::now()
                        + std::time::Duration::from_secs(chat_pause_prefs.hover_seconds as u64),
                );
            }
        } else {
            pane.hover_sticky_paused = false;
            if pane
                .hover_paused_until
                .is_some_and(|until| std::time::Instant::now() >= until)
            {
                pane.hover_paused_until = None;
            }
        }
        if resume_clicked {
            pane.manual_paused = false;
            pane.scroll_paused = false;
            pane.hover_sticky_paused = false;
            pane.hover_paused_until = None;
            pane.modifier_paused = false;
            pane.missed_while_paused = 0;
        } else if !pane.manual_paused {
            pane.scroll_paused = !list_is_at_end;
            if list_is_at_end && !pane.is_paused() {
                pane.missed_while_paused = 0;
            }
        }
        let now_paused = pane.is_paused();
        if pane.was_paused && !now_paused {
            resumed_to_live = true;
        }
        pane.was_paused = now_paused;
    }
    if resumed_to_live {
        ui_state.pending_cache_trim = true;
    }

    // Dispatch any row actions triggered this frame.
    for action in pending_actions {
        match action {
            RowAction::Reply(msg) => {
                let pane = ui_state.pane_mut(panel_id);
                pane.reply_target = Some(ReplyTarget {
                    message_id: msg.id.clone(),
                    author_name: msg.author.display_name.clone(),
                    text_preview: format_reply_preview_snippet(&msg.text),
                });
                pane.focus_composer_next = true;
            }
            RowAction::CopyText { row_key, text } => {
                ui.copy_text(&text);
                ui_state.pane_mut(panel_id).copied_row_key =
                    Some((row_key, std::time::Instant::now()));
            }
            RowAction::OpenContextMenu {
                row_key,
                message,
                x,
                y,
            } => {
                ui_state.message_menu = Some(MessageMenuTarget {
                    pane_id: panel_id.to_string(),
                    row_key,
                    message,
                    anchor_x: x,
                    anchor_y: y,
                });
            }
            RowAction::OpenUserCard(msg) => {
                let username = msg
                    .author
                    .username
                    .clone()
                    .unwrap_or_else(|| msg.author.display_name.clone());
                ui_state.modal = ModalKind::UserCard {
                    platform: msg.platform,
                    user_id: msg.author.id.clone(),
                    username,
                    display_name: msg.author.display_name.clone(),
                    channel_id: msg.channel_id.clone(),
                };
            }
            RowAction::OpenMentionUserCard {
                platform,
                user_id,
                username,
                display_name,
                channel_id,
            } => {
                ui_state.modal = ModalKind::UserCard {
                    platform,
                    user_id,
                    username,
                    display_name,
                    channel_id,
                };
            }
            RowAction::MentionAuthor(msg) => {
                let username = msg
                    .author
                    .username
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or(msg.author.display_name.as_str());
                let pane = ui_state.pane_mut(panel_id);
                let mut next = pane.composer.text.clone();
                if !next.is_empty() && !next.ends_with(char::is_whitespace) {
                    next.push(' ');
                }
                next.push('@');
                next.push_str(username);
                next.push(' ');
                pane.composer.edit(next);
                pane.focus_composer_next = true;
            }
            RowAction::OpenLink(url) => {
                runtime.open_url_in_browser(url);
            }
            RowAction::OpenThread(msg) => {
                if let Some(rep) = &msg.reply {
                    let root_id = rep
                        .thread_root_message_id
                        .clone()
                        .unwrap_or_else(|| rep.parent_message_id.clone());
                    let pane = ui_state.pane_mut(panel_id);
                    pane.open_whisper = None;
                    pane.open_thread = Some(ChatThreadTarget {
                        root_message_id: root_id,
                        parent_message_id: rep.parent_message_id.clone(),
                        parent_author_name: rep.parent_author.display_name.clone(),
                        parent_text_preview: rep.parent_message_text.clone(),
                        channel_id: msg.channel_id.clone(),
                        platform: msg.platform,
                    });
                }
            }
            RowAction::OpenImagePreview(url) => {
                ui_state.dialogs_ui.image_preview_window = Some(url);
            }
            RowAction::ToggleFavoriteEmote(entry) => {
                runtime.toggle_favorite_emote(entry);
            }
            RowAction::Moderate {
                message,
                action: mod_action,
                duration_seconds,
                reason,
            } => {
                runtime.moderate_message(
                    message.platform,
                    message.channel_id.clone(),
                    mod_action,
                    Some(message.author.id.clone()),
                    Some(message.id.clone()),
                    duration_seconds,
                    reason,
                    pane_account_id.clone(),
                    watched_ch.as_ref().map(|w| w.id.clone()),
                );
            }
            RowAction::WarnUser { message, reason } => {
                let target = message
                    .author
                    .username
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| message.author.display_name.clone());
                let r = reason
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Please follow chat rules");
                let cmd = format!("/warn {target} {r}");
                runtime.send_chat_message(
                    panel_id.to_string(),
                    message.platform,
                    message.channel_id.clone(),
                    cmd,
                    None,
                    pane_account_id.clone(),
                    watched_ch.as_ref().map(|w| w.id.clone()),
                    false,
                );
            }
            RowAction::UnbanUser { message } => {
                let target = message
                    .author
                    .username
                    .clone()
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| message.author.display_name.clone());
                let cmd = format!("/unban {target}");
                runtime.send_chat_message(
                    panel_id.to_string(),
                    message.platform,
                    message.channel_id.clone(),
                    cmd,
                    None,
                    pane_account_id.clone(),
                    watched_ch.as_ref().map(|w| w.id.clone()),
                    false,
                );
            }
            RowAction::PauseForDoubleClickLink => {
                ui_state.pane_mut(panel_id).hover_paused_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
            }
            RowAction::AutoModDecision { message_id, allow } => {
                runtime.resolve_automod_message(message_id, allow);
            }
        }
    }
}

/// Exact match to `ref-default-startup.png` empty state on Home when 0 accounts are connected.
fn render_home_empty_state(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let mut go_platforms = false;

    ui.column().fill().center().gap(10).children(|ui| {
        ui_icon(
            ui,
            &mut runtime.icon_cache,
            UiIcon::Chat,
            48.0,
            theme.text2.alpha(0.35),
        );
        ui.text(tr(
            lang,
            "No accounts connected",
            "Нет подключённых аккаунтов",
        ))
        .text_size(15)
        .font_semibold()
        .text_color(theme.text);
        ui.column().items_center().gap(2).children(|ui| {
            ui.text(tr(
                lang,
                "Connect your streaming accounts to start",
                "Подключите аккаунты стриминговых платформ,",
            ))
            .text_size(13)
            .text_color(theme.text2);
            ui.text(tr(lang, "reading chat.", "чтобы начать читать чат."))
                .text_size(13)
                .text_color(theme.text2);
        });
        ui.row().mt(4).children(|ui| {
            if styled_button(
                ui,
                tr(lang, "Go to Platforms →", "Перейти к платформам →"),
                theme.accent.tint15,
                theme.accent.tint25,
                theme.link,
                Some(theme.accent.tint45),
                16.0,
                7.0,
                13.0,
                8.0,
                false,
                false,
                None,
            )
            .clicked()
            {
                go_platforms = true;
            }
        });
    });

    if go_platforms {
        ui_state.main_view = ActiveMainView::Platforms;
    }
}

fn render_empty_pane_state(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let mut open_picker = false;

    ui.column().fill().center().gap(10).children(|ui| {
        ui_icon(
            ui,
            &mut runtime.icon_cache,
            UiIcon::Chat,
            36.0,
            theme.text2.alpha(0.35),
        );
        ui.text(tr(lang, "No channel selected", "Канал не выбран"))
            .text_size(14)
            .font_semibold()
            .text_color(theme.text);
        if styled_button(
            ui,
            tr(lang, "Add channel", "Добавить канал"),
            theme.accent.tint15,
            theme.accent.tint25,
            theme.link,
            Some(theme.accent.tint45),
            14.0,
            6.0,
            12.0,
            8.0,
            false,
            false,
            None,
        )
        .clicked()
        {
            open_picker = true;
        }
    });

    if open_picker {
        ui_state.open_add_channel(Some(panel_id.to_string()), None);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::{Duration, Instant};

    use cpui::{Context, Offscreen, Theme};
    use tempfile::TempDir;

    use super::selection;
    use crate::assets::fonts::build_registered_font_set;
    use crate::config::AppConfig;
    use crate::model::{
        AccountUpsert, ChatAuthor, ChatTheme, MessageKind, NormalizedChatMessage, Platform,
    };
    use crate::platforms::events::PlatformRuntimeEvent;
    use crate::runtime::{AppRuntime, RuntimeSignal, channel_buffer_key};
    use crate::store::{AccountStore, Database, MessageStore};
    use crate::ui::TwirChatApp;

    fn test_config(dir: &Path) -> AppConfig {
        let db_path = dir.join("db.sqlite").to_string_lossy().to_string();
        AppConfig::from_lookup(
            |k| match k {
                "DB_PATH" => Some(db_path.clone()),
                _ => None,
            },
            dir,
        )
    }

    fn make_msg(id: &str, channel: &str, text: &str, ts_ms: i64) -> NormalizedChatMessage {
        NormalizedChatMessage {
            id: id.to_string(),
            local_twitch_echo_id: None,
            platform: Platform::Twitch,
            channel_id: channel.to_string(),
            author: ChatAuthor {
                id: "100".to_string(),
                username: Some("satont".to_string()),
                display_name: "Satont".to_string(),
                color: Some("#3b82f6".to_string()),
                avatar_url: None,
                badges: Vec::new(),
            },
            text: text.to_string(),
            emotes: Vec::new(),
            timestamp_ms: ts_ms,
            kind: MessageKind::Message,
            metadata: None,
            reply: None,
            delivery: None,
        }
    }

    #[test]
    fn startup_persisted_messages_are_scrolled_to_latest_row_in_modern_and_compact() {
        for chat_theme in [ChatTheme::Modern, ChatTheme::Compact] {
            let tmp = TempDir::new().expect("tempdir");
            let cfg = test_config(tmp.path());
            {
                let db = Database::open(&cfg.db_path).expect("open db");
                AccountStore::new(db.clone())
                    .upsert(&AccountUpsert {
                        id: "acc-1".to_string(),
                        platform: Platform::Twitch,
                        platform_user_id: "100".to_string(),
                        username: "satont".to_string(),
                        display_name: "Satont".to_string(),
                        avatar_url: None,
                        access_token: "tok".to_string(),
                        refresh_token: None,
                        expires_at: None,
                        scopes: vec!["chat:read".to_string()],
                    })
                    .expect("upsert");
                let store = MessageStore::new(db);
                let msgs: Vec<NormalizedChatMessage> = (0..200)
                    .map(|i| {
                        let text = if i % 5 == 0 {
                            format!(
                                "Long wrapped message number {i} with plenty of text so row height differs significantly from the estimated row height in cpui virtual list rendering"
                            )
                        } else {
                            format!("Short msg {i}")
                        };
                        make_msg(&format!("m-{i}"), "satont", &text, 1_700_000_000_000 + i * 1000)
                    })
                    .collect();
                store.save_many(&msgs, None).expect("save_many");
            }

            let mut rt = AppRuntime::new(cfg, false).expect("runtime");
            rt.prefs.app_settings.chat_theme = chat_theme;
            let (font_set, reg_fonts) = build_registered_font_set(
                &rt.prefs.app_settings.font_family,
                &rt.prefs.app_settings.chat_font_family,
            );
            let mut app = TwirChatApp::new(rt, reg_fonts);
            let mut target = Offscreen::new(1280.0, 800.0, 1.0).expect("offscreen");
            let mut ctx = Context::new(Theme::dark());
            ctx.set_fonts(font_set);

            let t0 = Instant::now();
            for frame in 0..4 {
                ctx.input.time = Some(t0 + Duration::from_millis(frame * 16));
                let _ = ctx.frame(&mut target, &mut app);
            }

            let pane_id = app
                .ui_state
                .active_rendered_panes
                .iter()
                .next()
                .cloned()
                .expect("pane");
            let pane = app.ui_state.pane_mut(&pane_id);
            let (list_rect, visible_rows) = selection::visible_rendered_rows_for_pane(&pane_id);
            assert!(
                !pane.scroll_paused,
                "{chat_theme:?}: pane should not be scroll_paused on startup; list_rect={list_rect:?}, visible={visible_rows:?}"
            );
            assert!(
                visible_rows.contains(&199),
                "{chat_theme:?}: latest message (row 199) must be visible on startup; list_rect={list_rect:?}, visible={visible_rows:?}"
            );
        }
    }

    #[test]
    fn watched_channel_reopen_with_history_preload_keeps_latest_persisted_message_visible() {
        let tmp = TempDir::new().expect("tempdir");
        let cfg = test_config(tmp.path());

        // Session 1: open watched channel, receive older messages, send latest message, close.
        {
            let mut rt = AppRuntime::new(cfg.clone(), false).expect("rt1");
            let _ = rt
                .add_watched_channel(Platform::Twitch, "targetchan", true, None)
                .expect("add watched");
            for i in 180..200 {
                rt.ingest_message(
                    make_msg(
                        &format!("m-{i}"),
                        "targetchan",
                        &format!("Persisted msg {i}"),
                        1_700_000_000_000 + i * 1000,
                    ),
                    true,
                );
            }
            rt.flush_persistence();
        }

        // Session 2: reopen app, select watched tab, render startup frames, then receive
        // Twitch recent-messages ChatBatch containing older messages [0..180) + [180..200).
        let mut rt = AppRuntime::new(cfg, false).expect("rt2");
        let watched_id = rt
            .watched_channels
            .iter()
            .find(|w| w.channel_slug == "targetchan")
            .expect("watched")
            .id
            .clone();
        rt.select_tab(&watched_id);

        let (font_set, reg_fonts) = build_registered_font_set(
            &rt.prefs.app_settings.font_family,
            &rt.prefs.app_settings.chat_font_family,
        );
        let mut app = TwirChatApp::new(rt, reg_fonts);
        let mut target = Offscreen::new(1280.0, 800.0, 1.0).expect("offscreen");
        let mut ctx = Context::new(Theme::dark());
        ctx.set_fonts(font_set);

        let t0 = Instant::now();
        for frame in 0..3 {
            ctx.input.time = Some(t0 + Duration::from_millis(frame * 16));
            let _ = ctx.frame(&mut target, &mut app);
        }

        // Deliver async Twitch recent-messages preload (200 messages: 0..200).
        let preload_batch: Vec<NormalizedChatMessage> = (0..200)
            .map(|i| {
                make_msg(
                    &format!("m-{i}"),
                    "targetchan",
                    &format!("History msg {i}"),
                    1_700_000_000_000 + i * 1000,
                )
            })
            .collect();
        app.runtime.enqueue_signal(RuntimeSignal::PlatformEvent(
            PlatformRuntimeEvent::ChatBatch(preload_batch),
        ));
        for frame in 3..7 {
            ctx.input.time = Some(t0 + Duration::from_millis(frame * 16));
            let _ = ctx.frame(&mut target, &mut app);
        }

        let key = channel_buffer_key(Platform::Twitch, "targetchan");
        let buf = app.runtime.channel_messages.get(&key).expect("buf");
        assert_eq!(buf.len(), 200);
        assert_eq!(
            buf.back().expect("last").message.id,
            "m-199",
            "latest persisted message must remain at the bottom of the buffer after ChatBatch"
        );

        let pane_id = app
            .ui_state
            .active_rendered_panes
            .iter()
            .next()
            .cloned()
            .expect("pane");
        let pane = app.ui_state.pane_mut(&pane_id);
        let (list_rect, visible_rows) = selection::visible_rendered_rows_for_pane(&pane_id);
        assert!(
            !pane.scroll_paused,
            "pane must stay unpaused after ChatBatch; list_rect={list_rect:?}, visible={visible_rows:?}"
        );
        assert!(
            visible_rows.contains(&199),
            "latest message (row 199) must remain visible at bottom of chat after ChatBatch; list_rect={list_rect:?}, visible={visible_rows:?}"
        );
    }

    #[test]
    fn non_overflowing_chat_stays_scrolled_to_latest_when_history_preload_prepends_older_rows() {
        let tmp = TempDir::new().expect("tempdir");
        let cfg = test_config(tmp.path());

        // Session 1: only 5 messages persisted (shorter than viewport).
        {
            let mut rt = AppRuntime::new(cfg.clone(), false).expect("rt1");
            let _ = rt
                .add_watched_channel(Platform::Twitch, "smallchan", true, None)
                .expect("add watched");
            for i in 195..200 {
                rt.ingest_message(
                    make_msg(
                        &format!("s-{i}"),
                        "smallchan",
                        &format!("Recent sent msg {i}"),
                        1_700_000_000_000 + i * 1000,
                    ),
                    true,
                );
            }
            rt.flush_persistence();
        }

        // Session 2: reopen, render 5 messages (no overflow), then receive 200-msg ChatBatch.
        let mut rt = AppRuntime::new(cfg, false).expect("rt2");
        let watched_id = rt
            .watched_channels
            .iter()
            .find(|w| w.channel_slug == "smallchan")
            .expect("watched")
            .id
            .clone();
        rt.select_tab(&watched_id);

        let (font_set, reg_fonts) = build_registered_font_set(
            &rt.prefs.app_settings.font_family,
            &rt.prefs.app_settings.chat_font_family,
        );
        let mut app = TwirChatApp::new(rt, reg_fonts);
        let mut target = Offscreen::new(1280.0, 800.0, 1.0).expect("offscreen");
        let mut ctx = Context::new(Theme::dark());
        ctx.set_fonts(font_set);

        let t0 = Instant::now();
        for frame in 0..3 {
            ctx.input.time = Some(t0 + Duration::from_millis(frame * 16));
            let _ = ctx.frame(&mut target, &mut app);
        }

        let preload_batch: Vec<NormalizedChatMessage> = (0..200)
            .map(|i| {
                make_msg(
                    &format!("s-{i}"),
                    "smallchan",
                    &format!("History msg {i}"),
                    1_700_000_000_000 + i * 1000,
                )
            })
            .collect();
        app.runtime.enqueue_signal(RuntimeSignal::PlatformEvent(
            PlatformRuntimeEvent::ChatBatch(preload_batch),
        ));
        for frame in 3..7 {
            ctx.input.time = Some(t0 + Duration::from_millis(frame * 16));
            let _ = ctx.frame(&mut target, &mut app);
        }

        let pane_id = app
            .ui_state
            .active_rendered_panes
            .iter()
            .next()
            .cloned()
            .expect("pane");
        let pane = app.ui_state.pane_mut(&pane_id);
        let (list_rect, visible_rows) = selection::visible_rendered_rows_for_pane(&pane_id);
        assert!(
            !pane.scroll_paused,
            "pane must stay unpaused when history prepends into a short chat; list_rect={list_rect:?}, visible={visible_rows:?}"
        );
        assert!(
            visible_rows.contains(&199),
            "latest message (row 199) must remain visible at bottom; list_rect={list_rect:?}, visible={visible_rows:?}"
        );
    }
}
