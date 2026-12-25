use std::collections::HashMap;

use cpui::{Color, CursorIcon, Ui};

use crate::assets::UiIcon;
use crate::i18n::tr;
use crate::model::{Language, Platform, TabStyle};
use crate::runtime::{AppRuntime, HOME_TAB_ID};
use crate::theme::color::parse_color;
use crate::ui::nav::render_app_navigation;
use crate::ui::state::{ActiveMainView, TabContextMenuState, UiState};
use crate::ui::widgets::{hairline_h, ui_icon};

struct TabDisplayInfo {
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
    let tab_infos = if show_chat_tabs {
        collect_tab_display_infos(runtime, lang)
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
    let mut close_tab: Option<String> = None;
    let mut open_context: Option<TabContextMenuState> = None;
    let mut open_add = false;
    let mut next_row_y: HashMap<String, f32> = HashMap::with_capacity(tab_infos.len());

    ui.column().w_fill().bg(theme.nav_bg).children(|ui| {
        ui.flow()
            .w_fill()
            .pt(6)
            .pl(8)
            .pr(8)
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
                        let (_, resp) = tab_stack.children_with_response(|ui| {
                            let mut inner_row = ui.row().pt(pt).pb(pb).px(px).gap(5).items_center();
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
                        if rect.h > 0.0 {
                            next_row_y.insert(info.id.clone(), rect.y);
                        }

                        if resp.hovered() {
                            ui.set_cursor(CursorIcon::Pointer);
                        }
                        if resp.clicked() {
                            select_tab = Some(info.id.clone());
                        }
                        if resp.middle_clicked() && !info.is_home {
                            close_tab = Some(info.id.clone());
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

        hairline_h(ui, theme.border);
    });

    if show_chat_tabs {
        ui_state.tab_row_y = next_row_y;
    }

    if let Some(tab_id) = select_tab {
        ui_state.main_view = ActiveMainView::Chat;
        ui_state.tab_context_menu = None;
        ui_state.pending_cache_trim = true;
        runtime.select_tab(&tab_id);
    }
    if let Some(tab_id) = close_tab {
        ui_state.pending_cache_trim = true;
        runtime.close_tab(&tab_id);
    }
    if let Some(ctx) = open_context {
        ui_state.tab_context_menu = Some(ctx);
    }
    if open_add {
        ui_state.open_add_channel(None, None);
    }
}

fn collect_tab_display_infos(runtime: &AppRuntime, lang: Language) -> Vec<TabDisplayInfo> {
    let theme = runtime.resolved_theme;
    let mut out = Vec::new();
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
    out
}
