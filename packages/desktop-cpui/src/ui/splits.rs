use cpui::{CursorIcon, Key, Place, Rect, Sizing, Ui};

use crate::model::{DockSide, LayoutNode, PanelContent, SplitDirection};
use crate::runtime::AppRuntime;
use crate::ui::chat_view::render_chat_view;
use crate::ui::composer::render_composer;
use crate::ui::pane_header::render_pane_header_and_subbars;
use crate::ui::state::{DividerDragState, UiState};

const PANE_DRAG_THRESHOLD_PX: f32 = 6.0;

/// Renders the active tab's recursive `WatchedChannelsLayout` split tree (`WatchedView`).
pub fn render_watched_splits(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    // Handle active split divider drag and pane grip drag-docking updates before laying out the tree.
    handle_active_divider_drag(ui, runtime, ui_state);
    handle_active_pane_drag(ui, runtime, ui_state);

    let root = runtime.active_layout().root.clone();
    let total_panels = root.panel_count();
    let (win_w, win_h) = ui.window_size();

    // Ensure a focused pane is set if none yet.
    if ui_state.focused_pane_id.is_none()
        && let Some(first) = runtime.active_layout().collect_panels().first()
    {
        ui_state.focused_pane_id = Some(first.id.to_string());
    }

    render_layout_node(
        ui,
        runtime,
        ui_state,
        &root,
        None,
        total_panels,
        win_w.max(320.0),
        (win_h - 40.0).max(200.0),
    );

    // Render translucent docking preview overlay while dragging a split pane grip.
    render_pane_drag_overlay(ui, runtime, ui_state);
}

fn revert_divider_drag(runtime: &mut AppRuntime, drag: &DividerDragState) {
    if let Some(LayoutNode::Split { children, .. }) = runtime
        .active_layout_mut()
        .root
        .find_node_mut(&drag.split_id)
    {
        for (child, &orig_flex) in children.iter_mut().zip(drag.start_flexes.iter()) {
            child.set_flex(orig_flex);
        }
    }
}

fn handle_active_divider_drag(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let Some(mut drag) = ui_state.divider_drag.clone() else {
        return;
    };

    if !ui.window_focused() || ui.take_key(Key::Escape) {
        revert_divider_drag(runtime, &drag);
        ui_state.divider_drag = None;
        return;
    }

    if !ui.input().down {
        ui_state.divider_drag = None;
        runtime.persist_active_layout();
        return;
    }

    ui.set_cursor(match drag.direction {
        SplitDirection::Vertical => CursorIcon::ResizeHorizontal,
        SplitDirection::Horizontal => CursorIcon::ResizeVertical,
    });

    if let Some((px, py)) = ui.input().pointer {
        let current = match drag.direction {
            SplitDirection::Vertical => px,
            SplitDirection::Horizontal => py,
        };
        let delta = current - drag.last_pointer;
        if delta.abs() >= 0.5 {
            runtime.resize_split_pair(
                &drag.split_id,
                drag.divider_index,
                delta,
                drag.pair_pixels.max(120.0),
            );
            drag.last_pointer = current;
            ui_state.divider_drag = Some(drag);
        }
    }
}

fn compute_dock_side(rect: Rect, px: f32, py: f32) -> DockSide {
    let rel_x = ((px - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
    let rel_y = ((py - rect.y) / rect.h.max(1.0)).clamp(0.0, 1.0);
    let edge = 0.25;
    if rel_x < edge && rel_x <= rel_y && rel_x <= (1.0 - rel_y) {
        DockSide::Left
    } else if rel_x > 1.0 - edge && (1.0 - rel_x) <= rel_y && (1.0 - rel_x) <= (1.0 - rel_y) {
        DockSide::Right
    } else if rel_y < edge {
        DockSide::Top
    } else if rel_y > 1.0 - edge {
        DockSide::Bottom
    } else {
        DockSide::Center
    }
}

fn dock_preview_rect(rect: Rect, side: DockSide) -> Rect {
    match side {
        DockSide::Left => Rect {
            x: rect.x,
            y: rect.y,
            w: rect.w * 0.5,
            h: rect.h,
        },
        DockSide::Right => Rect {
            x: rect.x + rect.w * 0.5,
            y: rect.y,
            w: rect.w * 0.5,
            h: rect.h,
        },
        DockSide::Top => Rect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h * 0.5,
        },
        DockSide::Bottom => Rect {
            x: rect.x,
            y: rect.y + rect.h * 0.5,
            w: rect.w,
            h: rect.h * 0.5,
        },
        DockSide::Center => rect,
    }
}

fn handle_active_pane_drag(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let Some(mut drag) = ui_state.pane_drag.clone() else {
        return;
    };

    if !ui.window_focused() || ui.take_key(Key::Escape) {
        ui_state.pane_drag = None;
        return;
    }

    if !ui.input().down {
        if drag.active
            && let (Some(target_id), Some(side)) = (drag.target_panel_id.as_deref(), drag.dock_side)
            && let Some(next_root) =
                runtime
                    .active_layout()
                    .root
                    .dock_panel(&drag.source_panel_id, target_id, side)
        {
            runtime.active_layout_mut().root = next_root;
            runtime.persist_active_layout();
            runtime.rebuild_tab_channel_index();
            ui_state.focused_pane_id = Some(drag.source_panel_id.clone());
        }
        ui_state.pane_drag = None;
        return;
    }

    if let Some((px, py)) = ui.input().pointer {
        if !drag.active {
            let dist = ((px - drag.start_x).powi(2) + (py - drag.start_y).powi(2)).sqrt();
            if dist >= PANE_DRAG_THRESHOLD_PX {
                drag.active = true;
            }
        }
        if drag.active {
            ui.set_cursor(CursorIcon::Grabbing);
            let mut hit: Option<(String, DockSide)> = None;
            for (pid, &rect) in &ui_state.panel_rects {
                if pid == &drag.source_panel_id || rect.w <= 0.0 || rect.h <= 0.0 {
                    continue;
                }
                if rect.contains(px, py) {
                    hit = Some((pid.clone(), compute_dock_side(rect, px, py)));
                    break;
                }
            }
            if let Some((tid, side)) = hit {
                drag.target_panel_id = Some(tid);
                drag.dock_side = Some(side);
            } else {
                drag.target_panel_id = None;
                drag.dock_side = None;
            }
        }
    }

    ui_state.pane_drag = Some(drag);
}

fn render_pane_drag_overlay(ui: &mut Ui<'_>, runtime: &AppRuntime, ui_state: &UiState) {
    let Some(drag) = ui_state.pane_drag.as_ref() else {
        return;
    };
    if !drag.active {
        return;
    }
    let (Some(target_id), Some(side)) = (drag.target_panel_id.as_deref(), drag.dock_side) else {
        return;
    };
    let Some(&target_rect) = ui_state.panel_rects.get(target_id) else {
        return;
    };
    if target_rect.w <= 0.0 || target_rect.h <= 0.0 {
        return;
    }
    let preview = dock_preview_rect(target_rect, side);
    let theme = runtime.resolved_theme;
    ui.overlay(Place::At(preview.x, preview.y))
        .size(preview.w, preview.h)
        .bg(theme.accent.primary.alpha(0.22))
        .border(2, theme.accent.primary)
        .rounded(6);
}

#[allow(clippy::too_many_arguments)]
fn render_layout_node(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    node: &LayoutNode,
    parent_direction: Option<SplitDirection>,
    total_panels: usize,
    avail_w: f32,
    avail_h: f32,
) -> Rect {
    match node {
        LayoutNode::Split {
            id,
            direction,
            children,
            flex,
            ..
        } => {
            let total_flex: f32 = children.iter().map(LayoutNode::flex).sum::<f32>().max(1.0);
            let dir = *direction;
            let mut split_rect = Rect::default();

            ui.key(id.as_str(), |ui| {
                let mut container = match dir {
                    SplitDirection::Vertical => ui.row(),
                    SplitDirection::Horizontal => ui.column(),
                };
                container = apply_flex_sizing(container, parent_direction, *flex).overflow_hidden();

                let (_, cont_resp) = container.children_with_response(|ui| {
                    for (idx, child) in children.iter().enumerate() {
                        let frac = child.flex() / total_flex;
                        let (cw, ch) = match dir {
                            SplitDirection::Vertical => (avail_w * frac, avail_h),
                            SplitDirection::Horizontal => (avail_w, avail_h * frac),
                        };
                        let child_rect = render_layout_node(
                            ui,
                            runtime,
                            ui_state,
                            child,
                            Some(dir),
                            total_panels,
                            cw,
                            ch,
                        );
                        if child_rect.w > 0.0 && child_rect.h > 0.0 {
                            let rects = match ui_state.split_child_rects.get_mut(id.as_str()) {
                                Some(v) => v,
                                None => ui_state.split_child_rects.entry(id.clone()).or_default(),
                            };
                            if rects.len() <= idx {
                                rects.resize(idx + 1, Rect::default());
                            }
                            rects[idx] = child_rect;
                        }

                        if idx + 1 < children.len() {
                            let measured_pair = ui_state
                                .split_child_rects
                                .get(id.as_str())
                                .and_then(|rects| {
                                    let r0 = rects.get(idx)?;
                                    let r1 = rects.get(idx + 1)?;
                                    if r0.w <= 0.0 || r0.h <= 0.0 || r1.w <= 0.0 || r1.h <= 0.0 {
                                        return None;
                                    }
                                    Some(match dir {
                                        SplitDirection::Vertical => r0.w + r1.w,
                                        SplitDirection::Horizontal => r0.h + r1.h,
                                    })
                                })
                                .filter(|&px| px > 10.0);
                            let pair_px = measured_pair.unwrap_or_else(|| {
                                let pair_frac =
                                    (children[idx].flex() + children[idx + 1].flex()) / total_flex;
                                match dir {
                                    SplitDirection::Vertical => avail_w * pair_frac,
                                    SplitDirection::Horizontal => avail_h * pair_frac,
                                }
                            });
                            render_split_divider(
                                ui, runtime, ui_state, id, idx, dir, pair_px, children,
                            );
                        }
                    }
                });
                split_rect = cont_resp.rect();
            });
            split_rect
        }
        LayoutNode::Panel { id, content, flex } => render_panel_node(
            ui,
            runtime,
            ui_state,
            id,
            content,
            *flex,
            parent_direction,
            total_panels,
        ),
    }
}

fn apply_flex_sizing<'u, 'a>(
    container: cpui::Container<'u, 'a>,
    parent_direction: Option<SplitDirection>,
    flex: f32,
) -> cpui::Container<'u, 'a> {
    let weight = flex.max(1.0);
    match parent_direction {
        Some(SplitDirection::Vertical) => container.w(Sizing::Grow(weight)).h_fill(),
        Some(SplitDirection::Horizontal) => container.w_fill().h(Sizing::Grow(weight)),
        None => container.fill(),
    }
}

#[allow(clippy::too_many_arguments)]
fn render_split_divider(
    ui: &mut Ui<'_>,
    runtime: &AppRuntime,
    ui_state: &mut UiState,
    split_id: &str,
    divider_index: usize,
    direction: SplitDirection,
    pair_pixels: f32,
    children: &[LayoutNode],
) {
    let theme = runtime.resolved_theme;
    let is_dragging = ui_state
        .divider_drag
        .as_ref()
        .is_some_and(|d| d.split_id == split_id && d.divider_index == divider_index);
    let base_bg = if is_dragging {
        theme.accent.primary
    } else {
        theme.border
    };

    ui.key((split_id, divider_index), |ui| {
        let mut bar = match direction {
            SplitDirection::Vertical => ui.column().w(4).h_fill(),
            SplitDirection::Horizontal => ui.row().w_fill().h(4),
        };
        bar = bar.bg(base_bg).hover(|s| s.bg(theme.accent.primary));
        let (_, resp) = bar.children_with_response(|_| {});
        if resp.hovered() || is_dragging {
            ui.set_cursor(match direction {
                SplitDirection::Vertical => CursorIcon::ResizeHorizontal,
                SplitDirection::Horizontal => CursorIcon::ResizeVertical,
            });
        }
        if resp.pressed()
            && ui_state.divider_drag.is_none()
            && let Some((px, py)) = ui.input().pointer
        {
            let pos = match direction {
                SplitDirection::Vertical => px,
                SplitDirection::Horizontal => py,
            };
            ui_state.divider_drag = Some(DividerDragState {
                split_id: split_id.to_string(),
                divider_index,
                direction,
                last_pointer: pos,
                pair_pixels,
                start_flexes: children.iter().map(LayoutNode::flex).collect(),
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_panel_node(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    panel_id: &str,
    content: &PanelContent,
    flex: f32,
    parent_direction: Option<SplitDirection>,
    total_panels: usize,
) -> Rect {
    let theme = runtime.resolved_theme;
    ui_state.active_rendered_panes.insert(panel_id.to_string());
    let mut clicked_panel = false;
    let mut panel_rect = Rect::default();

    let is_drag_source = ui_state
        .pane_drag
        .as_ref()
        .is_some_and(|d| d.active && d.source_panel_id == panel_id);

    ui.key(panel_id, |ui| {
        let mut pane_box = apply_flex_sizing(ui.column(), parent_direction, flex)
            .bg(theme.bg)
            .border(1, theme.border)
            .overflow_hidden();
        if is_drag_source {
            pane_box = pane_box.opacity(0.6);
        }

        let (_, resp) = pane_box.children_with_response(|ui| {
            // 1. Channel header + sub-header bars (room state, pinned/now-playing, search, mentions, filters)
            render_pane_header_and_subbars(ui, runtime, ui_state, panel_id, content, total_panels);

            // 2. Virtualized chat feed + floating Paused pill
            render_chat_view(ui, runtime, ui_state, panel_id, content);

            // 3. ChatInput composer + Reply preview + EmotePicker + Autocomplete
            render_composer(ui, runtime, ui_state, panel_id, content);
        });

        panel_rect = resp.rect();
        if panel_rect.w > 0.0 && panel_rect.h > 0.0 {
            if let Some(slot) = ui_state.panel_rects.get_mut(panel_id) {
                *slot = panel_rect;
            } else {
                ui_state
                    .panel_rects
                    .insert(panel_id.to_string(), panel_rect);
            }
        }

        if resp.pressed()
            || (ui.input().pressed
                && panel_rect.w > 0.0
                && panel_rect.h > 0.0
                && ui
                    .input()
                    .pointer
                    .is_some_and(|(px, py)| panel_rect.contains(px, py)))
        {
            clicked_panel = true;
        }
    });

    if clicked_panel {
        ui_state.focused_pane_id = Some(panel_id.to_string());
    }

    panel_rect
}
