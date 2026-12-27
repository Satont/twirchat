use std::time::Instant;

use cpui::{CursorIcon, FillRule, Key, Path, Place, Rect, Sizing, Ui};

use crate::theme::ResolvedTheme;
use crate::ui::state::{ActiveMainView, ModalKind, UiState};

/// Vertical deadzone around the middle-click origin (logical pixels) where
/// autoscroll velocity stays zero so idle cursor placement does not drift.
pub const AUTOSCROLL_DEADZONE_PX: f32 = 10.0;
/// Distance from the press origin (logical pixels) that promotes a held middle
/// button press from click-toggle (`Pending`) to hold-and-drag (`HoldDrag`).
pub const AUTOSCROLL_DRAG_PROMOTE_PX: f32 = 12.0;
/// Maximum vertical autoscroll speed in logical pixels per second.
pub const AUTOSCROLL_MAX_SPEED_PX_PER_SEC: f32 = 4800.0;
/// Upper bound on integration timestep so a frame hitch never causes a jump.
const AUTOSCROLL_MAX_DT_SECS: f32 = 0.05;
/// First-frame timestep cap when leaving the deadzone from rest so motion
/// begins smoothly even after pausing in the deadzone.
const AUTOSCROLL_FIRST_MOVE_DT_SECS: f32 = 1.0 / 60.0;
/// Anchor indicator radius in logical pixels.
const ANCHOR_RADIUS_PX: f32 = 13.0;
/// Right-edge scrollbar strip width excluded from autoscroll activation.
const SCROLLBAR_STRIP_WIDTH_PX: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoscrollMode {
    /// Middle button was pressed and is still held within the drag threshold.
    /// Releasing within the threshold promotes to `Locked`; dragging past it
    /// promotes to `HoldDrag`.
    Pending,
    /// Click-toggle mode: scrolling continues as the pointer moves until
    /// cancelled by any click, wheel scroll, Escape, or window/view change.
    Locked,
    /// Hold-drag mode: scrolling continues while the middle button stays held
    /// and ends immediately on release.
    HoldDrag,
}

#[derive(Debug, Clone)]
pub struct ChatAutoscrollState {
    pub pane_id: String,
    pub origin: (f32, f32),
    pub mode: AutoscrollMode,
    pub last_tick: Instant,
    pub was_moving: bool,
    pub seen_this_frame: bool,
    pub can_scroll_up: bool,
    pub can_scroll_down: bool,
}

impl ChatAutoscrollState {
    pub fn new(pane_id: String, origin: (f32, f32), mode: AutoscrollMode, now: Instant) -> Self {
        Self {
            pane_id,
            origin,
            mode,
            last_tick: now,
            was_moving: false,
            seen_this_frame: true,
            can_scroll_up: true,
            can_scroll_down: true,
        }
    }
}

/// Computes signed vertical autoscroll speed in logical pixels per second from
/// pointer vertical displacement `dy = pointer_y - origin_y`.
///
/// Returns `0.0` inside `AUTOSCROLL_DEADZONE_PX`, then ramps smoothly with a
/// linear + quadratic curve capped at `AUTOSCROLL_MAX_SPEED_PX_PER_SEC`.
pub fn compute_scroll_velocity(dy: f32) -> f32 {
    let abs_dy = dy.abs();
    if !abs_dy.is_finite() || abs_dy <= AUTOSCROLL_DEADZONE_PX {
        return 0.0;
    }
    let excess = abs_dy - AUTOSCROLL_DEADZONE_PX;
    let speed = (excess * 4.0 + excess * excess * 0.08).min(AUTOSCROLL_MAX_SPEED_PX_PER_SEC);
    speed.copysign(dy)
}

#[inline]
fn point_in_rect(px: f32, py: f32, rect: Rect) -> bool {
    rect.w > 0.0
        && rect.h > 0.0
        && px >= rect.x
        && px <= rect.x + rect.w
        && py >= rect.y
        && py <= rect.y + rect.h
}

/// Advances autoscroll lifecycle at the start of each UI frame (before global
/// hotkeys and view rendering) so cancellation inputs (`Escape`, exit clicks,
/// wheel, focus loss, modals) are consumed cleanly without leaking underneath.
pub fn begin_autoscroll_frame(
    ui: &mut Ui<'_>,
    ui_state: &mut UiState,
    active_tab_id: &str,
    last_active_tab_id: &str,
) {
    ui_state.autoscroll_consumed_frame = false;

    let Some(state) = ui_state.autoscroll.as_mut() else {
        return;
    };

    state.seen_this_frame = false;

    let global_blocked = !ui.window_focused()
        || ui_state.main_view != ActiveMainView::Chat
        || active_tab_id != last_active_tab_id
        || !matches!(ui_state.modal, ModalKind::None)
        || ui_state.message_menu.is_some()
        || ui_state.tab_context_menu.is_some()
        || ui_state.dialogs_ui.image_preview_window.is_some()
        || ui_state.divider_drag.is_some()
        || ui_state.tab_drag.is_some()
        || ui_state.pane_drag.is_some();

    if global_blocked {
        ui_state.autoscroll = None;
        ui_state.autoscroll_consumed_frame = true;
        return;
    }

    if ui.take_key(Key::Escape) {
        ui_state.autoscroll = None;
        ui_state.autoscroll_consumed_frame = true;
        return;
    }

    let inp = ui.input();
    let pointer = inp.pointer;
    let pressed = inp.pressed;
    let secondary = inp.secondary;
    let middle_pressed = inp.middle_pressed;
    let middle_released = inp.middle_released;
    let middle_down = inp.middle_down;
    let back_or_forward = inp.back || inp.forward;
    let wheel_scrolled = inp.scroll.abs() > 0.01 || inp.scroll_x.abs() > 0.01;
    let cancel = inp.cancel;

    if cancel || wheel_scrolled || back_or_forward {
        ui_state.autoscroll = None;
        ui_state.autoscroll_consumed_frame = true;
        return;
    }

    let dist_from_origin = pointer.map_or(0.0, |(px, py)| {
        (px - state.origin.0).hypot(py - state.origin.1)
    });

    let should_exit = match state.mode {
        AutoscrollMode::Pending => {
            if pressed || secondary {
                true
            } else if middle_down && dist_from_origin > AUTOSCROLL_DRAG_PROMOTE_PX {
                state.mode = AutoscrollMode::HoldDrag;
                false
            } else if middle_released || !middle_down {
                if dist_from_origin <= AUTOSCROLL_DRAG_PROMOTE_PX {
                    state.mode = AutoscrollMode::Locked;
                    false
                } else {
                    true
                }
            } else {
                false
            }
        }
        AutoscrollMode::HoldDrag => middle_released || !middle_down || pressed || secondary,
        AutoscrollMode::Locked => pressed || secondary || middle_pressed,
    };

    ui_state.autoscroll_consumed_frame = true;
    if should_exit {
        ui_state.autoscroll = None;
    }
}

/// Parameters for driving autoscroll activation and per-frame scrolling on a
/// single chat pane's virtualized list.
pub struct ChatListAutoscrollOutcome {
    /// True if this pane is currently autoscrolling (or activated this frame).
    pub active: bool,
    /// When autoscroll changed the scroll offset this frame, reports whether the
    /// resulting offset is at the bottom edge of the list.
    pub scrolled_at_end: Option<bool>,
}

/// Handles autoscroll activation on `middle_pressed` and continuous scroll
/// updates for `panel_id`'s chat list.
#[allow(clippy::too_many_arguments)]
pub fn step_pane_autoscroll(
    ui: &mut Ui<'_>,
    ui_state: &mut UiState,
    panel_id: &str,
    list_resp: &cpui::Response,
    excluded_rects: &[Rect],
    over_link: bool,
    blocked: bool,
) -> ChatListAutoscrollOutcome {
    let now = ui.input().time.unwrap_or_else(Instant::now);

    if let Some(state) = ui_state.autoscroll.as_mut()
        && state.pane_id == panel_id
    {
        if blocked {
            ui_state.autoscroll = None;
            return ChatListAutoscrollOutcome {
                active: false,
                scrolled_at_end: None,
            };
        }

        let Some(metrics) = ui.scroll_metrics(list_resp) else {
            ui_state.autoscroll = None;
            return ChatListAutoscrollOutcome {
                active: false,
                scrolled_at_end: None,
            };
        };

        let max_offset = metrics.max_offset();
        if max_offset <= 1.0 {
            ui_state.autoscroll = None;
            return ChatListAutoscrollOutcome {
                active: false,
                scrolled_at_end: None,
            };
        }

        state.seen_this_frame = true;
        let cur = ui.scroll_offset(list_resp).clamp(0.0, max_offset);
        state.can_scroll_up = cur > 0.5;
        state.can_scroll_down = cur < max_offset - 0.5;

        let dy = ui
            .input()
            .pointer
            .map_or(0.0, |(_, py)| py - state.origin.1);
        let velocity = compute_scroll_velocity(dy);
        let has_room =
            (velocity < 0.0 && cur > 0.001) || (velocity > 0.0 && cur < max_offset - 0.001);

        let mut scrolled_at_end = None;
        if velocity != 0.0 && has_room {
            let max_dt = if state.was_moving {
                AUTOSCROLL_MAX_DT_SECS
            } else {
                AUTOSCROLL_FIRST_MOVE_DT_SECS
            };
            let dt = now
                .saturating_duration_since(state.last_tick)
                .as_secs_f32()
                .min(max_dt);
            state.last_tick = now;
            state.was_moving = true;

            if dt > 0.0 {
                let next = (cur + velocity * dt).clamp(0.0, max_offset);
                if (next - cur).abs() > 0.0001 {
                    ui.set_scroll_offset(list_resp, next);
                    state.can_scroll_up = next > 0.5;
                    state.can_scroll_down = next < max_offset - 0.5;
                    scrolled_at_end = Some(next >= max_offset - 0.5);
                }
            }
            ui.request_repaint();
        } else {
            state.last_tick = now;
            state.was_moving = false;
        }

        return ChatListAutoscrollOutcome {
            active: true,
            scrolled_at_end,
        };
    }

    // Activation path: only when no autoscroll is active or just cancelled this frame.
    if ui_state.autoscroll.is_some() || ui_state.autoscroll_consumed_frame || blocked {
        return ChatListAutoscrollOutcome {
            active: false,
            scrolled_at_end: None,
        };
    }

    let inp = ui.input();
    if !inp.middle_pressed {
        return ChatListAutoscrollOutcome {
            active: false,
            scrolled_at_end: None,
        };
    }
    let Some((px, py)) = inp.pointer else {
        return ChatListAutoscrollOutcome {
            active: false,
            scrolled_at_end: None,
        };
    };

    let list_rect = list_resp.rect();
    let in_scrollbar = list_rect.w > SCROLLBAR_STRIP_WIDTH_PX
        && px >= list_rect.x + list_rect.w - SCROLLBAR_STRIP_WIDTH_PX;
    let in_excluded = excluded_rects.iter().any(|r| point_in_rect(px, py, *r));

    if !point_in_rect(px, py, list_rect)
        || !list_resp.hovered()
        || in_scrollbar
        || in_excluded
        || over_link
    {
        return ChatListAutoscrollOutcome {
            active: false,
            scrolled_at_end: None,
        };
    }

    let Some(metrics) = ui.scroll_metrics(list_resp) else {
        return ChatListAutoscrollOutcome {
            active: false,
            scrolled_at_end: None,
        };
    };
    let max_offset = metrics.max_offset();
    if max_offset <= 1.0 {
        return ChatListAutoscrollOutcome {
            active: false,
            scrolled_at_end: None,
        };
    }

    let initial_mode = if inp.middle_released && !inp.middle_down {
        AutoscrollMode::Locked
    } else {
        AutoscrollMode::Pending
    };

    let cur = ui.scroll_offset(list_resp).clamp(0.0, max_offset);
    let mut state = ChatAutoscrollState::new(panel_id.to_string(), (px, py), initial_mode, now);
    state.can_scroll_up = cur > 0.5;
    state.can_scroll_down = cur < max_offset - 0.5;
    ui_state.autoscroll = Some(state);
    ui_state.autoscroll_consumed_frame = true;
    crate::ui::chat_view::selection::clear_active_selection();

    ChatListAutoscrollOutcome {
        active: true,
        scrolled_at_end: None,
    }
}

/// Renders the window-level pointer-tracking overlay and the circular
/// middle-click autoscroll anchor indicator while autoscroll is active.
pub fn render_autoscroll_overlay(ui: &mut Ui<'_>, ui_state: &mut UiState, theme: &ResolvedTheme) {
    let Some(state) = ui_state.autoscroll.as_ref() else {
        return;
    };
    if !state.seen_this_frame
        || !matches!(ui_state.modal, ModalKind::None)
        || ui_state.message_menu.is_some()
        || ui_state.tab_context_menu.is_some()
        || ui_state.dialogs_ui.image_preview_window.is_some()
    {
        ui_state.autoscroll = None;
        return;
    }

    let origin = state.origin;
    let can_scroll_up = state.can_scroll_up;
    let can_scroll_down = state.can_scroll_down;
    let dy = ui.input().pointer.map_or(0.0, |(_, py)| py - origin.1);
    let velocity = compute_scroll_velocity(dy);

    let cursor = if velocity != 0.0 {
        CursorIcon::ResizeVertical
    } else {
        CursorIcon::AllScroll
    };

    let disc_bg = theme.popover.alpha(0.94);
    let ring_shadow = cpui::Color::hex(0x000000).alpha(if theme.is_light { 0.16 } else { 0.47 });
    let disc_border = if velocity != 0.0 {
        theme.accent.primary.alpha(0.85)
    } else {
        theme.dialog_border
    };
    let center_color = if velocity != 0.0 {
        theme.accent.primary
    } else {
        theme.text.alpha(0.9)
    };
    let up_color = if velocity < 0.0 && can_scroll_up {
        theme.accent.primary
    } else if can_scroll_up {
        theme.text.alpha(0.85)
    } else {
        theme.text2.alpha(0.28)
    };
    let down_color = if velocity > 0.0 && can_scroll_down {
        theme.accent.primary
    } else if can_scroll_down {
        theme.text.alpha(0.85)
    } else {
        theme.text2.alpha(0.28)
    };

    ui.overlay(Place::Fill).fill().children(|ui| {
        ui.canvas(Sizing::FILL, Sizing::FILL)
            .track_pointer()
            .paint(|p| {
                let (w, h) = p.size();
                if w <= 0.0 || h <= 0.0 {
                    return;
                }
                let pad = ANCHOR_RADIUS_PX + 2.0;
                let cx = origin.0.clamp(pad, (w - pad).max(pad));
                let cy = origin.1.clamp(pad, (h - pad).max(pad));
                let r = ANCHOR_RADIUS_PX;

                // Subtle outer shadow ring for contrast on both dark and light themes.
                p.rounded(
                    Rect::new(
                        cx - (r + 1.5),
                        cy - (r + 1.5),
                        (r + 1.5) * 2.0,
                        (r + 1.5) * 2.0,
                    ),
                    r + 1.5,
                    ring_shadow,
                );
                // Main circular badge.
                p.rounded(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), r, disc_bg);
                p.circle((cx, cy), r, 1.5, disc_border);

                // Center dot.
                let dot_r = 2.2;
                p.rounded(
                    Rect::new(cx - dot_r, cy - dot_r, dot_r * 2.0, dot_r * 2.0),
                    dot_r,
                    center_color,
                );

                // Up arrow triangle.
                let mut up = Path::new();
                up.move_to(cx, cy - 9.2)
                    .line_to(cx - 3.6, cy - 4.8)
                    .line_to(cx + 3.6, cy - 4.8)
                    .close();
                p.fill_path(&up, FillRule::NonZero, up_color);

                // Down arrow triangle.
                let mut down = Path::new();
                down.move_to(cx, cy + 9.2)
                    .line_to(cx - 3.6, cy + 4.8)
                    .line_to(cx + 3.6, cy + 4.8)
                    .close();
                p.fill_path(&down, FillRule::NonZero, down_color);
            });
    });

    ui.set_cursor(cursor);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn velocity_is_zero_inside_deadzone() {
        assert_eq!(compute_scroll_velocity(0.0), 0.0);
        assert_eq!(compute_scroll_velocity(AUTOSCROLL_DEADZONE_PX), 0.0);
        assert_eq!(compute_scroll_velocity(-AUTOSCROLL_DEADZONE_PX), 0.0);
        assert_eq!(compute_scroll_velocity(f32::NAN), 0.0);
        assert_eq!(compute_scroll_velocity(f32::INFINITY), 0.0);
    }

    #[test]
    fn velocity_is_symmetric_monotonic_and_capped() {
        let slow = compute_scroll_velocity(AUTOSCROLL_DEADZONE_PX + 10.0);
        let medium = compute_scroll_velocity(AUTOSCROLL_DEADZONE_PX + 60.0);
        let fast = compute_scroll_velocity(AUTOSCROLL_DEADZONE_PX + 160.0);
        let huge = compute_scroll_velocity(10_000.0);

        assert!(slow > 0.0);
        assert!(medium > slow);
        assert!(fast > medium);
        assert_eq!(huge, AUTOSCROLL_MAX_SPEED_PX_PER_SEC);
        assert_eq!(
            compute_scroll_velocity(-(AUTOSCROLL_DEADZONE_PX + 60.0)),
            -medium
        );
        assert_eq!(
            compute_scroll_velocity(-10_000.0),
            -AUTOSCROLL_MAX_SPEED_PX_PER_SEC
        );
    }
}
