use cpui::{CursorIcon, Sizing, Ui};

use crate::model::{LayoutNode, PanelContent, SplitDirection};
use crate::runtime::AppRuntime;
use crate::ui::chat_view::render_chat_view;
use crate::ui::composer::render_composer;
use crate::ui::pane_header::render_pane_header_and_subbars;
use crate::ui::state::{DividerDragState, UiState};

/// Renders the active tab's recursive `WatchedChannelsLayout` split tree (`WatchedView`).
pub fn render_watched_splits(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    // Handle active split divider drag updates before laying out the tree.
    handle_active_divider_drag(ui, runtime, ui_state);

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
}

fn handle_active_divider_drag(ui: &Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let Some(mut drag) = ui_state.divider_drag.clone() else {
        return;
    };

    if !ui.input().down {
        ui_state.divider_drag = None;
        runtime.persist_active_layout();
        return;
    }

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
                drag.pair_pixels.max(200.0),
            );
            drag.last_pointer = current;
            ui_state.divider_drag = Some(drag);
        }
    }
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
) {
    match node {
        LayoutNode::Split {
            id,
            direction,
            children,
            flex,
            ..
        } => {
            let total_flex: f32 = children.iter().map(LayoutNode::flex).sum::<f32>().max(1.0);
            let split_id = id.clone();
            let dir = *direction;

            ui.key(&split_id, |ui| {
                let mut container = match dir {
                    SplitDirection::Vertical => ui.row(),
                    SplitDirection::Horizontal => ui.column(),
                };
                container = apply_flex_sizing(container, parent_direction, *flex).overflow_hidden();

                container.children(|ui| {
                    for (idx, child) in children.iter().enumerate() {
                        let frac = child.flex() / total_flex;
                        let (cw, ch) = match dir {
                            SplitDirection::Vertical => (avail_w * frac, avail_h),
                            SplitDirection::Horizontal => (avail_w, avail_h * frac),
                        };
                        render_layout_node(
                            ui,
                            runtime,
                            ui_state,
                            child,
                            Some(dir),
                            total_panels,
                            cw,
                            ch,
                        );

                        if idx + 1 < children.len() {
                            let pair_frac =
                                (children[idx].flex() + children[idx + 1].flex()) / total_flex;
                            let pair_px = match dir {
                                SplitDirection::Vertical => avail_w * pair_frac,
                                SplitDirection::Horizontal => avail_h * pair_frac,
                            };
                            render_split_divider(
                                ui, runtime, ui_state, &split_id, idx, dir, pair_px,
                            );
                        }
                    }
                });
            });
        }
        LayoutNode::Panel { id, content, flex } => {
            render_panel_node(
                ui,
                runtime,
                ui_state,
                id,
                content,
                *flex,
                parent_direction,
                total_panels,
            );
        }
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

fn render_split_divider(
    ui: &mut Ui<'_>,
    runtime: &AppRuntime,
    ui_state: &mut UiState,
    split_id: &str,
    divider_index: usize,
    direction: SplitDirection,
    pair_pixels: f32,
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
) {
    let theme = runtime.resolved_theme;
    ui_state.active_rendered_panes.insert(panel_id.to_string());
    let mut clicked_panel = false;

    ui.key(panel_id, |ui| {
        let pane_box = apply_flex_sizing(ui.column(), parent_direction, flex)
            .bg(theme.bg)
            .border(1, theme.border)
            .overflow_hidden();

        let (_, resp) = pane_box.children_with_response(|ui| {
            // 1. Channel header + sub-header bars (room state, pinned/now-playing, search, mentions, filters)
            render_pane_header_and_subbars(ui, runtime, ui_state, panel_id, content, total_panels);

            // 2. Virtualized chat feed + floating Paused pill
            render_chat_view(ui, runtime, ui_state, panel_id, content);

            // 3. ChatInput composer + Reply preview + EmotePicker + Autocomplete
            render_composer(ui, runtime, ui_state, panel_id, content);
        });

        if resp.pressed() {
            clicked_panel = true;
        }
    });

    if clicked_panel {
        ui_state.focused_pane_id = Some(panel_id.to_string());
    }
}
