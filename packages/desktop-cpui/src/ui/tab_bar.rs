use std::collections::HashMap;

use cpui::{Color, CursorIcon, Key, Place, Rect, Ui};

use crate::assets::UiIcon;
use crate::i18n::tr;
use crate::model::{Language, Platform, TabStyle};
use crate::runtime::{AppRuntime, HOME_TAB_ID};
use crate::theme::color::parse_color;
use crate::ui::nav::render_app_navigation;
use crate::ui::state::{ActiveMainView, ModalKind, TabContextMenuState, TabDragState, UiState};
use crate::ui::widgets::{hairline_h, ui_icon};
use crate::ui::window_chrome::{
    WindowControlRects, is_windows_custom_chrome_active, render_windows_header_controls,
};

const TAB_DRAG_THRESHOLD_PX: f32 = 5.0;

pub struct TabDisplayInfo {
    id: String,
    label: String,
    active_color: Color,
    is_home: bool,
    is_live: bool,
    is_locked: bool,
    unread: usize,
    mentions: usize,
}

/// Renders the `app-header` containing `AppNavigation`, `ChannelTabBar`, `+` Add Channel button,
/// and the `1px` bottom border hairline.
pub fn render_app_header(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let theme = runtime.resolved_theme;
    let (compact, extend_wrapped, lang) = {
        let effective = ui_state.effective_app_settings(&runtime.prefs.app_settings);
        (
            effective.tab_style == TabStyle::Compact,
            effective.extend_wrapped_tabs,
            effective.language,
        )
    };
    let show_chat_tabs = ui_state.main_view == ActiveMainView::Chat;

    // Update or finish active tab drag-and-drop reorder before laying out tabs.
    let suppress_tab_click = if show_chat_tabs {
        handle_active_tab_drag(ui, runtime, ui_state)
    } else {
        ui_state.tab_drag = None;
        false
    };

    let mut cache_rebuilt = false;
    let tab_infos = if show_chat_tabs {
        let expected_key = (runtime.tab_bar_revision, lang);
        if ui_state.tab_display_cache_key != Some(expected_key) {
            rebuild_tab_display_infos(runtime, lang, &mut ui_state.tab_display_cache);
            ui_state.tab_display_cache_key = Some(expected_key);
            cache_rebuilt = true;
        }
        std::mem::take(&mut ui_state.tab_display_cache)
    } else {
        Vec::new()
    };
    let active_tab_id = runtime.active_tab_id.clone();

    let (min_y, max_y, has_multi_row) = if show_chat_tabs && extend_wrapped && tab_infos.len() > 1 {
        let mut min_v = f32::INFINITY;
        let mut max_v = f32::NEG_INFINITY;
        let mut measured = 0usize;
        for info in &tab_infos {
            if let Some(&y) = ui_state.tab_row_y.get(&info.id) {
                min_v = min_v.min(y);
                max_v = max_v.max(y);
                measured += 1;
            }
        }
        (
            min_v,
            max_v,
            measured == tab_infos.len() && (max_v - min_v) > 4.0,
        )
    } else {
        (0.0, 0.0, false)
    };
    let _ = min_y;

    let mut select_tab: Option<String> = None;
    let mut confirm_close_tab: Option<String> = None;
    let mut locked_close_toast = false;
    let mut open_context: Option<TabContextMenuState> = None;
    let mut start_drag: Option<(String, f32, f32)> = None;
    let mut open_add = false;

    let dragged_tab_id = ui_state
        .tab_drag
        .as_ref()
        .filter(|d| d.active)
        .map(|d| d.tab_id.clone());

    if cache_rebuilt {
        ui_state.tab_row_y.clear();
        ui_state.tab_rects.clear();
    }

    let windows_chrome = is_windows_custom_chrome_active(ui, ui_state);

    let mut header_col = ui.column().w_fill().bg(theme.nav_bg);
    if windows_chrome {
        header_col = header_col.drag_window();
    }

    header_col.children(|ui| {
        ui.row().w_fill().items_start().children(|ui| {
            ui.flow()
                .w_fill()
                .pt(6)
                .pl(8)
                .pr(if windows_chrome { 0 } else { 8 })
                .gap_x(2)
                .gap_y(2)
                .items_center()
                .children(|ui| {
                    render_app_navigation(ui, runtime, ui_state);

                    if !show_chat_tabs {
                        return;
                    }

                    for info in &tab_infos {
                        let is_active =
                            ui_state.main_view == ActiveMainView::Chat && info.id == active_tab_id;
                        let is_dragged = dragged_tab_id.as_deref() == Some(info.id.as_str());
                        let (pt, pb, px) = if compact { (3, 4, 6) } else { (5, 6, 9) };
                        let should_extend = has_multi_row
                            && ui_state
                                .tab_row_y
                                .get(&info.id)
                                .is_some_and(|&y| y + 1.0 < max_y);

                        let bg = if is_active {
                            theme.active_tab_background.unwrap_or(theme.accent.tint10)
                        } else {
                            theme
                                .tab_background
                                .unwrap_or(Color::hex(0x000000).alpha(0.0))
                        };
                        let hover_bg = if is_active { bg } else { theme.fill_hover };

                        let label_color = if is_active {
                            info.active_color
                        } else if info.unread > 0 {
                            theme.text
                        } else {
                            theme.text2
                        };

                        let icon_cache = &mut runtime.icon_cache;
                        ui.key(&info.id, |ui| {
                            let mut tab_stack =
                                ui.stack().rounded_t(6).bg(bg).hover(|s| s.bg(hover_bg));
                            if should_extend {
                                tab_stack = tab_stack.w_fill();
                            }
                            if is_dragged {
                                tab_stack = tab_stack.opacity(0.55);
                            }
                            let (_, resp) = tab_stack.children_with_response(|ui| {
                                let mut inner_row =
                                    ui.row().pt(pt).pb(pb).px(px).gap(5).items_center();
                                if should_extend {
                                    inner_row = inner_row.w_fill();
                                }
                                inner_row.children(|ui| {
                                    if info.is_home {
                                        ui_icon(ui, icon_cache, UiIcon::Home, 13.0, label_color);
                                    }
                                    ui.text(&info.label)
                                        .text_size(12)
                                        .font_medium()
                                        .line_height(19)
                                        .text_color(label_color);
                                    if info.is_locked {
                                        ui_icon(ui, icon_cache, UiIcon::Lock, 10.0, theme.text2);
                                    }
                                });

                                // Active 2px bottom indicator bar
                                if is_active {
                                    ui.row()
                                        .absolute()
                                        .inset_x(0)
                                        .bottom(0)
                                        .h(2)
                                        .bg(info.active_color);
                                }

                                // 5x5 live dot at top-left
                                if info.is_live {
                                    ui.row()
                                        .absolute()
                                        .top(3)
                                        .left(2)
                                        .size(5, 5)
                                        .rounded_full()
                                        .bg(info.active_color);
                                }

                                // Mention count pill at top-right
                                if info.mentions > 0 {
                                    ui.row()
                                        .absolute()
                                        .top(0)
                                        .right(2)
                                        .h(10)
                                        .px(3)
                                        .rounded(5)
                                        .bg(theme.accent.tint20)
                                        .center()
                                        .children(|ui| {
                                            ui.text(info.mentions.to_string())
                                                .text_size(8)
                                                .font_semibold()
                                                .line_height(10)
                                                .text_color(theme.link);
                                        });
                                }
                            });

                            let rect = resp.rect();
                            if rect.h > 0.0 && rect.w > 0.0 {
                                if let Some(slot) = ui_state.tab_row_y.get_mut(&info.id) {
                                    *slot = rect.y;
                                } else {
                                    ui_state.tab_row_y.insert(info.id.clone(), rect.y);
                                }
                                if let Some(slot) = ui_state.tab_rects.get_mut(&info.id) {
                                    *slot = rect;
                                } else {
                                    ui_state.tab_rects.insert(info.id.clone(), rect);
                                }
                            }

                            if resp.hovered() && dragged_tab_id.is_none() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if resp.pressed()
                                && !info.is_home
                                && !info.is_locked
                                && ui_state.tab_drag.is_none()
                                && let Some((px, py)) = ui.input().pointer
                            {
                                start_drag = Some((info.id.clone(), px, py));
                            }
                            if resp.clicked() && !suppress_tab_click {
                                select_tab = Some(info.id.clone());
                            }
                            if resp.middle_clicked() && !info.is_home {
                                if info.is_locked {
                                    locked_close_toast = true;
                                } else {
                                    confirm_close_tab = Some(info.id.clone());
                                }
                            }
                            if resp.secondary_clicked() && !info.is_home {
                                open_context = Some(TabContextMenuState {
                                    tab_id: info.id.clone(),
                                    anchor_x: rect.x,
                                    anchor_y: rect.y + rect.h + 4.0,
                                });
                            }
                        });
                    }

                    // `+` Add Channel button
                    let (_, add_resp) = ui
                        .row()
                        .p(6)
                        .rounded(4)
                        .center()
                        .hover(|s| s.bg(theme.fill_hover))
                        .children_with_response(|ui| {
                            ui_icon(ui, &mut runtime.icon_cache, UiIcon::Plus, 14.0, theme.text2);
                        });
                    if add_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    ui.tooltip(
                        &add_resp,
                        tr(lang, "Add channel (Ctrl+T)", "Добавить канал (Ctrl+T)"),
                    );
                    if add_resp.clicked() {
                        open_add = true;
                    }
                });

            if windows_chrome {
                ui_state.window_control_rects =
                    render_windows_header_controls(ui, runtime, ui_state);
            } else {
                ui_state.window_control_rects = WindowControlRects::default();
                ui_state.window_control_hovered = [false; 3];
            }
        });

        hairline_h(ui, theme.border);
    });

    if show_chat_tabs {
        ui_state.tab_display_cache = tab_infos;
        render_tab_drop_indicator(ui, runtime, ui_state);
    }

    if let Some((tab_id, sx, sy)) = start_drag {
        ui_state.tab_drag = Some(TabDragState {
            tab_id,
            start_x: sx,
            start_y: sy,
            active: false,
            drop_index: None,
        });
    }
    if let Some(tab_id) = select_tab {
        if tab_id != active_tab_id {
            crate::ui::chat_view::selection::clear_active_selection();
        }
        ui_state.main_view = ActiveMainView::Chat;
        ui_state.tab_context_menu = None;
        ui_state.pending_cache_trim = true;
        runtime.select_tab(&tab_id);
    }
    if locked_close_toast {
        runtime.push_toast(
            tr(
                lang,
                "Unlock tab before closing",
                "Разблокируйте вкладку перед закрытием",
            )
            .to_string(),
            false,
        );
    }
    if let Some(tab_id) = confirm_close_tab {
        ui_state.modal = ModalKind::ConfirmCloseTab { tab_id };
    }
    if let Some(ctx) = open_context {
        ui_state.tab_context_menu = Some(ctx);
    }
    if open_add {
        ui_state.open_add_channel(None, None);
    }
}

/// Updates active tab drag reorder state. Returns `true` if a drag just completed/cancelled
/// so the trailing mouse-up click doesn't trigger a spurious tab switch.
fn handle_active_tab_drag(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
) -> bool {
    let Some(mut drag) = ui_state.tab_drag.clone() else {
        return false;
    };

    if !ui.window_focused() || ui.take_key(Key::Escape) {
        let was_active = drag.active;
        ui_state.tab_drag = None;
        return was_active;
    }

    let open_ids = runtime.prefs.chat_tabs.open_ids.clone();

    if !ui.input().down {
        let was_active = drag.active;
        if drag.active
            && let Some(target_idx) = drag.drop_index
            && let Some(cur_pos) = open_ids.iter().position(|id| id == &drag.tab_id)
        {
            let final_idx = if target_idx > cur_pos {
                target_idx.saturating_sub(1)
            } else {
                target_idx
            };
            let delta = final_idx as isize - cur_pos as isize;
            if delta != 0 {
                runtime.move_tab(&drag.tab_id, delta);
            }
        }
        ui_state.tab_drag = None;
        return was_active;
    }

    if let Some((px, py)) = ui.input().pointer {
        if !drag.active {
            let dist = ((px - drag.start_x).powi(2) + (py - drag.start_y).powi(2)).sqrt();
            if dist >= TAB_DRAG_THRESHOLD_PX {
                drag.active = true;
            }
        }
        if drag.active {
            ui.set_cursor(CursorIcon::Grabbing);
            drag.drop_index = compute_tab_drop_index(&open_ids, &ui_state.tab_rects, px, py);
        }
    }

    let is_active = drag.active;
    ui_state.tab_drag = Some(drag);
    is_active
}

fn compute_tab_drop_index(
    open_ids: &[String],
    tab_rects: &HashMap<String, Rect>,
    px: f32,
    py: f32,
) -> Option<usize> {
    if open_ids.is_empty() {
        return None;
    }

    // Find the best matching row first (supports wrapped multi-row tab bars).
    let mut best_idx = 0usize;
    let mut best_dist = f32::INFINITY;
    for (idx, tid) in open_ids.iter().enumerate() {
        let Some(&r) = tab_rects.get(tid) else {
            continue;
        };
        let cx = r.x + r.w * 0.5;
        let cy = r.y + r.h * 0.5;
        let dy = (py - cy).abs();
        let dx = (px - cx).abs();
        let score = dy * 8.0 + dx;
        if score < best_dist {
            best_dist = score;
            best_idx = idx;
        }
    }

    let r = tab_rects.get(&open_ids[best_idx])?;
    if px < r.x + r.w * 0.5 {
        Some(best_idx)
    } else {
        Some(best_idx + 1)
    }
}

fn render_tab_drop_indicator(ui: &mut Ui<'_>, runtime: &AppRuntime, ui_state: &UiState) {
    let Some(drag) = ui_state.tab_drag.as_ref() else {
        return;
    };
    if !drag.active {
        return;
    }
    let Some(drop_idx) = drag.drop_index else {
        return;
    };
    let open_ids = &runtime.prefs.chat_tabs.open_ids;
    if open_ids.is_empty() {
        return;
    }

    let (x, y, h) = if drop_idx < open_ids.len() {
        let Some(&r) = ui_state.tab_rects.get(&open_ids[drop_idx]) else {
            return;
        };
        (r.x - 1.5, r.y + 2.0, (r.h - 4.0).max(14.0))
    } else {
        let Some(&r) = ui_state.tab_rects.get(open_ids.last().unwrap()) else {
            return;
        };
        (r.x + r.w + 0.5, r.y + 2.0, (r.h - 4.0).max(14.0))
    };

    let theme = runtime.resolved_theme;
    ui.overlay(Place::At(x.max(0.0), y.max(0.0)))
        .size(2.0, h)
        .bg(theme.accent.primary)
        .rounded(1);
}

fn rebuild_tab_display_infos(runtime: &AppRuntime, lang: Language, out: &mut Vec<TabDisplayInfo>) {
    out.clear();
    let theme = runtime.resolved_theme;
    for tab_id in runtime.all_open_tab_ids() {
        if tab_id == HOME_TAB_ID {
            out.push(TabDisplayInfo {
                id: tab_id.clone(),
                label: tr(lang, "My channels", "Мои каналы").to_string(),
                active_color: theme.text,
                is_home: true,
                is_live: false,
                is_locked: false,
                unread: runtime.tab_unread.get(&tab_id).copied().unwrap_or(0),
                mentions: runtime.tab_mentions.get(&tab_id).copied().unwrap_or(0),
            });
            continue;
        }

        let meta = runtime.prefs.chat_tabs.metadata.get(&tab_id);
        let watched_ids = runtime
            .tab_layouts
            .get(&tab_id)
            .map(|l| l.active_watched_channel_ids())
            .unwrap_or_else(|| vec![tab_id.clone()]);

        let mut names = Vec::new();
        let mut first_platform: Option<Platform> = None;
        let mut is_live = false;

        for wid in &watched_ids {
            if let Some(wc) = runtime.watched_channel_by_id(wid) {
                if first_platform.is_none() {
                    first_platform = Some(wc.platform);
                }
                names.push(wc.display_name.clone());
                let norm = wc.platform.normalize_channel_id(&wc.channel_slug);
                if runtime
                    .stream_statuses
                    .get(&(wc.platform, norm))
                    .is_some_and(|s| s.is_live)
                {
                    is_live = true;
                }
            }
        }

        let label = meta
            .and_then(|m| m.title.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if names.is_empty() {
                    tab_id.clone()
                } else {
                    names.join(", ")
                }
            });

        let active_color = meta
            .and_then(|m| m.color.as_deref())
            .and_then(parse_color)
            .or_else(|| first_platform.map(|p| theme.platform_colors.for_platform(p)))
            .unwrap_or(theme.text);

        out.push(TabDisplayInfo {
            id: tab_id.clone(),
            label,
            active_color,
            is_home: false,
            is_live,
            is_locked: meta.is_some_and(|m| m.locked),
            unread: runtime.tab_unread.get(&tab_id).copied().unwrap_or(0),
            mentions: runtime.tab_mentions.get(&tab_id).copied().unwrap_or(0),
        });
    }
}
