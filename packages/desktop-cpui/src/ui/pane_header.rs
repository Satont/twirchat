use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use cpui::{Align, Color, CursorIcon, Key, Place, Scrollbar, Side, Ui};

use crate::assets::UiIcon;
use crate::domain::sanitize_display_text;
use crate::i18n::{combined_feed_title, live_viewers_badge, search_matches_count, tr};
use crate::integrations::TwirNowPlayingTrack;
use crate::model::{
    ChatHeaderAction, Language, PanelContent, Platform, PlatformStatus, SplitDirection,
    StreamStatus, WatchedChannel,
};
use crate::net::http::now_unix_ms;
use crate::platforms::events::PinnedChatMessage;
use crate::runtime::{AppRuntime, HOME_TAB_ID, channel_buffer_key};
use crate::ui::state::{ModalKind, PaneDragState, UiState};
use crate::ui::widgets::{
    avatar_circle, clicked_outside_rects, form_input_autofocus, format_viewer_count, hairline_h,
    header_icon_button, menu_item_row, ui_icon,
};

const NOW_PLAYING_COPY_FEEDBACK_TTL: Duration = Duration::from_secs(2);

/// Combined live stream summary for multi-channel panes (`Home` / `My channels` and `Feed`),
/// matching GPUIX `channel-viewers.ts` + `ChatPaneHeader.tsx`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombinedHeaderViewers {
    pub total_viewers: u64,
    pub live_count: usize,
    pub live_channels: Vec<(String, Option<u64>, Option<String>, String)>,
}

/// Deduplicates display names case-insensitively and joins them with `", "` (matching GPUIX
/// `ChatView.tsx` `headerNames`).
pub fn format_header_channel_names(channels: &[(Platform, String, String)]) -> String {
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    for (_, display, norm) in channels {
        let raw = if display.trim().is_empty() {
            norm.as_str()
        } else {
            display.as_str()
        };
        let clean = sanitize_display_text(raw);
        let clean = clean.trim();
        if clean.is_empty() {
            continue;
        }
        if seen.insert(clean.to_lowercase()) {
            names.push(clean.to_string());
        }
    }
    names.join(", ")
}

/// Aggregates live viewer totals and live stream details across `channels` from `statuses`.
/// Returns `None` when none of the channels is currently live.
pub fn resolve_combined_header_viewers(
    channels: &[(Platform, String, String)],
    statuses: &HashMap<(Platform, String), StreamStatus>,
) -> Option<CombinedHeaderViewers> {
    let mut total_viewers: u64 = 0;
    let mut live_channels = Vec::new();
    let mut seen = HashSet::new();
    for (platform, display, norm) in channels {
        let key = (*platform, platform.normalize_channel_id(norm));
        if !seen.insert(key.clone()) {
            continue;
        }
        if let Some(st) = statuses.get(&key)
            && st.is_live
        {
            total_viewers = total_viewers.saturating_add(st.viewer_count.unwrap_or(0));
            let label = if display.trim().is_empty() {
                norm.clone()
            } else {
                display.clone()
            };
            live_channels.push((
                label,
                st.viewer_count,
                st.category_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
                st.title.trim().to_string(),
            ));
        }
    }
    if live_channels.is_empty() {
        None
    } else {
        Some(CombinedHeaderViewers {
            total_viewers,
            live_count: live_channels.len(),
            live_channels,
        })
    }
}

/// Builds a readable multi-line tooltip summarizing live channels, viewer counts, categories,
/// and stream titles for Home/Feed headers.
pub fn format_combined_viewers_tooltip(
    lang: Language,
    viewers: &CombinedHeaderViewers,
    hide_viewers: bool,
) -> String {
    let mut lines = Vec::with_capacity(viewers.live_channels.len() + 1);
    if !hide_viewers {
        let total = format_viewer_count(viewers.total_viewers);
        let summary = match lang {
            Language::En => {
                let ch = if viewers.live_count == 1 {
                    "channel"
                } else {
                    "channels"
                };
                format!("{total} viewers on {} {ch}", viewers.live_count)
            }
            Language::Ru => {
                let ch = crate::i18n::plural_ru(viewers.live_count, "канале", "каналах", "каналах");
                format!("{total} зрителей на {} {ch}", viewers.live_count)
            }
        };
        lines.push(summary);
    }
    for (name, count, cat, title) in &viewers.live_channels {
        let mut parts = vec![name.clone()];
        if !hide_viewers && let Some(c) = count {
            parts.push(format_viewer_count(*c));
        }
        if let Some(c) = cat {
            parts.push(c.clone());
        }
        if !title.is_empty() {
            parts.push(title.clone());
        }
        lines.push(parts.join(" · "));
    }
    lines.join("\n")
}

/// A text or clickable URL segment inside a pinned chat message banner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinnedTextSegment {
    Text(String),
    Url(String),
}

/// Splits a pinned chat message body into alternating plain text and clickable `http(s)://` URLs.
pub fn split_pinned_text_segments(text: &str) -> Vec<PinnedTextSegment> {
    let mut out = Vec::new();
    let mut plain = String::new();
    for (idx, word) in text.split(' ').enumerate() {
        let leading_space = if idx > 0 { " " } else { "" };
        if let Some((prefix, url, suffix)) = extract_http_url_token(word) {
            plain.push_str(leading_space);
            plain.push_str(prefix);
            if !plain.is_empty() {
                out.push(PinnedTextSegment::Text(std::mem::take(&mut plain)));
            }
            out.push(PinnedTextSegment::Url(url.to_string()));
            if !suffix.is_empty() {
                plain.push_str(suffix);
            }
        } else {
            plain.push_str(leading_space);
            plain.push_str(word);
        }
    }
    if !plain.is_empty() {
        out.push(PinnedTextSegment::Text(plain));
    }
    out
}

fn extract_http_url_token(word: &str) -> Option<(&str, &str, &str)> {
    let start = word.find("https://").or_else(|| word.find("http://"))?;
    let prefix = &word[..start];
    let rest = &word[start..];
    let trimmed = rest.trim_end_matches(['.', ',', ';', '!', '?', ')', ']', '>']);
    if trimmed.len() <= "http://a".len() {
        return None;
    }
    let parsed = url::Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return None;
    }
    let suffix = &rest[trimmed.len()..];
    Some((prefix, trimmed, suffix))
}

/// Resolves the active non-expired pinned chat message for a pane (`Main` or `Watched`).
pub fn resolve_pane_pinned_message(
    runtime: &AppRuntime,
    content: &PanelContent,
    watched_ch: Option<&WatchedChannel>,
    now_ms: i64,
) -> Option<PinnedChatMessage> {
    match content {
        PanelContent::Watched { .. } => {
            let wc = watched_ch?;
            let key = channel_buffer_key(wc.platform, &wc.channel_slug);
            runtime
                .pinned_messages
                .get(&key)
                .filter(|p| !p.is_expired(now_ms))
                .cloned()
        }
        PanelContent::Main => {
            if let Some((slug, _)) = runtime.home_twitch_channel() {
                let key = channel_buffer_key(Platform::Twitch, &slug);
                if let Some(pin) = runtime
                    .pinned_messages
                    .get(&key)
                    .filter(|p| !p.is_expired(now_ms))
                {
                    return Some(pin.clone());
                }
            }
            for (platform, _, norm) in runtime.home_header_channels() {
                let key = channel_buffer_key(platform, &norm);
                if let Some(pin) = runtime
                    .pinned_messages
                    .get(&key)
                    .filter(|p| !p.is_expired(now_ms))
                {
                    return Some(pin.clone());
                }
            }
            None
        }
        PanelContent::Feed { .. } | PanelContent::Empty => None,
    }
}

/// Resolves the active Twir Now Playing track for a pane (`Main` or `Watched`) when enabled.
pub fn resolve_pane_now_playing(
    runtime: &AppRuntime,
    content: &PanelContent,
    watched_ch: Option<&WatchedChannel>,
) -> Option<TwirNowPlayingTrack> {
    if !runtime.prefs.app_settings.twir_now_playing_enabled {
        return None;
    }
    match content {
        PanelContent::Main => runtime.now_playing.get(HOME_TAB_ID).cloned().or_else(|| {
            runtime.home_twitch_channel().and_then(|(slug, _)| {
                let key = channel_buffer_key(Platform::Twitch, &slug);
                runtime.now_playing.get(&key).cloned()
            })
        }),
        PanelContent::Watched { .. } => {
            let wc = watched_ch?;
            let key = channel_buffer_key(wc.platform, &wc.channel_slug);
            runtime.now_playing.get(&key).cloned()
        }
        PanelContent::Feed { .. } | PanelContent::Empty => None,
    }
}

/// Resolves the primary watched channel and buffer key for a panel.
pub fn resolve_panel_channel(
    runtime: &AppRuntime,
    content: &PanelContent,
) -> (Option<WatchedChannel>, Option<String>, Option<String>) {
    match content {
        PanelContent::Main => (None, Some(HOME_TAB_ID.to_string()), None),
        PanelContent::Watched {
            channel_id,
            account_id,
        } => {
            if let Some(wc) = runtime.watched_channel_by_id(channel_id).cloned() {
                let key = channel_buffer_key(wc.platform, &wc.buffer_channel_id());
                (Some(wc), Some(key), account_id.clone())
            } else {
                (None, None, account_id.clone())
            }
        }
        PanelContent::Feed { sources } => {
            let first_wc = sources
                .first()
                .and_then(|s| runtime.watched_channel_by_id(&s.channel_id).cloned());
            let key = first_wc
                .as_ref()
                .map(|wc| channel_buffer_key(wc.platform, &wc.buffer_channel_id()));
            (first_wc, key, None)
        }
        PanelContent::Empty => (None, None, None),
    }
}

/// Renders `ChatPaneHeader` and its stacked sub-header bars (RoomState, Pinned/Now-Playing,
/// In-Pane Search `Ctrl+F`, Mentions-only banner, and Inline Pane Filters drawer).
pub fn render_pane_header_and_subbars(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    content: &PanelContent,
    total_panels: usize,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let (watched_ch, buffer_key, pane_account_id) = resolve_panel_channel(runtime, content);
    let hide_viewers = runtime.is_streamer_mode_active()
        && runtime.prefs.streamer_mode.hide_viewer_count_and_duration;
    let pinned_actions = runtime.prefs.app_settings.chat_header_actions.clone();
    let twitch_activities_channel: Option<String> = match content {
        PanelContent::Watched { .. } => watched_ch
            .as_ref()
            .filter(|wc| wc.platform == Platform::Twitch)
            .map(|wc| wc.channel_slug.clone()),
        PanelContent::Main => runtime.home_twitch_channel().map(|(slug, _)| slug),
        PanelContent::Feed { .. } | PanelContent::Empty => None,
    };

    let stream_status = watched_ch.as_ref().and_then(|wc| {
        let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
        runtime.stream_statuses.get(&(wc.platform, norm)).cloned()
    });
    let room_state = match content {
        PanelContent::Feed { .. } | PanelContent::Empty => None,
        PanelContent::Watched { .. } => watched_ch.as_ref().and_then(|wc| {
            let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
            runtime.room_states.get(&(wc.platform, norm)).cloned()
        }),
        PanelContent::Main => {
            let preferred = ui_state.pane_mut(panel_id).home_send_platform;
            let preferred_state = runtime.active_accounts.get(&preferred).and_then(|acc| {
                let norm = preferred.normalize_channel_id(&acc.username);
                runtime.room_states.get(&(preferred, norm)).cloned()
            });
            preferred_state.or_else(|| {
                runtime.active_accounts.iter().find_map(|(&plat, acc)| {
                    let norm = plat.normalize_channel_id(&acc.username);
                    runtime.room_states.get(&(plat, norm)).cloned()
                })
            })
        }
    };
    let sender_account = watched_ch.as_ref().and_then(|wc| {
        runtime.resolve_pane_sender(wc.platform, pane_account_id.as_deref(), Some(&wc.id))
    });
    let is_read_only = watched_ch.is_some() && sender_account.is_none();
    let custom_pane_account = pane_account_id
        .as_deref()
        .and_then(|aid| runtime.accounts.iter().find(|a| a.id == aid).cloned());

    let pane_state = ui_state.pane_mut(panel_id);
    let is_paused = pane_state.is_paused();
    let mentions_only = pane_state.mentions_only;
    let search_open = pane_state.search_open;
    let filters_open = pane_state.filters_open;
    let mod_mode = pane_state.moderation_mode;
    let more_open = pane_state.more_menu_open;

    let mut toggle_pause = false;
    let mut toggle_mentions = false;
    let mut toggle_search = false;
    let mut toggle_filters = false;
    let mut toggle_mod = false;
    let mut toggle_more = false;
    let mut toggle_sender_menu = false;
    let mut start_pane_drag: Option<(f32, f32)> = None;
    let mut open_modal: Option<ModalKind> = None;
    let mut move_plugin_to_home: Option<String> = None;
    let mut more_btn_resp: Option<cpui::Response> = None;

    let header_bg = theme
        .chat_header_background
        .unwrap_or(Color::hex(0x000000).alpha(0.0));

    ui.column().w_fill().bg(header_bg).children(|ui| {
        ui.row()
            .w_fill()
            .min_h(34)
            .py(4)
            .pl(10)
            .pr(8)
            .gap(6)
            .items_center()
            .children(|ui| {
                // Left metadata cluster
                ui.row()
                    .w_fill()
                    .gap(6)
                    .items_center()
                    .overflow_hidden()
                    .children(|ui| {
                        if total_panels > 1 {
                            let (_, grip_resp) = ui
                                .row()
                                .size(18, 24)
                                .rounded(4)
                                .center()
                                .hover(|s| s.bg(theme.fill_hover))
                                .children_with_response(|ui| {
                                    ui_icon(
                                        ui,
                                        &mut runtime.icon_cache,
                                        UiIcon::Grip,
                                        12.0,
                                        theme.text2,
                                    );
                                });
                            if grip_resp.hovered() {
                                ui.set_cursor(CursorIcon::Grab);
                            }
                            if grip_resp.pressed()
                                && ui_state.pane_drag.is_none()
                                && let Some((px, py)) = ui.input().pointer
                            {
                                start_pane_drag = Some((px, py));
                            }
                        }

                        match content {
                            PanelContent::Watched { .. } => {
                                if let Some(wc) = &watched_ch {
                                    if wc.is_plugin_transport() {
                                        let conn_status = runtime
                                            .connection_states
                                            .get(&wc.id)
                                            .map(|state| state.status)
                                            .unwrap_or(PlatformStatus::Disconnected);
                                        let dot_color = match conn_status {
                                            PlatformStatus::Connected => theme.semantic.success,
                                            PlatformStatus::Connecting => theme.semantic.warning,
                                            PlatformStatus::Error => theme.semantic.error,
                                            PlatformStatus::Disconnected => theme.text2,
                                        };
                                        ui.row().size(7, 7).rounded_full().bg(dot_color);
                                        if let Some(tname) = wc
                                            .transport_name
                                            .as_deref()
                                            .map(str::trim)
                                            .filter(|s| !s.is_empty())
                                        {
                                            ui.text(tname).text_size(11).text_color(theme.text2);
                                            ui.text("·")
                                                .text_size(11)
                                                .text_color(theme.text2.alpha(0.6));
                                        }
                                        ui.text(&wc.display_name)
                                            .text_size(11)
                                            .font_medium()
                                            .text_color(theme.text)
                                            .truncate();
                                    } else {
                                        let is_live =
                                            stream_status.as_ref().is_some_and(|s| s.is_live);
                                        let dot_color = if is_live {
                                            theme.semantic.success
                                        } else {
                                            theme.text2
                                        };
                                        ui.row().size(7, 7).rounded_full().bg(dot_color);

                                        if let Some(status) = &stream_status
                                            && status.is_live
                                        {
                                            if !hide_viewers
                                                && let Some(viewers) = status.viewer_count
                                            {
                                                ui.text("·")
                                                    .text_size(11)
                                                    .text_color(theme.text2.alpha(0.6));
                                                ui.text(live_viewers_badge(lang, viewers))
                                                    .text_size(11)
                                                    .font_semibold()
                                                    .text_color(theme.semantic.success);
                                            }
                                            if let Some(cat) = status
                                                .category_name
                                                .as_deref()
                                                .filter(|s| !s.is_empty())
                                            {
                                                ui.text("·")
                                                    .text_size(11)
                                                    .text_color(theme.text2.alpha(0.6));
                                                ui.row().max_w(200).children(|ui| {
                                                    ui.text(cat)
                                                        .text_size(11)
                                                        .text_color(theme.text2)
                                                        .truncate();
                                                });
                                            }
                                            if !status.title.is_empty() {
                                                ui.text("·")
                                                    .text_size(11)
                                                    .text_color(theme.text2.alpha(0.6));
                                                let (_, title_resp) = ui
                                                    .row()
                                                    .w_fill()
                                                    .overflow_hidden()
                                                    .children_with_response(|ui| {
                                                        ui.text(&status.title)
                                                            .text_size(11)
                                                            .text_color(theme.text2)
                                                            .truncate()
                                                            .w_fill();
                                                    });
                                                ui.tooltip(&title_resp, &status.title);
                                            }
                                        } else {
                                            ui.text(tr(lang, "Offline", "Не в сети"))
                                                .text_size(11)
                                                .text_color(theme.text2);
                                            ui.text("·")
                                                .text_size(11)
                                                .text_color(theme.text2.alpha(0.6));
                                            ui.text(&wc.display_name)
                                                .text_size(11)
                                                .font_medium()
                                                .text_color(theme.text2)
                                                .truncate();
                                        }
                                    }

                                    if is_read_only {
                                        ui.row()
                                            .px(7)
                                            .py(2)
                                            .rounded(10)
                                            .border(1, theme.border)
                                            .children(|ui| {
                                                ui.text(tr(lang, "Read-only", "Только чтение"))
                                                    .text_size(11)
                                                    .text_color(theme.text2);
                                            });
                                    }

                                    if wc.is_plugin_transport()
                                        && !runtime.is_home_plugin_channel(&wc.id)
                                    {
                                        let (_, move_resp) = ui
                                            .row()
                                            .px(7)
                                            .py(2)
                                            .rounded(10)
                                            .bg(theme.accent.tint15)
                                            .border(1, theme.accent.tint45)
                                            .hover(|s| s.bg(theme.accent.tint25))
                                            .children_with_response(|ui| {
                                                ui.text(tr(
                                                    lang,
                                                    "Move to My channels",
                                                    "В «Мои каналы»",
                                                ))
                                                .text_size(11)
                                                .font_medium()
                                                .text_color(theme.accent.light);
                                            });
                                        if move_resp.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if move_resp.clicked() {
                                            move_plugin_to_home = Some(wc.id.clone());
                                        }
                                    }

                                    if let Some(acc) = &custom_pane_account {
                                        let (_, chip_resp) = ui
                                            .row()
                                            .h(22)
                                            .pl(3)
                                            .pr(8)
                                            .gap(5)
                                            .rounded(11)
                                            .bg(theme.fill)
                                            .hover(|s| s.bg(theme.fill_hover))
                                            .items_center()
                                            .children_with_response(|ui| {
                                                let rt_handle = runtime.tokio_rt.handle();
                                                avatar_circle(
                                                    ui,
                                                    &mut runtime.image_cache,
                                                    Some(rt_handle),
                                                    acc.avatar_url.as_deref(),
                                                    &acc.display_name,
                                                    None,
                                                    16.0,
                                                );
                                                ui.text(format!("@{}", acc.username))
                                                    .text_size(11)
                                                    .font_semibold()
                                                    .text_color(theme.text)
                                                    .truncate();
                                            });
                                        if chip_resp.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        ui.tooltip(
                                            &chip_resp,
                                            tr(
                                                lang,
                                                "Change sender account",
                                                "Сменить аккаунт отправки",
                                            ),
                                        );
                                        if chip_resp.clicked() {
                                            toggle_sender_menu = true;
                                        }
                                    }
                                }
                            }
                            PanelContent::Main => {
                                let home_channels = runtime.home_header_channels();
                                let names = format_header_channel_names(&home_channels);
                                let combined = resolve_combined_header_viewers(
                                    &home_channels,
                                    &runtime.stream_statuses,
                                );
                                render_combined_header_summary(
                                    ui,
                                    &theme,
                                    lang,
                                    &names,
                                    tr(lang, "My channels", "Мои каналы"),
                                    combined.as_ref(),
                                    hide_viewers,
                                );
                            }
                            PanelContent::Feed { sources } => {
                                let feed_channels: Vec<(Platform, String, String)> = sources
                                    .iter()
                                    .filter_map(|s| runtime.watched_channel_by_id(&s.channel_id))
                                    .map(|wc| {
                                        let norm =
                                            wc.platform.normalize_channel_id(&wc.channel_slug);
                                        (wc.platform, wc.display_name.clone(), norm)
                                    })
                                    .collect();
                                let names = format_header_channel_names(&feed_channels);
                                let combined = resolve_combined_header_viewers(
                                    &feed_channels,
                                    &runtime.stream_statuses,
                                );
                                let fallback = combined_feed_title(lang, sources.len());
                                render_combined_header_summary(
                                    ui,
                                    &theme,
                                    lang,
                                    &names,
                                    &fallback,
                                    combined.as_ref(),
                                    hide_viewers,
                                );
                            }
                            PanelContent::Empty => {
                                ui.text(tr(lang, "Empty pane", "Пустая панель"))
                                    .text_size(11)
                                    .text_color(theme.text2);
                            }
                        }
                    });

                // Right action buttons cluster (canonical GPUIX ChatHeaderAction::ALL order)
                ui.row().gap(2).items_center().children(|ui| {
                    for action in ChatHeaderAction::ALL {
                        if !pinned_actions.contains(&action) {
                            continue;
                        }
                        match action {
                            ChatHeaderAction::History => {
                                if header_icon_button(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    UiIcon::Clock,
                                    false,
                                    tr(lang, "Chat history", "История чата"),
                                )
                                .clicked()
                                {
                                    open_modal = Some(ModalKind::ChatHistory {
                                        platform: watched_ch.as_ref().map(|w| w.platform),
                                        channel_id: watched_ch
                                            .as_ref()
                                            .map(|w| w.channel_slug.clone()),
                                    });
                                }
                            }
                            ChatHeaderAction::Activities => {
                                if let Some(ch_slug) = &twitch_activities_channel
                                    && header_icon_button(
                                        ui,
                                        &mut runtime.icon_cache,
                                        &theme,
                                        UiIcon::Globe,
                                        false,
                                        tr(lang, "Channel activities", "Активности канала"),
                                    )
                                    .clicked()
                                {
                                    open_modal = Some(ModalKind::TwitchActivities {
                                        channel_id: ch_slug.clone(),
                                    });
                                }
                            }
                            ChatHeaderAction::Whispers => {
                                if header_icon_button(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    UiIcon::Reply,
                                    false,
                                    tr(lang, "Whispers", "Шёпоты"),
                                )
                                .clicked()
                                {
                                    open_modal = Some(ModalKind::Whispers);
                                }
                            }
                            ChatHeaderAction::Filters => {
                                if header_icon_button(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    UiIcon::Sliders,
                                    filters_open,
                                    tr(lang, "Message filters", "Фильтры сообщений"),
                                )
                                .clicked()
                                {
                                    toggle_filters = true;
                                }
                            }
                            ChatHeaderAction::Moderation => {
                                if header_icon_button(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    UiIcon::Ban,
                                    mod_mode,
                                    tr(lang, "Moderation buttons", "Кнопки модерации"),
                                )
                                .clicked()
                                {
                                    toggle_mod = true;
                                }
                            }
                            ChatHeaderAction::Search => {
                                if header_icon_button(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    UiIcon::Search,
                                    search_open,
                                    tr(
                                        lang,
                                        "Search messages (Ctrl+F)",
                                        "Поиск сообщений (Ctrl+F)",
                                    ),
                                )
                                .clicked()
                                {
                                    toggle_search = true;
                                }
                            }
                            ChatHeaderAction::Chatters => {
                                if let Some(wc) = &watched_ch
                                    && header_icon_button(
                                        ui,
                                        &mut runtime.icon_cache,
                                        &theme,
                                        UiIcon::Users,
                                        false,
                                        tr(lang, "Chatters", "Зрители"),
                                    )
                                    .clicked()
                                {
                                    open_modal = Some(ModalKind::Chatters {
                                        platform: wc.platform,
                                        channel_id: wc.channel_slug.clone(),
                                    });
                                }
                            }
                            ChatHeaderAction::Settings => {
                                if header_icon_button(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    UiIcon::Settings,
                                    false,
                                    tr(lang, "Chat appearance", "Оформление чата"),
                                )
                                .clicked()
                                {
                                    open_modal = Some(ModalKind::ChatAppearance);
                                }
                            }
                        }
                    }

                    // Default core 3 buttons: Pause/Play, Mentions, More
                    if header_icon_button(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        if is_paused {
                            UiIcon::Play
                        } else {
                            UiIcon::Pause
                        },
                        is_paused,
                        if is_paused {
                            tr(lang, "Resume live chat", "Вернуться к эфиру")
                        } else {
                            tr(lang, "Pause live chat", "Приостановить чат")
                        },
                    )
                    .clicked()
                    {
                        toggle_pause = true;
                    }

                    if header_icon_button(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        UiIcon::Bell,
                        mentions_only,
                        tr(lang, "Mentions only", "Только упоминания"),
                    )
                    .clicked()
                    {
                        toggle_mentions = true;
                    }

                    let more_resp = header_icon_button(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        UiIcon::MoreVertical,
                        more_open,
                        tr(lang, "Pane actions", "Действия панели"),
                    );
                    if more_resp.clicked() {
                        toggle_more = true;
                    }
                    more_btn_resp = Some(more_resp);
                });
            });

        hairline_h(ui, theme.border);
    });

    // Apply header toggle actions
    if toggle_pause {
        let p = ui_state.pane_mut(panel_id);
        if p.is_paused() {
            p.manual_paused = false;
            p.scroll_paused = false;
            p.missed_while_paused = 0;
            p.scroll_to_end_next = true;
        } else {
            p.manual_paused = true;
        }
    }
    if toggle_mentions {
        let p = ui_state.pane_mut(panel_id);
        p.mentions_only = !p.mentions_only;
    }
    if toggle_search {
        let p = ui_state.pane_mut(panel_id);
        p.search_open = !p.search_open;
        if p.search_open {
            p.focus_search_next = true;
        } else {
            p.update_search_query(String::new());
        }
    }
    if toggle_filters {
        let p = ui_state.pane_mut(panel_id);
        p.filters_open = !p.filters_open;
    }
    if toggle_mod {
        let p = ui_state.pane_mut(panel_id);
        p.moderation_mode = !p.moderation_mode;
    }
    if toggle_more {
        let p = ui_state.pane_mut(panel_id);
        p.more_menu_open = !p.more_menu_open;
    }
    if toggle_sender_menu {
        let p = ui_state.pane_mut(panel_id);
        p.sender_menu_open = !p.sender_menu_open;
        if p.sender_menu_open {
            p.emote_picker_open = false;
            p.more_menu_open = false;
        }
    }
    if let Some((sx, sy)) = start_pane_drag {
        ui_state.pane_drag = Some(PaneDragState {
            source_panel_id: panel_id.to_string(),
            start_x: sx,
            start_y: sy,
            active: false,
            target_panel_id: None,
            dock_side: None,
        });
    }
    if let Some(m) = open_modal {
        ui_state.modal = m;
    }
    if let Some(wid) = move_plugin_to_home {
        let active_tab = runtime.active_tab_id.clone();
        if let Err(err) = runtime.move_plugin_channel_to_home(&wid, &active_tab, panel_id) {
            runtime.push_toast(err, true);
        }
    }

    // Anchored More dropdown menu
    if ui_state.pane_mut(panel_id).more_menu_open
        && let Some(anchor) = more_btn_resp
    {
        render_pane_more_menu(
            ui,
            runtime,
            ui_state,
            panel_id,
            content,
            &anchor,
            &pinned_actions,
            watched_ch.as_ref(),
            twitch_activities_channel.as_deref(),
            buffer_key.as_deref(),
            total_panels,
        );
    }

    // Sub-header 1: RoomState bar
    if let Some(rs) = &room_state {
        let mut pills: Vec<String> = Vec::new();
        if rs.slow_seconds > 0 {
            pills.push(match lang {
                crate::model::Language::En => format!("Slow {}s", rs.slow_seconds),
                crate::model::Language::Ru => format!("Медленный {} с", rs.slow_seconds),
            });
        }
        if let Some(mins) = rs.followers_only_minutes {
            if mins == 0 {
                pills.push(tr(lang, "Followers-only", "Только фолловеры").to_string());
            } else {
                pills.push(match lang {
                    crate::model::Language::En => format!("Followers {mins}m"),
                    crate::model::Language::Ru => format!("Фолловеры ({mins} мин)"),
                });
            }
        }
        if rs.subscribers_only {
            pills.push(tr(lang, "Sub-only", "Только подписчики").to_string());
        }
        if rs.emote_only {
            pills.push(tr(lang, "Emote-only", "Только эмоуты").to_string());
        }
        if rs.unique_chat {
            pills.push(tr(lang, "R9K", "Уникальные сообщения").to_string());
        }
        if !pills.is_empty() {
            ui.column().w_fill().bg(theme.surface).children(|ui| {
                ui.row()
                    .w_fill()
                    .px(12)
                    .py(5)
                    .gap(8)
                    .items_center()
                    .children(|ui| {
                        for pill in &pills {
                            ui.text(pill).text_size(11).text_color(theme.text2);
                        }
                    });
                hairline_h(ui, theme.border);
            });
        }
    }

    // Sub-header 2a: Pinned chat message bar (separate from Now Playing, matching GPUIX)
    if let Some(pin) =
        resolve_pane_pinned_message(runtime, content, watched_ch.as_ref(), now_unix_ms())
    {
        let dismiss_key = pin.dismiss_key();
        let dismissed = ui_state.pane_mut(panel_id).dismissed_pinned_id.clone();
        if dismissed.as_deref() != Some(dismiss_key.as_str()) {
            let mut dismiss = false;
            let mut open_url: Option<String> = None;
            let mut open_activities = false;
            let full_display = pin.display_text();
            let segments = split_pinned_text_segments(&pin.text);

            ui.column().w_fill().bg(theme.surface).children(|ui| {
                ui.row()
                    .w_fill()
                    .px(8)
                    .py(6)
                    .gap(6)
                    .items_center()
                    .children(|ui| {
                        let (_, body_resp) = ui
                            .row()
                            .w_fill()
                            .gap(6)
                            .items_center()
                            .overflow_hidden()
                            .children_with_response(|ui| {
                                ui_icon(
                                    ui,
                                    &mut runtime.icon_cache,
                                    UiIcon::Pin,
                                    14.0,
                                    theme.text2,
                                );
                                ui.row()
                                    .w_fill()
                                    .gap(0)
                                    .items_center()
                                    .overflow_hidden()
                                    .children(|ui| {
                                        if !pin.author_name.is_empty() {
                                            ui.text(format!("{}: ", pin.author_name))
                                                .text_size(12)
                                                .text_color(theme.text);
                                        }
                                        for seg in &segments {
                                            match seg {
                                                PinnedTextSegment::Text(txt) => {
                                                    ui.text(txt)
                                                        .text_size(12)
                                                        .text_color(theme.text)
                                                        .truncate();
                                                }
                                                PinnedTextSegment::Url(url) => {
                                                    let (_, link_resp) = ui
                                                        .row()
                                                        .px(2)
                                                        .rounded(3)
                                                        .hover(|s| s.bg(theme.fill_hover))
                                                        .children_with_response(|ui| {
                                                            ui.text(url)
                                                                .text_size(12)
                                                                .text_color(theme.text)
                                                                .truncate();
                                                        });
                                                    if link_resp.hovered() {
                                                        ui.set_cursor(CursorIcon::Pointer);
                                                    }
                                                    ui.tooltip(&link_resp, url);
                                                    if link_resp.clicked() {
                                                        open_url = Some(url.clone());
                                                    }
                                                }
                                            }
                                        }
                                    });
                            });
                        ui.tooltip(&body_resp, &full_display);
                        if open_url.is_none()
                            && twitch_activities_channel.is_some()
                            && body_resp.hovered()
                        {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if open_url.is_none()
                            && twitch_activities_channel.is_some()
                            && body_resp.clicked()
                        {
                            open_activities = true;
                        }

                        if header_icon_button(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            UiIcon::Close,
                            false,
                            tr(lang, "Hide pinned message", "Скрыть закреплённое сообщение"),
                        )
                        .clicked()
                        {
                            dismiss = true;
                        }
                    });
                hairline_h(ui, theme.border);
            });

            if let Some(url) = open_url {
                runtime.open_url_in_browser(url);
            } else if open_activities && let Some(ch_slug) = &twitch_activities_channel {
                ui_state.modal = ModalKind::TwitchActivities {
                    channel_id: ch_slug.clone(),
                };
            }
            if dismiss {
                ui_state.pane_mut(panel_id).dismissed_pinned_id = Some(dismiss_key);
            }
        }
    }

    // Sub-header 2a: Live Poll / Prediction compact banners (clickable -> TwitchActivities)
    if let Some(ch_slug) = &twitch_activities_channel {
        let key = channel_buffer_key(Platform::Twitch, ch_slug);
        if let Some(poll) = runtime.active_polls.get(&key).cloned() {
            let mut open_polls = false;
            ui.column().w_fill().bg(theme.accent.tint10).children(|ui| {
                let (_, r) = ui
                    .row()
                    .w_fill()
                    .px(10)
                    .py(5)
                    .gap(6)
                    .items_center()
                    .hover(|s| s.bg(theme.accent.tint15))
                    .children_with_response(|ui| {
                        ui.text(tr(lang, "POLL", "ОПРОС"))
                            .text_size(10)
                            .font_bold()
                            .text_color(theme.accent.primary);
                        ui.text(&poll.title)
                            .text_size(12)
                            .font_medium()
                            .text_color(theme.text)
                            .truncate()
                            .w_fill();
                    });
                if r.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if r.clicked() {
                    open_polls = true;
                }
                hairline_h(ui, theme.border);
            });
            if open_polls {
                ui_state.dialogs_ui.activities.active_tab =
                    crate::ui::drawers_modals::ActivitiesTab::Polls;
                ui_state.modal = ModalKind::TwitchActivities {
                    channel_id: ch_slug.clone(),
                };
            }
        }
        if let Some(pred) = runtime.active_predictions.get(&key).cloned() {
            let mut open_preds = false;
            ui.column()
                .w_fill()
                .bg(theme.semantic.info.alpha(0.10))
                .children(|ui| {
                    let (_, r) = ui
                        .row()
                        .w_fill()
                        .px(10)
                        .py(5)
                        .gap(6)
                        .items_center()
                        .hover(|s| s.bg(theme.semantic.info.alpha(0.16)))
                        .children_with_response(|ui| {
                            ui.text(tr(lang, "PREDICTION", "ПРОГНОЗ"))
                                .text_size(10)
                                .font_bold()
                                .text_color(theme.link);
                            ui.text(&pred.title)
                                .text_size(12)
                                .font_medium()
                                .text_color(theme.text)
                                .truncate()
                                .w_fill();
                        });
                    if r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if r.clicked() {
                        open_preds = true;
                    }
                    hairline_h(ui, theme.border);
                });
            if open_preds {
                ui_state.dialogs_ui.activities.active_tab =
                    crate::ui::drawers_modals::ActivitiesTab::Predictions;
                ui_state.modal = ModalKind::TwitchActivities {
                    channel_id: ch_slug.clone(),
                };
            }
        }
    }

    // Sub-header 2b: Twir Now Playing bar (stacked below pinned message, 1-to-1 with GPUIX)
    if let Some(track) = resolve_pane_now_playing(runtime, content, watched_ch.as_ref()) {
        let mut copy_clicked = false;
        let copied_recently = ui_state
            .pane_mut(panel_id)
            .copied_now_playing_at
            .is_some_and(|at| at.elapsed() < NOW_PLAYING_COPY_FEEDBACK_TTL);
        let display_label = track.display_label();
        let tooltip_label = format!(
            "{} · {}",
            tr(lang, "Now playing", "Сейчас играет"),
            display_label
        );
        let frame_no = runtime.frame_no;
        let rt_handle = runtime.tokio_rt.handle().clone();
        let artwork_bmp = track.image_url.as_deref().and_then(|url| {
            runtime
                .image_cache
                .get_or_request_badge(url, frame_no, Some(&rt_handle))
                .map(|(bmp, _)| bmp)
        });

        ui.column().w_fill().bg(theme.surface).children(|ui| {
            ui.row()
                .w_fill()
                .px(8)
                .py(5)
                .gap(8)
                .items_center()
                .overflow_hidden()
                .children(|ui| {
                    // 24x24 rounded album artwork (clickable -> full image preview)
                    let (_, art_resp) = ui
                        .row()
                        .size(24, 24)
                        .rounded(4)
                        .bg(theme.surface2)
                        .center()
                        .overflow_hidden()
                        .children_with_response(|ui| {
                            if let Some(bmp) = &artwork_bmp {
                                ui.image(bmp).size(24.0, 24.0);
                            } else {
                                ui_icon(
                                    ui,
                                    &mut runtime.icon_cache,
                                    UiIcon::Music,
                                    14.0,
                                    theme.text2,
                                );
                            }
                        });
                    if let Some(img_url) = track.image_url.as_ref().filter(|s| !s.is_empty()) {
                        if art_resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if art_resp.clicked() {
                            ui_state.dialogs_ui.image_preview_window = Some(img_url.clone());
                        }
                    }

                    // Track title + muted dot + artist
                    let (_, info_resp) = ui
                        .row()
                        .w_fill()
                        .gap(6)
                        .items_center()
                        .overflow_hidden()
                        .children_with_response(|ui| {
                            ui.text(&track.title)
                                .text_size(12)
                                .font_bold()
                                .text_color(theme.accent.light)
                                .truncate();

                            if !track.artist.is_empty() {
                                ui.row().size(4, 4).rounded_full().bg(theme.text2);
                                ui.text(&track.artist)
                                    .text_size(12)
                                    .text_color(theme.accent.light)
                                    .truncate();
                            }
                        });
                    ui.tooltip(&info_resp, &tooltip_label);

                    let (_, copy_resp) = ui
                        .row()
                        .size(22, 22)
                        .rounded(4)
                        .center()
                        .hover(|s| s.bg(theme.fill_hover))
                        .children_with_response(|ui| {
                            ui_icon(
                                ui,
                                &mut runtime.icon_cache,
                                if copied_recently {
                                    UiIcon::Check
                                } else {
                                    UiIcon::Copy
                                },
                                12.0,
                                if copied_recently {
                                    theme.semantic.success
                                } else {
                                    theme.text2
                                },
                            );
                        });
                    if copy_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    let copy_tip = if track.track_url.is_some() {
                        tr(lang, "Copy track link", "Скопировать ссылку на трек")
                    } else {
                        tr(lang, "Copy track name", "Скопировать название трека")
                    };
                    ui.tooltip(&copy_resp, copy_tip);
                    if copy_resp.clicked() {
                        copy_clicked = true;
                    }
                });
            hairline_h(ui, theme.border);
        });

        if copy_clicked {
            let text = track.copy_text();
            ui.copy_text(&text);
            ui_state.pane_mut(panel_id).copied_now_playing_at = Some(Instant::now());
            runtime.push_toast(tr(lang, "Copied", "Скопировано").to_string(), false);
        }
    }

    // Sub-header 3: In-pane Search bar (Ctrl+F)
    if ui_state.pane_mut(panel_id).search_open {
        let mut close_search = false;
        let mut search_has_selection = false;
        let mut query = ui_state.pane_mut(panel_id).search_query.clone();
        let mut focus_search = ui_state.pane_mut(panel_id).focus_search_next;
        let search_err = ui_state.pane_mut(panel_id).compiled_search.error.clone();

        let match_count = {
            let compiled = &ui_state.pane_mut(panel_id).compiled_search;
            let count_buf = |rows: &std::collections::VecDeque<
                std::sync::Arc<crate::runtime::EnrichedChatRow>,
            >| {
                if compiled.is_empty() {
                    rows.len()
                } else {
                    rows.iter()
                        .filter(|r| {
                            compiled.matches(
                                &r.message,
                                &crate::domain::SearchDetails {
                                    highlighted: Some(r.classification.highlighted),
                                    similar: Some(r.similarity.similar),
                                    deleted: Some(r.moderation.is_some()),
                                    ..Default::default()
                                },
                            )
                        })
                        .count()
                }
            };
            match content {
                PanelContent::Feed { sources } => sources
                    .iter()
                    .filter_map(|s| runtime.watched_channel_by_id(&s.channel_id))
                    .filter_map(|wc| {
                        runtime
                            .channel_messages
                            .get(&channel_buffer_key(wc.platform, &wc.channel_slug))
                    })
                    .map(count_buf)
                    .sum(),
                _ => buffer_key
                    .as_deref()
                    .and_then(|k| runtime.channel_messages.get(k))
                    .map(count_buf)
                    .unwrap_or(0),
            }
        };

        ui.column().w_fill().bg(theme.surface).children(|ui| {
            ui.row().w_fill().p(8).gap(6).items_center().children(|ui| {
                ui.row().w_fill().children(|ui| {
                    let resp = form_input_autofocus(
                        ui,
                        &theme,
                        &mut query,
                        tr(
                            lang,
                            "Search messages (from:, has:link, is:first-msg, regex:)…",
                            "Поиск · from:user has:link !is:reply…",
                        ),
                        &mut focus_search,
                    );
                    search_has_selection = resp.focused()
                        && ui
                            .text_selection(&resp)
                            .is_some_and(|sel| !sel.range().is_empty());
                    if resp.focused() && ui.take_key(Key::Escape) {
                        close_search = true;
                    }
                });
                ui.text(search_matches_count(lang, match_count))
                    .text_size(11)
                    .text_color(theme.text2);
                if header_icon_button(
                    ui,
                    &mut runtime.icon_cache,
                    &theme,
                    UiIcon::Close,
                    false,
                    tr(lang, "Close search", "Закрыть поиск"),
                )
                .clicked()
                {
                    close_search = true;
                }
            });
            if let Some(err) = search_err {
                ui.row().px(10).pb(6).children(|ui| {
                    ui.text(err).text_size(11).text_color(theme.danger_text);
                });
            }
            hairline_h(ui, theme.border);
        });

        let pane = ui_state.pane_mut(panel_id);
        pane.focus_search_next = focus_search;
        if close_search {
            pane.search_open = false;
            pane.search_has_text_selection = false;
            pane.update_search_query(String::new());
        } else {
            pane.search_has_text_selection = search_has_selection;
            pane.update_search_query(query);
        }
    } else {
        ui_state.pane_mut(panel_id).search_has_text_selection = false;
    }

    // Sub-header 4: Mentions-only banner
    if ui_state.pane_mut(panel_id).mentions_only {
        let mut clear_mentions = false;
        ui.column().w_fill().bg(theme.surface).children(|ui| {
            ui.row()
                .w_fill()
                .px(10)
                .py(6)
                .gap(8)
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.row().gap(6).items_center().children(|ui| {
                        ui_icon(
                            ui,
                            &mut runtime.icon_cache,
                            UiIcon::Bell,
                            13.0,
                            theme.accent.primary,
                        );
                        ui.text(tr(
                            lang,
                            "Showing mentions & highlights only",
                            "Показаны только упоминания и подсветки",
                        ))
                        .text_size(12)
                        .text_color(theme.text);
                    });
                    let (_, show_all) = ui
                        .row()
                        .px(8)
                        .py(3)
                        .rounded(5)
                        .bg(theme.fill)
                        .hover(|s| s.bg(theme.fill_hover))
                        .children_with_response(|ui| {
                            ui.text(tr(lang, "Show all", "Показать все"))
                                .text_size(11)
                                .text_color(theme.link);
                        });
                    if show_all.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if show_all.clicked() {
                        clear_mentions = true;
                    }
                });
            hairline_h(ui, theme.border);
        });
        if clear_mentions {
            ui_state.pane_mut(panel_id).mentions_only = false;
        }
    }

    // Sub-header 5: Inline Pane Filters drawer
    if ui_state.pane_mut(panel_id).filters_open {
        let saved_filters = runtime.prefs.chat_rules.filters.clone();
        let active_ids = runtime
            .prefs
            .chat_rules
            .pane_filters
            .get(panel_id)
            .cloned()
            .unwrap_or_default();
        let mut toggled_filter: Option<String> = None;

        ui.column().w_fill().bg(theme.surface).children(|ui| {
            ui.flow()
                .w_fill()
                .px(10)
                .py(6)
                .gap(6)
                .items_center()
                .children(|ui| {
                    ui.text(tr(lang, "Filters:", "Фильтры:"))
                        .text_size(11)
                        .text_color(theme.text2);
                    if saved_filters.is_empty() {
                        ui.text(tr(
                            lang,
                            "No saved filters (add in Settings -> Filters)",
                            "Нет сохранённых фильтров (добавьте в Настройки → Чат)",
                        ))
                        .text_size(11)
                        .text_color(theme.text2);
                    } else {
                        for filter in &saved_filters {
                            let active = active_ids.contains(&filter.id);
                            let (_, chip) = ui
                                .row()
                                .px(8)
                                .py(3)
                                .rounded(6)
                                .bg(if active {
                                    theme.accent.tint20
                                } else {
                                    theme.fill
                                })
                                .border(
                                    1,
                                    if active {
                                        theme.accent.primary
                                    } else {
                                        theme.border
                                    },
                                )
                                .hover(|s| s.bg(theme.fill_hover))
                                .children_with_response(|ui| {
                                    ui.text(&filter.name).text_size(11).text_color(if active {
                                        theme.link
                                    } else {
                                        theme.text
                                    });
                                });
                            if chip.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if chip.clicked() {
                                toggled_filter = Some(filter.id.clone());
                            }
                        }
                    }
                    let (_, edit_btn) = ui
                        .row()
                        .px(6)
                        .py(3)
                        .rounded(5)
                        .hover(|s| s.bg(theme.fill_hover))
                        .children_with_response(|ui| {
                            ui.text(tr(lang, "Edit filters…", "Настроить фильтры…"))
                                .text_size(11)
                                .text_color(theme.link);
                        });
                    if edit_btn.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if edit_btn.clicked() {
                        ui_state.main_view = crate::ui::state::ActiveMainView::Settings;
                        ui_state.settings_ui.active_category =
                            crate::ui::settings::SettingsCategory::Chat;
                    }
                    if header_icon_button(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        UiIcon::Close,
                        false,
                        tr(lang, "Close filters", "Закрыть фильтры"),
                    )
                    .clicked()
                    {
                        ui_state.pane_mut(panel_id).filters_open = false;
                    }
                });
            hairline_h(ui, theme.border);
        });

        if let Some(fid) = toggled_filter {
            let list = runtime
                .prefs
                .chat_rules
                .pane_filters
                .entry(panel_id.to_string())
                .or_default();
            if let Some(pos) = list.iter().position(|id| id == &fid) {
                list.remove(pos);
            } else {
                list.push(fid);
            }
            let _ = runtime
                .settings_store
                .save_chat_rules(&runtime.prefs.chat_rules);
            runtime.rebuild_rules_engine();
        }
    }
}

fn render_combined_header_summary(
    ui: &mut Ui<'_>,
    theme: &crate::theme::ResolvedTheme,
    lang: Language,
    names: &str,
    fallback_title: &str,
    combined: Option<&CombinedHeaderViewers>,
    hide_viewers: bool,
) {
    if !names.is_empty() {
        ui.text(names)
            .text_size(11)
            .text_color(theme.text2)
            .truncate();
    } else {
        ui.text(fallback_title)
            .text_size(11)
            .text_color(theme.text2);
    }
    if let Some(viewers) = combined {
        ui.text("·")
            .text_size(11)
            .text_color(theme.text2.alpha(0.6));
        let (_, live_resp) = ui.row().gap(4).items_center().children_with_response(|ui| {
            ui.row()
                .size(7, 7)
                .rounded_full()
                .bg(theme.semantic.success);
            if !hide_viewers {
                ui.text(format_viewer_count(viewers.total_viewers))
                    .text_size(11)
                    .font_semibold()
                    .text_color(theme.semantic.success);
            }
            ui.text(tr(lang, "on live", "на стриме"))
                .text_size(11)
                .text_color(theme.text2);
        });
        let tip = format_combined_viewers_tooltip(lang, viewers, hide_viewers);
        if !tip.is_empty() {
            ui.tooltip(&live_resp, tip);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_pane_more_menu(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    content: &PanelContent,
    anchor: &cpui::Response,
    pinned_actions: &[ChatHeaderAction],
    watched_ch: Option<&WatchedChannel>,
    twitch_activities_channel: Option<&str>,
    buffer_key: Option<&str>,
    total_panels: usize,
) {
    let theme = runtime.resolved_theme;
    let lang = ui_state.effective_language(&runtime.prefs.app_settings);
    let is_protected_main = runtime.is_protected_home_main_panel(&runtime.active_tab_id, panel_id);
    let is_home_main = matches!(content, PanelContent::Main);
    let is_plugin_watched = watched_ch.is_some_and(WatchedChannel::is_plugin_transport);
    let plugin_in_home = watched_ch.is_some_and(|wc| runtime.is_home_plugin_channel(&wc.id));
    let home_plugin_channels = if is_home_main {
        runtime.home_plugin_channels()
    } else {
        Vec::new()
    };
    let plugin_transports = if is_home_main {
        runtime.available_plugin_transports()
    } else {
        Vec::new()
    };
    let (_, win_h) = ui.window_size();
    let overlay_max_h = (win_h - 32.0).clamp(120.0, 440.0);
    let scroll_max_h = (win_h - 42.0).clamp(110.0, 430.0);
    let mut close_menu = ui.take_key(Key::Escape);
    let mut action: Option<PaneMenuAction> = None;

    let place = Place::Anchored {
        anchor: anchor.rect(),
        side: Side::Bottom,
        align: Align::End,
    };

    let (_, menu_resp) = ui
        .overlay_for(anchor, place)
        .min_w(210)
        .max_w(280)
        .max_h(overlay_max_h)
        .p(4)
        .bg(theme.surface)
        .border(1, theme.border)
        .rounded(8)
        .shadow_md()
        .overflow_hidden()
        .children_with_response(|ui| {
            ui.scroll()
                .w_fill()
                .max_h(scroll_max_h)
                .scrollbar(Scrollbar::Hover)
                .children(|ui| {
                    // Render all unpinned header actions in canonical ChatHeaderAction::ALL order.
                    let mut rendered_any_header_action = false;
                    for hdr_action in ChatHeaderAction::ALL {
                        if pinned_actions.contains(&hdr_action) {
                            continue;
                        }
                        match hdr_action {
                            ChatHeaderAction::History => {
                                rendered_any_header_action = true;
                                if menu_item_row(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    Some(UiIcon::Clock),
                                    tr(lang, "Chat history", "История чата"),
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(PaneMenuAction::History);
                                }
                            }
                            ChatHeaderAction::Activities => {
                                if twitch_activities_channel.is_some() {
                                    rendered_any_header_action = true;
                                    if menu_item_row(
                                        ui,
                                        &mut runtime.icon_cache,
                                        &theme,
                                        Some(UiIcon::Globe),
                                        tr(lang, "Channel activities", "Активности канала"),
                                        false,
                                    )
                                    .clicked()
                                    {
                                        action = Some(PaneMenuAction::Activities);
                                    }
                                }
                            }
                            ChatHeaderAction::Whispers => {
                                rendered_any_header_action = true;
                                if menu_item_row(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    Some(UiIcon::Reply),
                                    tr(lang, "Whispers", "Шёпоты"),
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(PaneMenuAction::Whispers);
                                }
                            }
                            ChatHeaderAction::Filters => {
                                rendered_any_header_action = true;
                                if menu_item_row(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    Some(UiIcon::Sliders),
                                    tr(lang, "Message filters", "Фильтры сообщений"),
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(PaneMenuAction::Filters);
                                }
                            }
                            ChatHeaderAction::Moderation => {
                                rendered_any_header_action = true;
                                if menu_item_row(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    Some(UiIcon::Ban),
                                    tr(lang, "Moderation buttons", "Кнопки модерации"),
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(PaneMenuAction::Moderation);
                                }
                            }
                            ChatHeaderAction::Search => {
                                rendered_any_header_action = true;
                                if menu_item_row(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    Some(UiIcon::Search),
                                    tr(lang, "Search messages", "Поиск сообщений"),
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(PaneMenuAction::Search);
                                }
                            }
                            ChatHeaderAction::Chatters => {
                                if watched_ch.is_some() {
                                    rendered_any_header_action = true;
                                    if menu_item_row(
                                        ui,
                                        &mut runtime.icon_cache,
                                        &theme,
                                        Some(UiIcon::Users),
                                        tr(lang, "Chatters", "Зрители"),
                                        false,
                                    )
                                    .clicked()
                                    {
                                        action = Some(PaneMenuAction::Chatters);
                                    }
                                }
                            }
                            ChatHeaderAction::Settings => {
                                rendered_any_header_action = true;
                                if menu_item_row(
                                    ui,
                                    &mut runtime.icon_cache,
                                    &theme,
                                    Some(UiIcon::Settings),
                                    tr(lang, "Chat appearance", "Оформление чата"),
                                    false,
                                )
                                .clicked()
                                {
                                    action = Some(PaneMenuAction::Appearance);
                                }
                            }
                        }
                    }

                    if rendered_any_header_action {
                        ui.row()
                            .my(3)
                            .w_fill()
                            .children(|ui| hairline_h(ui, theme.border));
                    }

                    if menu_item_row(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        Some(UiIcon::Plus),
                        tr(lang, "Split right", "Разделить вправо"),
                        false,
                    )
                    .clicked()
                    {
                        action = Some(PaneMenuAction::SplitRight);
                    }
                    if menu_item_row(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        Some(UiIcon::Plus),
                        tr(lang, "Split down", "Разделить вниз"),
                        false,
                    )
                    .clicked()
                    {
                        action = Some(PaneMenuAction::SplitDown);
                    }
                    if !is_protected_main
                        && menu_item_row(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            Some(UiIcon::Edit),
                            tr(lang, "Change channel", "Сменить канал"),
                            false,
                        )
                        .clicked()
                    {
                        action = Some(PaneMenuAction::ChangeChannel);
                    }
                    if !is_protected_main
                        && menu_item_row(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            Some(UiIcon::List),
                            tr(lang, "Combine channels", "Объединить каналы"),
                            false,
                        )
                        .clicked()
                    {
                        action = Some(PaneMenuAction::CombineChannels);
                    }
                    if let Some(wc) = watched_ch
                        && is_plugin_watched
                    {
                        if plugin_in_home {
                            if menu_item_row(
                                ui,
                                &mut runtime.icon_cache,
                                &theme,
                                Some(UiIcon::Close),
                                tr(lang, "Remove from My channels", "Убрать из «Моих каналов»"),
                                false,
                            )
                            .clicked()
                            {
                                action = Some(PaneMenuAction::RemoveHomePlugin(wc.id.clone()));
                            }
                        } else if menu_item_row(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            Some(UiIcon::Home),
                            tr(lang, "Move to My channels", "Переместить в «Мои каналы»"),
                            false,
                        )
                        .clicked()
                        {
                            action = Some(PaneMenuAction::MovePluginToHome(wc.id.clone()));
                        }
                    }

                    if is_home_main
                        && (!plugin_transports.is_empty() || !home_plugin_channels.is_empty())
                    {
                        ui.row()
                            .my(3)
                            .w_fill()
                            .children(|ui| hairline_h(ui, theme.border));
                        if !plugin_transports.is_empty()
                            && menu_item_row(
                                ui,
                                &mut runtime.icon_cache,
                                &theme,
                                Some(UiIcon::Plus),
                                tr(lang, "Add plugin channel...", "Добавить канал плагина..."),
                                false,
                            )
                            .clicked()
                        {
                            action = Some(PaneMenuAction::AddHomePlugin);
                        }
                        for wc in &home_plugin_channels {
                            let name = match wc.transport_name.as_deref().map(str::trim) {
                                Some(tname) if !tname.is_empty() => {
                                    format!("{} ({tname})", wc.display_name)
                                }
                                _ => wc.display_name.clone(),
                            };
                            let label = match lang {
                                Language::En => format!("Remove {name}"),
                                Language::Ru => format!("Убрать {name}"),
                            };
                            if menu_item_row(
                                ui,
                                &mut runtime.icon_cache,
                                &theme,
                                Some(UiIcon::Close),
                                &label,
                                false,
                            )
                            .clicked()
                            {
                                action = Some(PaneMenuAction::RemoveHomePlugin(wc.id.clone()));
                            }
                        }
                    }

                    ui.row()
                        .my(3)
                        .w_fill()
                        .children(|ui| hairline_h(ui, theme.border));

                    if watched_ch.is_some()
                        && !is_plugin_watched
                        && menu_item_row(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            Some(UiIcon::Refresh),
                            tr(lang, "Reload emotes", "Обновить эмоуты"),
                            false,
                        )
                        .clicked()
                    {
                        action = Some(PaneMenuAction::ReloadEmotes);
                    }
                    if watched_ch.is_some()
                        && !is_plugin_watched
                        && menu_item_row(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            Some(UiIcon::ExternalLink),
                            tr(lang, "Open stream in browser", "Открыть стрим в браузере"),
                            false,
                        )
                        .clicked()
                    {
                        action = Some(PaneMenuAction::OpenInBrowser);
                    }
                    if menu_item_row(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        Some(UiIcon::Code),
                        tr(lang, "Diagnostics", "Диагностика"),
                        false,
                    )
                    .clicked()
                    {
                        action = Some(PaneMenuAction::Diagnostics);
                    }
                    if menu_item_row(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        Some(UiIcon::Trash),
                        tr(lang, "Clear messages", "Очистить чат"),
                        false,
                    )
                    .clicked()
                    {
                        action = Some(PaneMenuAction::ClearMessages);
                    }
                    if total_panels > 1
                        && !is_protected_main
                        && menu_item_row(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            Some(UiIcon::Close),
                            tr(lang, "Close panel", "Закрыть панель"),
                            true,
                        )
                        .clicked()
                    {
                        action = Some(PaneMenuAction::ClosePanel);
                    }
                });
        });

    if clicked_outside_rects(ui, &[menu_resp.rect(), anchor.rect()]) {
        close_menu = true;
    }

    if let Some(act) = action {
        close_menu = true;
        match act {
            PaneMenuAction::Search => {
                let p = ui_state.pane_mut(panel_id);
                p.search_open = true;
                p.focus_search_next = true;
            }
            PaneMenuAction::Filters => {
                let p = ui_state.pane_mut(panel_id);
                p.filters_open = !p.filters_open;
            }
            PaneMenuAction::History => {
                ui_state.modal = ModalKind::ChatHistory {
                    platform: watched_ch.map(|w| w.platform),
                    channel_id: watched_ch.map(|w| w.channel_slug.clone()),
                };
            }
            PaneMenuAction::Activities => {
                if let Some(ch_slug) = twitch_activities_channel {
                    ui_state.modal = ModalKind::TwitchActivities {
                        channel_id: ch_slug.to_string(),
                    };
                }
            }
            PaneMenuAction::Whispers => {
                ui_state.modal = ModalKind::Whispers;
            }
            PaneMenuAction::Appearance => {
                ui_state.modal = ModalKind::ChatAppearance;
            }
            PaneMenuAction::Diagnostics => {
                ui_state.modal = ModalKind::Diagnostics;
            }
            PaneMenuAction::Chatters => {
                if let Some(wc) = watched_ch {
                    ui_state.modal = ModalKind::Chatters {
                        platform: wc.platform,
                        channel_id: wc.channel_slug.clone(),
                    };
                }
            }
            PaneMenuAction::Moderation => {
                let p = ui_state.pane_mut(panel_id);
                p.moderation_mode = !p.moderation_mode;
            }
            PaneMenuAction::SplitRight => {
                ui_state
                    .open_add_channel(Some(panel_id.to_string()), Some(SplitDirection::Vertical));
            }
            PaneMenuAction::SplitDown => {
                ui_state
                    .open_add_channel(Some(panel_id.to_string()), Some(SplitDirection::Horizontal));
            }
            PaneMenuAction::ChangeChannel => {
                ui_state.open_add_channel(Some(panel_id.to_string()), None);
            }
            PaneMenuAction::CombineChannels => {
                ui_state.dialogs_ui.feed_sources.reset_for_panel(panel_id);
                ui_state.modal = ModalKind::FeedSources {
                    panel_id: panel_id.to_string(),
                    split_direction: None,
                };
            }
            PaneMenuAction::AddHomePlugin => {
                if let Some((plugin_platform, _plugin_id, transport_name, _can_send)) =
                    plugin_transports.first()
                {
                    ui_state.open_add_home_plugin_channel(
                        plugin_platform.clone(),
                        transport_name.clone(),
                    );
                }
            }
            PaneMenuAction::MovePluginToHome(wid) => {
                let active_tab = runtime.active_tab_id.clone();
                if let Err(err) = runtime.move_plugin_channel_to_home(&wid, &active_tab, panel_id) {
                    runtime.push_toast(err, true);
                }
            }
            PaneMenuAction::RemoveHomePlugin(wid) => {
                if let Err(err) = runtime.remove_home_plugin_channel(&wid) {
                    runtime.push_toast(err, true);
                }
            }
            PaneMenuAction::ReloadEmotes => {
                if let Some(wc) = watched_ch {
                    runtime.reload_channel_emotes(wc.platform, &wc.channel_slug);
                    runtime.push_toast(format!("Reloading emotes for {}", wc.display_name), false);
                }
            }
            PaneMenuAction::OpenInBrowser => {
                if let Some(wc) = watched_ch {
                    let url =
                        crate::integrations::channel_stream_url(wc.platform, &wc.channel_slug);
                    runtime.open_url_in_browser(url);
                }
            }
            PaneMenuAction::ClearMessages => {
                if let Some(key) = buffer_key {
                    runtime.clear_buffer(key);
                }
            }
            PaneMenuAction::ClosePanel => {
                let _ = runtime.close_pane(panel_id);
            }
        }
    }

    if close_menu {
        ui_state.pane_mut(panel_id).more_menu_open = false;
    }
}

enum PaneMenuAction {
    Search,
    Filters,
    History,
    Activities,
    Whispers,
    Appearance,
    Diagnostics,
    Chatters,
    Moderation,
    SplitRight,
    SplitDown,
    ChangeChannel,
    CombineChannels,
    AddHomePlugin,
    MovePluginToHome(String),
    RemoveHomePlugin(String),
    ReloadEmotes,
    OpenInBrowser,
    ClearMessages,
    ClosePanel,
}
