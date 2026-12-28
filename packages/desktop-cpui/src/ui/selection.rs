use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use cpui::{Color, CursorIcon, Font, FontSystem, Rect, TextDirection, Ui};
use unicode_segmentation::UnicodeSegmentation;

use crate::domain::RenderToken;
use crate::model::{
    Language, MessageKind, NoticeKind, Platform, TimestampFormat, UsernameDisplayMode,
};
use crate::runtime::EnrichedChatRow;
use crate::ui::message_row::format_membership_notice_text;
use crate::ui::widgets::format_author_name;

pub const SELECTION_DRAG_THRESHOLD_PX: f32 = 4.0;
const DOUBLE_CLICK_WINDOW: Duration = Duration::from_millis(500);
const DOUBLE_CLICK_SLOP_PX: f32 = 4.0;
const VERTICAL_HIT_SLACK_PX: f32 = 18.0;
const EDGE_SCROLL_ZONE_PX: f32 = 32.0;
const EDGE_SCROLL_MAX_SPEED_PX: f32 = 18.0;
const SCROLLBAR_STRIP_WIDTH_PX: f32 = 10.0;
const MAX_REVEALED_IGNORED_PER_PANE: usize = 512;

/// Deterministic, monotonically ordered identifier for each selectable unit within a chat row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnitId {
    CompactTimestamp,
    Author,
    CompactSeparator,
    ModernTimestamp,
    Token(u32),
    Translation,
    NoticeBody,
    NoticeDetail,
    DonationAuthor,
    DonationAmount,
    DonationMessage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SelectionPoint {
    pub row_idx: usize,
    pub unit: UnitId,
    /// UTF-8 byte offset within the unit's text (`0` or `text.len()` for atomic inline items).
    pub byte_offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionRange {
    pub start: SelectionPoint,
    pub end: SelectionPoint,
}

impl SelectionRange {
    pub fn is_empty(&self) -> bool {
        self.start >= self.end
    }

    /// O(1) 2-integer fast-path check so unselected rows perform zero shaping/allocations.
    #[inline]
    pub fn intersects_row(&self, row_idx: usize) -> bool {
        !self.is_empty() && row_idx >= self.start.row_idx && row_idx <= self.end.row_idx
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectionMode {
    #[default]
    Char,
    Word,
    Line,
}

/// Zero-allocation `Copy` hit-test record collected during visible row rendering.
#[derive(Debug, Clone, Copy)]
pub struct HitUnit {
    pub row_idx: usize,
    pub unit: UnitId,
    pub rect: Rect,
    pub font: Font,
    pub atomic: bool,
    pub text_len: usize,
    pub is_link: bool,
    pub is_interactive: bool,
}

/// Formatting settings needed to resolve unit text and copy offscreen virtualized rows.
pub struct SelectionRowFormat<'a> {
    pub compact: bool,
    pub show_ts: bool,
    pub ts_fmt: TimestampFormat,
    pub username_mode: UsernameDisplayMode,
    pub lang: Language,
    pub user_aliases: &'a HashMap<Platform, HashMap<String, String>>,
}

#[derive(Default)]
pub struct ChatSelectionState {
    pub anchor: Option<SelectionPoint>,
    pub anchor_end: Option<SelectionPoint>,
    pub focus: Option<SelectionPoint>,
    pub mode: SelectionMode,
    pub armed: bool,
    pub dragging: bool,
    pub press_origin: Option<(f32, f32)>,
    pub suppress_click_this_frame: bool,
    pub had_selection_on_press: bool,
    pub last_click_at: Option<Instant>,
    pub last_click_pos: Option<(f32, f32)>,
    pub click_streak: u8,
    pub cached_text: Option<String>,
    pub cached_range: Option<SelectionRange>,
    pub frame_units: Vec<HitUnit>,
    pub frame_excluded: Vec<Rect>,
    pub list_rect: Rect,
}

impl ChatSelectionState {
    pub fn active_range(&self) -> Option<SelectionRange> {
        let anchor = self.anchor?;
        let anchor_end = self.anchor_end.unwrap_or(anchor);
        let focus = self.focus?;
        let (start, end) = if focus < anchor {
            (focus, anchor_end)
        } else if focus > anchor_end {
            (anchor, focus)
        } else {
            (anchor, anchor_end)
        };
        (start < end).then_some(SelectionRange { start, end })
    }

    pub fn has_non_empty_selection(&self) -> bool {
        self.active_range().is_some()
    }

    pub fn is_paused(&self) -> bool {
        self.armed || self.dragging || self.has_non_empty_selection()
    }

    pub fn clear(&mut self) {
        self.anchor = None;
        self.anchor_end = None;
        self.focus = None;
        self.mode = SelectionMode::Char;
        self.armed = false;
        self.dragging = false;
        self.press_origin = None;
        self.had_selection_on_press = false;
        self.cached_text = None;
        self.cached_range = None;
    }

    fn update_cached_text(&mut self, rows: &[Arc<EnrichedChatRow>], fmt: &SelectionRowFormat<'_>) {
        let range = self.active_range();
        if range != self.cached_range {
            self.cached_range = range;
            self.cached_text = range.and_then(|r| {
                let text = format_selected_text(rows, fmt, r);
                (!text.is_empty()).then_some(text)
            });
        }
    }
}

/// Per-frame mutable context threaded into `render_message_row` so unselected rows have
/// near-zero overhead while selected rows paint exact highlight spans.
pub struct SelectionFrameCtx {
    pub panel_id: String,
    pub active_range: Option<SelectionRange>,
    pub selection_bg: Color,
    pub suppress_click: bool,
    pub is_dragging: bool,
    pub has_active_selection: bool,
    pub frame_units: Vec<HitUnit>,
    pub prev_units: Vec<HitUnit>,
    pub frame_excluded: Vec<Rect>,
}

impl SelectionFrameCtx {
    #[inline]
    pub fn row_selected(&self, row_idx: usize) -> bool {
        self.active_range.is_some_and(|r| r.intersects_row(row_idx))
    }

    #[inline]
    pub fn record_unit(&mut self, mut unit: HitUnit) {
        if unit.rect.w > 0.0 && unit.rect.h > 0.0 {
            self.frame_units.push(unit);
        } else if !self.prev_units.is_empty()
            && let Some(prev) = self
                .prev_units
                .iter()
                .find(|u| u.row_idx == unit.row_idx && u.unit == unit.unit)
        {
            unit.rect = prev.rect;
            self.frame_units.push(unit);
        }
    }

    #[inline]
    pub fn exclude_rect(&mut self, rect: Rect) {
        if rect.w > 0.0 && rect.h > 0.0 {
            self.frame_excluded.push(rect);
        }
    }
}

pub struct BeginFrameResult {
    pub ctx: SelectionFrameCtx,
    pub edge_scroll_delta: f32,
}

fn selection_store() -> &'static Mutex<HashMap<String, ChatSelectionState>> {
    static STORE: OnceLock<Mutex<HashMap<String, ChatSelectionState>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn revealed_ignored_store() -> &'static Mutex<HashMap<String, HashSet<u64>>> {
    static STORE: OnceLock<Mutex<HashMap<String, HashSet<u64>>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

// ============================================================
// Public Cross-Module API (used by `chat_view`, `hotkeys`, `menus`)
// ============================================================

/// Returns the `panel_id` of the pane that currently holds a non-empty chat text selection.
pub fn has_active_selection() -> Option<String> {
    let guard = selection_store().lock().unwrap_or_else(|e| e.into_inner());
    guard.iter().find_map(|(pane_id, st)| {
        st.cached_text
            .as_deref()
            .filter(|t| !t.is_empty())
            .map(|_| pane_id.clone())
    })
}

#[cfg(test)]
pub(super) fn visible_rendered_rows_for_pane(panel_id: &str) -> (Rect, Vec<usize>) {
    let guard = selection_store().lock().unwrap_or_else(|e| e.into_inner());
    let Some(st) = guard.get(panel_id) else {
        return (Rect::default(), Vec::new());
    };
    let list_rect = st.list_rect;
    let mut rows: Vec<usize> = st
        .frame_units
        .iter()
        .filter(|u| {
            u.rect.w > 0.0
                && u.rect.h > 0.0
                && u.rect.y + u.rect.h > list_rect.y
                && u.rect.y < list_rect.y + list_rect.h
        })
        .map(|u| u.row_idx)
        .collect();
    rows.sort_unstable();
    rows.dedup();
    (list_rect, rows)
}

/// Copies the currently active chat text selection (from any pane) to the system clipboard.
pub fn copy_active_selection(ui: &mut Ui<'_>) -> bool {
    let text = {
        let guard = selection_store().lock().unwrap_or_else(|e| e.into_inner());
        guard.values().find_map(|st| {
            st.cached_text
                .as_deref()
                .filter(|t| !t.is_empty())
                .map(str::to_string)
        })
    };
    if let Some(text) = text {
        ui.copy_text(&text);
        true
    } else {
        false
    }
}

/// Returns the cached selected plaintext for `panel_id`, if non-empty.
pub fn selected_text_for_pane(panel_id: &str) -> Option<String> {
    let guard = selection_store().lock().unwrap_or_else(|e| e.into_inner());
    guard
        .get(panel_id)
        .and_then(|st| st.cached_text.as_deref().filter(|t| !t.is_empty()))
        .map(str::to_string)
}

/// Clears any active chat selection across all panes. Returns `true` if a selection was cleared.
pub fn clear_active_selection() -> bool {
    let mut guard = selection_store().lock().unwrap_or_else(|e| e.into_inner());
    let mut cleared = false;
    for st in guard.values_mut() {
        if st.has_non_empty_selection() || st.armed || st.dragging {
            st.clear();
            cleared = true;
        }
    }
    cleared
}

/// Clears selection state for a single pane.
pub fn clear_pane_selection(panel_id: &str) {
    let mut guard = selection_store().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(st) = guard.get_mut(panel_id) {
        st.clear();
    }
}

/// Returns `true` while `panel_id` has an active, armed, or dragging selection so `chat_view`
/// freezes `filtered_cache.rows` and pauses auto-scroll.
pub fn is_pane_selection_paused(panel_id: &str) -> bool {
    let guard = selection_store().lock().unwrap_or_else(|e| e.into_inner());
    guard
        .get(panel_id)
        .is_some_and(ChatSelectionState::is_paused)
}

pub fn is_ignored_row_revealed(panel_id: &str, row_key: u64) -> bool {
    let guard = revealed_ignored_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    guard
        .get(panel_id)
        .is_some_and(|set| set.contains(&row_key))
}

pub fn reveal_ignored_row(panel_id: &str, row_key: u64) {
    let mut guard = revealed_ignored_store()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let set = guard.entry(panel_id.to_string()).or_default();
    if set.len() >= MAX_REVEALED_IGNORED_PER_PANE {
        set.clear();
    }
    set.insert(row_key);
}

// ============================================================
// Frame Lifecycle (Phase A before `ui.list`, Phase B after `ui.list`)
// ============================================================

#[allow(clippy::too_many_arguments)]
pub fn begin_pane_selection_frame(
    ui: &mut Ui<'_>,
    panel_id: &str,
    rows: &[Arc<EnrichedChatRow>],
    fmt: &SelectionRowFormat<'_>,
    selection_bg: Color,
    double_click_links: bool,
    popup_or_modal_open: bool,
    message_menu_open: bool,
) -> BeginFrameResult {
    let input = ui.input();
    let pointer = input.pointer;
    let pressed = input.pressed;
    let down = input.down;
    let released = input.released;
    let shift = input.shift;
    let cancel = input.cancel;
    let now = Instant::now();

    let mut clear_focus = false;
    let mut clear_other_panes = false;
    let mut edge_scroll_delta = 0.0_f32;
    let mut set_text_cursor = false;

    let mut guard = selection_store().lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.entry(panel_id.to_string()).or_default();
    state.suppress_click_this_frame = false;

    // Validate stored row indices against current row count (e.g. if pane switched channel).
    if rows.is_empty()
        || state.anchor.is_some_and(|a| a.row_idx >= rows.len())
        || state.focus.is_some_and(|f| f.row_idx >= rows.len())
    {
        state.clear();
    }

    let list_rect = state.list_rect;
    let in_list = pointer.is_some_and(|(px, py)| {
        list_rect.w > 0.0
            && list_rect.h > 0.0
            && px >= list_rect.x
            && px <= list_rect.x + list_rect.w
            && py >= list_rect.y
            && py <= list_rect.y + list_rect.h
    });
    let in_scrollbar = pointer.is_some_and(|(px, _)| {
        list_rect.w > SCROLLBAR_STRIP_WIDTH_PX
            && px >= list_rect.x + list_rect.w - SCROLLBAR_STRIP_WIDTH_PX
    });
    let in_excluded = pointer.is_some_and(|(px, py)| {
        state
            .frame_excluded
            .iter()
            .any(|r| point_in_rect(px, py, *r))
    });

    if cancel {
        state.armed = false;
        state.dragging = false;
        state.press_origin = None;
    }

    if !popup_or_modal_open && !message_menu_open {
        // 1. Primary mouse button down
        if pressed && let Some((px, py)) = pointer {
            if in_list && !in_scrollbar && !in_excluded {
                let had_sel = state.has_non_empty_selection();
                state.had_selection_on_press = had_sel;

                let is_multi = state
                    .last_click_at
                    .is_some_and(|at| now.saturating_duration_since(at) <= DOUBLE_CLICK_WINDOW)
                    && state
                        .last_click_pos
                        .is_some_and(|(lx, ly)| (px - lx).hypot(py - ly) <= DOUBLE_CLICK_SLOP_PX);
                state.click_streak = if is_multi {
                    (state.click_streak % 3) + 1
                } else {
                    1
                };
                state.last_click_at = Some(now);
                state.last_click_pos = Some((px, py));

                let fonts = ui.font_system();
                if shift && state.anchor.is_some() {
                    if let Some(hit) =
                        hit_test_point(fonts, rows, fmt, &state.frame_units, px, py, false)
                    {
                        state.focus = Some(hit.point);
                        state.dragging = true;
                        state.armed = false;
                        state.suppress_click_this_frame = true;
                        clear_focus = true;
                        clear_other_panes = true;
                    }
                } else if state.click_streak == 2 {
                    // Double-click directly on selectable text selects the Unicode word (or full
                    // chunked URL / atomic emote). Double-click on empty row space falls through
                    // to `reply_on_double_click`. When `double_click_links` is enabled, double-
                    // clicking a link lets the link open instead of hijacking it.
                    if let Some(hit) =
                        hit_test_direct_unit(fonts, rows, fmt, &state.frame_units, px, py)
                    {
                        if !(double_click_links && hit.is_link) {
                            let (ws, we) = word_bounds_for_point(
                                &rows[hit.point.row_idx],
                                fmt,
                                hit.point,
                                hit.atomic,
                            );
                            state.anchor = Some(ws);
                            state.anchor_end = Some(we);
                            state.focus = Some(we);
                            state.mode = SelectionMode::Word;
                            state.dragging = true;
                            state.armed = false;
                            state.press_origin = Some((px, py));
                            state.suppress_click_this_frame = true;
                            clear_focus = true;
                            clear_other_panes = true;
                        }
                    } else {
                        state.clear();
                    }
                } else if state.click_streak == 3 {
                    if let Some(hit) =
                        hit_test_point(fonts, rows, fmt, &state.frame_units, px, py, false)
                    {
                        let (ls, le) =
                            line_bounds_for_point(&rows[hit.point.row_idx], fmt, hit.point);
                        state.anchor = Some(ls);
                        state.anchor_end = Some(le);
                        state.focus = Some(le);
                        state.mode = SelectionMode::Line;
                        state.dragging = true;
                        state.armed = false;
                        state.press_origin = Some((px, py));
                        state.suppress_click_this_frame = true;
                        clear_focus = true;
                        clear_other_panes = true;
                    } else {
                        state.clear();
                    }
                } else {
                    // Single click: clear previous selection and arm drag detection.
                    if let Some(hit) =
                        hit_test_point(fonts, rows, fmt, &state.frame_units, px, py, false)
                    {
                        state.anchor = Some(hit.point);
                        state.anchor_end = Some(hit.point);
                        state.focus = Some(hit.point);
                        state.mode = SelectionMode::Char;
                        state.armed = true;
                        state.dragging = false;
                        state.press_origin = Some((px, py));
                        state.cached_text = None;
                        state.cached_range = None;
                        if had_sel {
                            state.suppress_click_this_frame = true;
                        }
                        clear_other_panes = true;
                    } else {
                        state.clear();
                        if had_sel {
                            state.had_selection_on_press = true;
                            state.suppress_click_this_frame = true;
                        }
                    }
                }
            } else if !in_list && state.has_non_empty_selection() {
                state.clear();
            }
        }

        // 2. Dragging while primary button held
        if down
            && (state.armed || state.dragging)
            && let Some((px, py)) = pointer
        {
            if state.armed
                && let Some((ox, oy)) = state.press_origin
                && (px - ox).hypot(py - oy) >= SELECTION_DRAG_THRESHOLD_PX
            {
                state.armed = false;
                state.dragging = true;
                clear_focus = true;
                clear_other_panes = true;
            }

            if state.dragging {
                state.suppress_click_this_frame = true;
                set_text_cursor = true;

                let fonts = ui.font_system();
                if let Some(hit) =
                    hit_test_point(fonts, rows, fmt, &state.frame_units, px, py, true)
                {
                    let anchor = state.anchor.unwrap_or(hit.point);
                    let anchor_end = state.anchor_end.unwrap_or(anchor);
                    match state.mode {
                        SelectionMode::Char => {
                            state.focus = Some(hit.point);
                        }
                        SelectionMode::Word => {
                            let (ws, we) = word_bounds_for_point(
                                &rows[hit.point.row_idx],
                                fmt,
                                hit.point,
                                hit.atomic,
                            );
                            state.focus = Some(if ws < anchor {
                                ws
                            } else if we > anchor_end {
                                we
                            } else {
                                anchor_end
                            });
                        }
                        SelectionMode::Line => {
                            let (ls, le) =
                                line_bounds_for_point(&rows[hit.point.row_idx], fmt, hit.point);
                            state.focus = Some(if ls < anchor {
                                ls
                            } else if le > anchor_end {
                                le
                            } else {
                                anchor_end
                            });
                        }
                    }
                }

                // Smooth edge auto-scroll when dragging near top/bottom 32px of the list viewport.
                if list_rect.h > EDGE_SCROLL_ZONE_PX * 2.0 {
                    let top_edge = list_rect.y + EDGE_SCROLL_ZONE_PX;
                    let bot_edge = list_rect.y + list_rect.h - EDGE_SCROLL_ZONE_PX;
                    if py < top_edge {
                        let t = ((top_edge - py) / EDGE_SCROLL_ZONE_PX).clamp(0.15, 1.0);
                        edge_scroll_delta = -EDGE_SCROLL_MAX_SPEED_PX * t;
                    } else if py > bot_edge {
                        let t = ((py - bot_edge) / EDGE_SCROLL_ZONE_PX).clamp(0.15, 1.0);
                        edge_scroll_delta = EDGE_SCROLL_MAX_SPEED_PX * t;
                    }
                }
            }
        }

        // 3. Primary button released (or no longer down)
        if (released || !down) && (state.armed || state.dragging || state.had_selection_on_press) {
            if state.dragging || state.had_selection_on_press {
                state.suppress_click_this_frame = true;
            }
            state.armed = false;
            state.dragging = false;
            state.had_selection_on_press = false;
            state.press_origin = None;
            if !state.has_non_empty_selection() {
                state.clear();
            }
        }
    }

    // Recompute cached copied plaintext ONLY when the selected range changes.
    state.update_cached_text(rows, fmt);

    let active_range = state.active_range();
    let suppress_click = state.suppress_click_this_frame;
    let is_dragging = state.dragging;
    let has_active_selection = active_range.is_some();

    // Reuse backing buffers from last frame with zero heap allocation after warmup.
    // Preserve previous rects only when an active selection may transition a unit between
    // bare `ui.text()` and a highlight-backed `ui.stack()`.
    let prev_units = if has_active_selection {
        state.frame_units.clone()
    } else {
        Vec::new()
    };
    let mut frame_units = std::mem::take(&mut state.frame_units);
    frame_units.clear();
    let mut frame_excluded = std::mem::take(&mut state.frame_excluded);
    frame_excluded.clear();

    if clear_other_panes {
        for (other_id, other_state) in guard.iter_mut() {
            if other_id != panel_id {
                other_state.clear();
            }
        }
    }
    drop(guard);

    if clear_focus {
        ui.clear_focus();
    }
    if set_text_cursor {
        ui.set_cursor(CursorIcon::Text);
    }

    BeginFrameResult {
        ctx: SelectionFrameCtx {
            panel_id: panel_id.to_string(),
            active_range,
            selection_bg,
            suppress_click,
            is_dragging,
            has_active_selection,
            frame_units,
            prev_units,
            frame_excluded,
        },
        edge_scroll_delta,
    }
}

pub fn end_pane_selection_frame(
    ui: &mut Ui<'_>,
    panel_id: &str,
    ctx: SelectionFrameCtx,
    list_rect: Rect,
    popup_or_modal_open: bool,
) {
    // Show I-beam cursor when hovering plain selectable chat text (not links/authors/mentions/chrome).
    if !popup_or_modal_open
        && !ctx.is_dragging
        && let Some((px, py)) = ui.input().pointer
        && point_in_rect(px, py, list_rect)
        && !(list_rect.w > SCROLLBAR_STRIP_WIDTH_PX
            && px >= list_rect.x + list_rect.w - SCROLLBAR_STRIP_WIDTH_PX)
        && !ctx.frame_excluded.iter().any(|r| point_in_rect(px, py, *r))
    {
        let over_plain_text = ctx
            .frame_units
            .iter()
            .any(|u| !u.is_interactive && point_in_rect(px, py, u.rect));
        if over_plain_text {
            ui.set_cursor(CursorIcon::Text);
        }
    }

    let mut guard = selection_store().lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.entry(panel_id.to_string()).or_default();
    state.frame_units = ctx.frame_units;
    state.frame_excluded = ctx.frame_excluded;
    state.list_rect = list_rect;
}

// ============================================================
// Selection Range Slicing & Formatting
// ============================================================

/// Returns the selected UTF-8 byte range `(start, end)` within a specific `(row_idx, unit)`,
/// or `None` if this unit is outside `range`.
#[inline]
pub fn selected_byte_range(
    range: SelectionRange,
    row_idx: usize,
    unit: UnitId,
    text_len: usize,
) -> Option<(usize, usize)> {
    if !range.intersects_row(row_idx) || text_len == 0 {
        return None;
    }
    let at_start = row_idx == range.start.row_idx;
    let at_end = row_idx == range.end.row_idx;
    if at_start && unit < range.start.unit {
        return None;
    }
    if at_end && unit > range.end.unit {
        return None;
    }
    let s = if at_start && unit == range.start.unit {
        range.start.byte_offset.min(text_len)
    } else {
        0
    };
    let e = if at_end && unit == range.end.unit {
        range.end.byte_offset.min(text_len)
    } else {
        text_len
    };
    (s < e).then_some((s, e))
}

/// Resolves the canonical text of `(row, unit)` on demand (used for hit-testing & offscreen copy).
pub fn unit_text_for_row<'a>(
    row: &'a EnrichedChatRow,
    fmt: &SelectionRowFormat<'_>,
    unit: UnitId,
) -> Option<Cow<'a, str>> {
    match unit {
        UnitId::CompactTimestamp => {
            if !fmt.show_ts {
                return None;
            }
            Some(Cow::Owned(
                row.display_cache
                    .timestamp_compact(row.message.timestamp_ms, fmt.ts_fmt)
                    .to_string(),
            ))
        }
        UnitId::ModernTimestamp => {
            if !fmt.show_ts {
                return None;
            }
            Some(Cow::Owned(
                row.display_cache
                    .timestamp(row.message.timestamp_ms, fmt.ts_fmt)
                    .to_string(),
            ))
        }
        UnitId::Author => {
            let alias = fmt
                .user_aliases
                .get(&row.message.platform)
                .and_then(|per_plat| per_plat.get(row.message.author.id.as_str()))
                .map(String::as_str);
            Some(Cow::Owned(format_author_name(
                &row.message.author,
                fmt.username_mode,
                alias,
            )))
        }
        UnitId::CompactSeparator => {
            Some(Cow::Borrowed(if row.message.kind == MessageKind::Action {
                " "
            } else {
                ": "
            }))
        }
        UnitId::Token(idx) => row.tokens.get(idx as usize).map(RenderToken::copy_text),
        UnitId::Translation => row
            .translated_text
            .as_deref()
            .map(|t| Cow::Owned(format!("↳ {t}"))),
        UnitId::NoticeBody => {
            if let Some(held) = &row.automod_held {
                Some(Cow::Borrowed(held.text.as_str()))
            } else if let Some(notice) = row
                .message
                .metadata
                .as_ref()
                .and_then(|m| m.twitch_notice.as_ref())
                && matches!(notice.kind, NoticeKind::Join | NoticeKind::Part)
            {
                Some(Cow::Owned(format_membership_notice_text(
                    notice.kind,
                    &row.message.text,
                    fmt.lang,
                )))
            } else {
                Some(Cow::Borrowed(row.message.text.as_str()))
            }
        }
        UnitId::NoticeDetail => row
            .message
            .metadata
            .as_ref()
            .and_then(|m| m.twitch_notice.as_ref())
            .and_then(|n| n.detail.as_deref())
            .filter(|s| !s.trim().is_empty())
            .map(Cow::Borrowed),
        UnitId::DonationAuthor => row
            .donation
            .as_ref()
            .map(|d| Cow::Borrowed(d.username.as_str())),
        UnitId::DonationAmount => row
            .donation
            .as_ref()
            .map(|d| Cow::Owned(format!("donated {}", d.amount_display()))),
        UnitId::DonationMessage => row
            .donation
            .as_ref()
            .map(|d| d.message.trim())
            .filter(|s| !s.is_empty())
            .map(Cow::Borrowed),
    }
}

/// Formats the selected plaintext across `range.start.row_idx..=range.end.row_idx`, including
/// all offscreen virtualized middle rows.
pub fn format_selected_text(
    rows: &[Arc<EnrichedChatRow>],
    fmt: &SelectionRowFormat<'_>,
    range: SelectionRange,
) -> String {
    if range.is_empty() || rows.is_empty() {
        return String::new();
    }
    let last_row = range.end.row_idx.min(rows.len() - 1);
    let mut lines: Vec<String> = Vec::new();
    for (row_idx, row) in rows
        .iter()
        .enumerate()
        .take(last_row + 1)
        .skip(range.start.row_idx)
    {
        let line = format_single_row_selection(row, fmt, range, row_idx);
        if !line.is_empty() {
            lines.push(line);
        }
    }
    lines.join("\n")
}

fn format_single_row_selection(
    row: &EnrichedChatRow,
    fmt: &SelectionRowFormat<'_>,
    range: SelectionRange,
    row_idx: usize,
) -> String {
    // 1. AutoMod held row
    if let Some(held) = &row.automod_held {
        return slice_unit(&held.text, range, row_idx, UnitId::NoticeBody)
            .unwrap_or_default()
            .to_string();
    }

    // 1b. Donation card row
    if let Some(entry) = &row.donation {
        let mut out = String::new();
        let author_part =
            slice_unit(&entry.username, range, row_idx, UnitId::DonationAuthor).unwrap_or_default();
        let amount_text = format!("donated {}", entry.amount_display());
        let amount_part =
            slice_unit(&amount_text, range, row_idx, UnitId::DonationAmount).unwrap_or_default();
        let msg_text = entry.message.trim();
        let msg_part = if msg_text.is_empty() {
            ""
        } else {
            slice_unit(msg_text, range, row_idx, UnitId::DonationMessage).unwrap_or_default()
        };
        if !author_part.is_empty() {
            out.push_str(author_part);
        }
        if !amount_part.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(amount_part);
        }
        if !msg_part.is_empty() {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(msg_part);
        }
        return out;
    }

    // 2. 7TV system notice row
    if row
        .message
        .metadata
        .as_ref()
        .and_then(|m| m.seven_tv_action)
        .is_some()
    {
        let mut out = String::new();
        if let Some(ts) = unit_text_for_row(row, fmt, UnitId::CompactTimestamp)
            && let Some(s) = slice_unit(&ts, range, row_idx, UnitId::CompactTimestamp)
        {
            out.push_str(s);
        }
        append_tokens_selection(&mut out, &row.tokens, range, row_idx);
        return out;
    }

    // 3. Twitch notice row
    if let Some(notice) = row
        .message
        .metadata
        .as_ref()
        .and_then(|m| m.twitch_notice.as_ref())
    {
        let mut out = String::new();
        if let Some(ts) = unit_text_for_row(row, fmt, UnitId::CompactTimestamp)
            && let Some(s) = slice_unit(&ts, range, row_idx, UnitId::CompactTimestamp)
        {
            out.push_str(s);
        }
        if let Some(body_text) = unit_text_for_row(row, fmt, UnitId::NoticeBody)
            && let Some(body) = slice_unit(&body_text, range, row_idx, UnitId::NoticeBody)
        {
            out.push_str(body);
        }
        if let Some(detail) = notice.detail.as_deref().filter(|d| !d.trim().is_empty())
            && let Some(ds) = slice_unit(detail, range, row_idx, UnitId::NoticeDetail)
        {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(ds);
        }
        return out;
    }

    // 4. Standard chat message row
    let mut out = String::new();
    if fmt.compact {
        if let Some(ts) = unit_text_for_row(row, fmt, UnitId::CompactTimestamp)
            && let Some(s) = slice_unit(&ts, range, row_idx, UnitId::CompactTimestamp)
        {
            out.push_str(s);
        }
        if let Some(author) = unit_text_for_row(row, fmt, UnitId::Author)
            && let Some(s) = slice_unit(&author, range, row_idx, UnitId::Author)
        {
            out.push_str(s);
        }
        if let Some(sep) = unit_text_for_row(row, fmt, UnitId::CompactSeparator)
            && let Some(s) = slice_unit(&sep, range, row_idx, UnitId::CompactSeparator)
        {
            out.push_str(s);
        }
        append_tokens_selection(&mut out, &row.tokens, range, row_idx);
    } else {
        // Modern layout: format `author: message` (`/me` without `:`) when both author and body
        // are included in the selection; preserve timestamp when only header/timestamp is selected.
        let author_part = unit_text_for_row(row, fmt, UnitId::Author)
            .and_then(|a| slice_unit(&a, range, row_idx, UnitId::Author).map(str::to_string))
            .unwrap_or_default();
        let ts_part = unit_text_for_row(row, fmt, UnitId::ModernTimestamp)
            .and_then(|t| {
                slice_unit(&t, range, row_idx, UnitId::ModernTimestamp).map(str::to_string)
            })
            .unwrap_or_default();
        let mut body_part = String::new();
        append_tokens_selection(&mut body_part, &row.tokens, range, row_idx);

        if !author_part.is_empty() && !body_part.is_empty() {
            out.push_str(&author_part);
            if row.message.kind == MessageKind::Action {
                out.push(' ');
            } else {
                out.push_str(": ");
            }
            out.push_str(&body_part);
        } else if !author_part.is_empty() && !ts_part.is_empty() {
            out.push_str(&author_part);
            out.push(' ');
            out.push_str(&ts_part);
        } else {
            out.push_str(&author_part);
            out.push_str(&ts_part);
            out.push_str(&body_part);
        }
    }

    if let Some(tr_text) = unit_text_for_row(row, fmt, UnitId::Translation)
        && let Some(s) = slice_unit(&tr_text, range, row_idx, UnitId::Translation)
    {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(s);
    }

    out
}

fn append_tokens_selection(
    out: &mut String,
    tokens: &[RenderToken],
    range: SelectionRange,
    row_idx: usize,
) {
    let mut prev_was_spaced_emote = false;
    for (idx, token) in tokens.iter().enumerate() {
        let text = token.copy_text();
        let Some(slice) = slice_unit(&text, range, row_idx, UnitId::Token(idx as u32)) else {
            continue;
        };
        if slice.is_empty() {
            continue;
        }
        if prev_was_spaced_emote && !slice.starts_with(char::is_whitespace) {
            out.push(' ');
        }
        out.push_str(slice);
        prev_was_spaced_emote =
            matches!(token, RenderToken::Emote { .. }) && !token.is_zero_space_emote();
    }
}

/// Safely slices `text` using `selected_byte_range`, clamping indices to valid UTF-8 boundaries.
pub fn slice_unit(text: &str, range: SelectionRange, row_idx: usize, unit: UnitId) -> Option<&str> {
    let (raw_s, raw_e) = selected_byte_range(range, row_idx, unit, text.len())?;
    let s = floor_char_boundary(text, raw_s);
    let e = ceil_char_boundary(text, raw_e);
    (s < e).then(|| &text[s..e])
}

#[inline]
pub fn floor_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[inline]
pub fn ceil_char_boundary(s: &str, idx: usize) -> usize {
    let mut i = idx.min(s.len());
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

// ============================================================
// Hit Testing & Word / Line Granularity
// ============================================================

struct HitResult {
    point: SelectionPoint,
    atomic: bool,
    is_link: bool,
}

#[inline]
fn point_in_rect(px: f32, py: f32, r: Rect) -> bool {
    px >= r.x && px <= r.x + r.w && py >= r.y && py <= r.y + r.h
}

fn byte_offset_in_unit(
    fonts: &FontSystem,
    row: &EnrichedChatRow,
    fmt: &SelectionRowFormat<'_>,
    hit: &HitUnit,
    px: f32,
) -> usize {
    if hit.atomic {
        if px < hit.rect.x + hit.rect.w * 0.5 {
            0
        } else {
            hit.text_len
        }
    } else if let Some(text) = unit_text_for_row(row, fmt, hit.unit) {
        let local_x = (px - hit.rect.x).max(0.0);
        fonts
            .index_at(hit.font, &text, TextDirection::Ltr, local_x)
            .min(text.len())
    } else {
        0
    }
}

fn hit_test_direct_unit(
    fonts: &FontSystem,
    rows: &[Arc<EnrichedChatRow>],
    fmt: &SelectionRowFormat<'_>,
    units: &[HitUnit],
    px: f32,
    py: f32,
) -> Option<HitResult> {
    let u = units.iter().find(|u| {
        u.row_idx < rows.len()
            && py >= u.rect.y - 2.0
            && py <= u.rect.y + u.rect.h + 2.0
            && px >= u.rect.x - 2.0
            && px <= u.rect.x + u.rect.w + 2.0
    })?;
    let byte_offset = byte_offset_in_unit(fonts, &rows[u.row_idx], fmt, u, px);
    Some(HitResult {
        point: SelectionPoint {
            row_idx: u.row_idx,
            unit: u.unit,
            byte_offset,
        },
        atomic: u.atomic,
        is_link: u.is_link,
    })
}

fn hit_test_point(
    fonts: &FontSystem,
    rows: &[Arc<EnrichedChatRow>],
    fmt: &SelectionRowFormat<'_>,
    units: &[HitUnit],
    px: f32,
    py: f32,
    clamp_outside: bool,
) -> Option<HitResult> {
    if units.is_empty() {
        return None;
    }

    // 1. Direct hit inside a unit rect.
    if let Some(u) = units
        .iter()
        .find(|u| u.row_idx < rows.len() && point_in_rect(px, py, u.rect))
    {
        let byte_offset = byte_offset_in_unit(fonts, &rows[u.row_idx], fmt, u, px);
        return Some(HitResult {
            point: SelectionPoint {
                row_idx: u.row_idx,
                unit: u.unit,
                byte_offset,
            },
            atomic: u.atomic,
            is_link: u.is_link,
        });
    }

    // 2. Find nearest visual line vertically (with 18px slack on initial click, unbounded on drag).
    let mut best_dy = f32::INFINITY;
    let mut best_unit: Option<&HitUnit> = None;
    for u in units {
        if u.row_idx >= rows.len() {
            continue;
        }
        let dy = if py < u.rect.y {
            u.rect.y - py
        } else if py > u.rect.y + u.rect.h {
            py - (u.rect.y + u.rect.h)
        } else {
            0.0
        };
        if dy < best_dy {
            best_dy = dy;
            best_unit = Some(u);
        }
    }
    let anchor_u = best_unit?;
    if !clamp_outside && best_dy > VERTICAL_HIT_SLACK_PX {
        return None;
    }

    let line_cy = anchor_u.rect.y + anchor_u.rect.h * 0.5;
    let line_h = anchor_u.rect.h;

    // Collect units belonging to the same visual line, sorted left-to-right.
    let mut line_units: Vec<&HitUnit> = units
        .iter()
        .filter(|u| {
            u.row_idx < rows.len()
                && ((u.rect.y + u.rect.h * 0.5) - line_cy).abs() <= line_h.max(u.rect.h) * 0.6
        })
        .collect();
    if line_units.is_empty() {
        return None;
    }
    line_units.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));

    let first = line_units[0];
    if px < first.rect.x {
        return Some(HitResult {
            point: SelectionPoint {
                row_idx: first.row_idx,
                unit: first.unit,
                byte_offset: 0,
            },
            atomic: first.atomic,
            is_link: first.is_link,
        });
    }
    let last = *line_units.last()?;
    if px >= last.rect.x + last.rect.w {
        return Some(HitResult {
            point: SelectionPoint {
                row_idx: last.row_idx,
                unit: last.unit,
                byte_offset: last.text_len,
            },
            atomic: last.atomic,
            is_link: last.is_link,
        });
    }

    // Pointer is horizontally inside the line (either inside a unit or in a small gap between two).
    for pair in line_units.windows(2) {
        let left = pair[0];
        let right = pair[1];
        if px >= left.rect.x && px <= left.rect.x + left.rect.w {
            let byte_offset = byte_offset_in_unit(fonts, &rows[left.row_idx], fmt, left, px);
            return Some(HitResult {
                point: SelectionPoint {
                    row_idx: left.row_idx,
                    unit: left.unit,
                    byte_offset,
                },
                atomic: left.atomic,
                is_link: left.is_link,
            });
        }
        if px > left.rect.x + left.rect.w && px < right.rect.x {
            let dist_left = px - (left.rect.x + left.rect.w);
            let dist_right = right.rect.x - px;
            return if dist_left <= dist_right {
                Some(HitResult {
                    point: SelectionPoint {
                        row_idx: left.row_idx,
                        unit: left.unit,
                        byte_offset: left.text_len,
                    },
                    atomic: left.atomic,
                    is_link: left.is_link,
                })
            } else {
                Some(HitResult {
                    point: SelectionPoint {
                        row_idx: right.row_idx,
                        unit: right.unit,
                        byte_offset: 0,
                    },
                    atomic: right.atomic,
                    is_link: right.is_link,
                })
            };
        }
    }

    let byte_offset = byte_offset_in_unit(fonts, &rows[last.row_idx], fmt, last, px);
    Some(HitResult {
        point: SelectionPoint {
            row_idx: last.row_idx,
            unit: last.unit,
            byte_offset,
        },
        atomic: last.atomic,
        is_link: last.is_link,
    })
}

/// Computes double-click Unicode word bounds (or full chunked URL / mention / atomic emote).
pub fn word_bounds_for_point(
    row: &EnrichedChatRow,
    fmt: &SelectionRowFormat<'_>,
    pt: SelectionPoint,
    atomic: bool,
) -> (SelectionPoint, SelectionPoint) {
    if let UnitId::Token(idx) = pt.unit
        && let Some(tok) = row.tokens.get(idx as usize)
    {
        match tok {
            RenderToken::Emote { .. } => {
                let len = tok.copy_text().len();
                return (
                    SelectionPoint {
                        row_idx: pt.row_idx,
                        unit: pt.unit,
                        byte_offset: 0,
                    },
                    SelectionPoint {
                        row_idx: pt.row_idx,
                        unit: pt.unit,
                        byte_offset: len,
                    },
                );
            }
            RenderToken::Link { .. } | RenderToken::Mention { .. } => {
                let mut start_i = idx as usize;
                while start_i > 0 && row.tokens[start_i].joined_to_prev() {
                    start_i -= 1;
                }
                let mut end_i = idx as usize;
                while end_i + 1 < row.tokens.len() && row.tokens[end_i + 1].joined_to_prev() {
                    end_i += 1;
                }
                let end_len = row.tokens[end_i].copy_text().trim_end().len();
                return (
                    SelectionPoint {
                        row_idx: pt.row_idx,
                        unit: UnitId::Token(start_i as u32),
                        byte_offset: 0,
                    },
                    SelectionPoint {
                        row_idx: pt.row_idx,
                        unit: UnitId::Token(end_i as u32),
                        byte_offset: end_len,
                    },
                );
            }
            RenderToken::Text(text) => {
                let (ws, we) = unicode_word_bounds_in_str(text, pt.byte_offset);
                // Expand across adjacent chunked long-word `RenderToken::Text` tokens when there
                // is no whitespace separating them.
                let mut start_i = idx as usize;
                let mut start_byte = ws;
                if start_byte == 0 && !text.starts_with(char::is_whitespace) {
                    while start_i > 0 {
                        if let RenderToken::Text(prev_t) = &row.tokens[start_i - 1]
                            && !prev_t.is_empty()
                            && !prev_t.ends_with(char::is_whitespace)
                        {
                            start_i -= 1;
                            start_byte = 0;
                        } else {
                            break;
                        }
                    }
                }
                let mut end_i = idx as usize;
                let mut end_byte = we;
                if end_byte == text.len() && !text.ends_with(char::is_whitespace) {
                    while end_i + 1 < row.tokens.len() {
                        if let RenderToken::Text(next_t) = &row.tokens[end_i + 1]
                            && !next_t.is_empty()
                            && !next_t.starts_with(char::is_whitespace)
                        {
                            end_i += 1;
                            end_byte = next_t.trim_end().len();
                            if next_t.ends_with(char::is_whitespace) {
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                }
                return (
                    SelectionPoint {
                        row_idx: pt.row_idx,
                        unit: UnitId::Token(start_i as u32),
                        byte_offset: start_byte,
                    },
                    SelectionPoint {
                        row_idx: pt.row_idx,
                        unit: UnitId::Token(end_i as u32),
                        byte_offset: end_byte,
                    },
                );
            }
        }
    }

    let Some(text) = unit_text_for_row(row, fmt, pt.unit) else {
        return (pt, pt);
    };
    if atomic {
        return (
            SelectionPoint {
                row_idx: pt.row_idx,
                unit: pt.unit,
                byte_offset: 0,
            },
            SelectionPoint {
                row_idx: pt.row_idx,
                unit: pt.unit,
                byte_offset: text.len(),
            },
        );
    }
    let (ws, we) = unicode_word_bounds_in_str(&text, pt.byte_offset);
    (
        SelectionPoint {
            row_idx: pt.row_idx,
            unit: pt.unit,
            byte_offset: ws,
        },
        SelectionPoint {
            row_idx: pt.row_idx,
            unit: pt.unit,
            byte_offset: we,
        },
    )
}

/// Computes Unicode UAX #29 word bounds `(start, end)` around `byte_offset`.
pub fn unicode_word_bounds_in_str(text: &str, byte_offset: usize) -> (usize, usize) {
    if text.is_empty() {
        return (0, 0);
    }
    let offset = floor_char_boundary(text, byte_offset);
    let segments: Vec<(usize, &str)> = text.split_word_bound_indices().collect();
    if segments.is_empty() {
        return (0, text.len());
    }

    // Prefer the segment containing `offset` (or the previous non-whitespace segment if `offset`
    // landed right at the boundary before trailing whitespace).
    for (i, &(start, seg)) in segments.iter().enumerate() {
        let end = start + seg.len();
        if offset >= start && offset < end {
            if seg.chars().all(char::is_whitespace) && i > 0 {
                let (ps, pseg) = segments[i - 1];
                return (ps, ps + pseg.len());
            }
            return (start, end);
        }
    }

    // `offset == text.len()` -> pick the last non-whitespace segment if available.
    for &(start, seg) in segments.iter().rev() {
        if !seg.chars().all(char::is_whitespace) {
            return (start, start + seg.len());
        }
    }
    let (s, seg) = segments[segments.len() - 1];
    (s, s + seg.len())
}

/// Computes triple-click bounds: full message body if clicked in body tokens, or full row if
/// clicked on timestamp/author/separator.
pub fn line_bounds_for_point(
    row: &EnrichedChatRow,
    fmt: &SelectionRowFormat<'_>,
    pt: SelectionPoint,
) -> (SelectionPoint, SelectionPoint) {
    let last_token_end = row.tokens.last().map(|tok| {
        let last_idx = (row.tokens.len() - 1) as u32;
        let len = tok.copy_text().trim_end().len();
        SelectionPoint {
            row_idx: pt.row_idx,
            unit: UnitId::Token(last_idx),
            byte_offset: len,
        }
    });

    match pt.unit {
        UnitId::Token(_) => {
            if let Some(end_pt) = last_token_end {
                (
                    SelectionPoint {
                        row_idx: pt.row_idx,
                        unit: UnitId::Token(0),
                        byte_offset: 0,
                    },
                    end_pt,
                )
            } else {
                (pt, pt)
            }
        }
        UnitId::CompactTimestamp
        | UnitId::Author
        | UnitId::CompactSeparator
        | UnitId::ModernTimestamp => {
            let first_unit = if fmt.compact && fmt.show_ts {
                UnitId::CompactTimestamp
            } else {
                UnitId::Author
            };
            let end_pt = last_token_end.unwrap_or_else(|| {
                let len =
                    unit_text_for_row(row, fmt, UnitId::Author).map_or(0, |t| t.trim_end().len());
                SelectionPoint {
                    row_idx: pt.row_idx,
                    unit: UnitId::Author,
                    byte_offset: len,
                }
            });
            (
                SelectionPoint {
                    row_idx: pt.row_idx,
                    unit: first_unit,
                    byte_offset: 0,
                },
                end_pt,
            )
        }
        UnitId::DonationAuthor | UnitId::DonationAmount => {
            let amount_len = unit_text_for_row(row, fmt, UnitId::DonationAmount)
                .map_or(0, |t| t.trim_end().len());
            (
                SelectionPoint {
                    row_idx: pt.row_idx,
                    unit: UnitId::DonationAuthor,
                    byte_offset: 0,
                },
                SelectionPoint {
                    row_idx: pt.row_idx,
                    unit: UnitId::DonationAmount,
                    byte_offset: amount_len,
                },
            )
        }
        UnitId::Translation
        | UnitId::NoticeBody
        | UnitId::NoticeDetail
        | UnitId::DonationMessage => {
            let len = unit_text_for_row(row, fmt, pt.unit).map_or(0, |t| t.trim_end().len());
            (
                SelectionPoint {
                    row_idx: pt.row_idx,
                    unit: pt.unit,
                    byte_offset: 0,
                },
                SelectionPoint {
                    row_idx: pt.row_idx,
                    unit: pt.unit,
                    byte_offset: len,
                },
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        MessageSimilarityFlags, RowClassification, TokenizeOptions, build_message_tokens,
    };
    use crate::model::{
        ChatAuthor, EmoteOccurrence, EmoteProvider, EmoteSource, EmoteSpan, NormalizedChatMessage,
    };
    use crate::ui::widgets::format_timestamp;

    fn make_row(
        row_key: u64,
        author: &str,
        text: &str,
        kind: MessageKind,
        emotes: Vec<EmoteOccurrence>,
    ) -> Arc<EnrichedChatRow> {
        let message = NormalizedChatMessage {
            id: format!("m-{row_key}"),
            local_twitch_echo_id: None,
            platform: Platform::Twitch,
            channel_id: "satont".to_string(),
            author: ChatAuthor {
                id: format!("u-{row_key}"),
                username: Some(author.to_ascii_lowercase()),
                display_name: author.to_string(),
                color: None,
                avatar_url: None,
                badges: Vec::new(),
            },
            text: text.to_string(),
            emotes,
            timestamp_ms: 1_700_000_000_000,
            kind,
            metadata: None,
            reply: None,
            delivery: None,
        };
        let tokens = build_message_tokens(&message, TokenizeOptions::default());
        Arc::new(EnrichedChatRow {
            row_key,
            message,
            tokens,
            classification: RowClassification::default(),
            similarity: MessageSimilarityFlags {
                similar: false,
                gray: false,
                trigger_highlights: true,
            },
            moderation: None,
            translated_text: None,
            automod_held: None,
            donation: None,
            preview_urls: Arc::from([]),
            display_cache: crate::runtime::RowDisplayCache::default(),
        })
    }

    #[test]
    fn sub_character_cyrillic_utf8_slicing_is_exact_and_safe() {
        let row = make_row(1, "Alice", "привет мир", MessageKind::Message, Vec::new());
        let aliases = HashMap::new();
        let fmt = SelectionRowFormat {
            compact: false,
            show_ts: false,
            ts_fmt: TimestampFormat::HhMm24,
            username_mode: UsernameDisplayMode::Localized,
            lang: Language::En,
            user_aliases: &aliases,
        };
        // "привет " = bytes: п(0..2) р(2..4) и(4..6) в(6..8) е(8..10) т(10..12) ' '(12..13)
        // Test mid-codepoint byte offsets (3..9 -> floors to 2, ceils to 10 => "риве")!
        let range = SelectionRange {
            start: SelectionPoint {
                row_idx: 0,
                unit: UnitId::Token(0),
                byte_offset: 3,
            },
            end: SelectionPoint {
                row_idx: 0,
                unit: UnitId::Token(0),
                byte_offset: 9,
            },
        };
        assert_eq!(format_selected_text(&[row], &fmt, range), "риве");
    }

    #[test]
    fn copies_atomic_emotes_zero_width_overlays_and_zero_space_modifiers() {
        let emotes = vec![
            EmoteOccurrence {
                id: "e1".to_string(),
                name: "Kappa".to_string(),
                image_url: "https://cdn/kappa.webp".to_string(),
                scale_urls: None,
                positions: vec![EmoteSpan { start: 6, end: 10 }],
                aspect_ratio: Some(1.0),
                source: Some(EmoteSource::SevenTv),
                provider: Some(EmoteProvider::SevenTv),
                animated: Some(false),
                zero_width: Some(false),
                modifier: Some(false),
            },
            EmoteOccurrence {
                id: "e2".to_string(),
                name: "Hat".to_string(),
                image_url: "https://cdn/hat.webp".to_string(),
                scale_urls: None,
                positions: vec![EmoteSpan { start: 12, end: 14 }],
                aspect_ratio: Some(1.0),
                source: Some(EmoteSource::SevenTv),
                provider: Some(EmoteProvider::SevenTv),
                animated: Some(false),
                zero_width: Some(true),
                modifier: Some(false),
            },
        ];
        let row = make_row(
            1,
            "Alice",
            "hello Kappa Hat world",
            MessageKind::Message,
            emotes,
        );
        let aliases = HashMap::new();
        let fmt = SelectionRowFormat {
            compact: false,
            show_ts: false,
            ts_fmt: TimestampFormat::HhMm24,
            username_mode: UsernameDisplayMode::Localized,
            lang: Language::En,
            user_aliases: &aliases,
        };
        let range = SelectionRange {
            start: SelectionPoint {
                row_idx: 0,
                unit: UnitId::Token(0),
                byte_offset: 0,
            },
            end: SelectionPoint {
                row_idx: 0,
                unit: UnitId::Token(2),
                byte_offset: 5,
            },
        };
        assert_eq!(
            format_selected_text(&[row], &fmt, range),
            "hello Kappa Hat world"
        );

        // Zero-space modifier (`z!`) between two emotes copies without inserting a space.
        let zs_emotes = vec![
            EmoteOccurrence {
                id: "e1".to_string(),
                name: "Kappa".to_string(),
                image_url: "https://cdn/kappa.webp".to_string(),
                scale_urls: None,
                positions: vec![EmoteSpan { start: 3, end: 7 }],
                aspect_ratio: Some(1.0),
                source: Some(EmoteSource::SevenTv),
                provider: Some(EmoteProvider::SevenTv),
                animated: Some(false),
                zero_width: Some(false),
                modifier: Some(false),
            },
            EmoteOccurrence {
                id: "e3".to_string(),
                name: "Pog".to_string(),
                image_url: "https://cdn/pog.webp".to_string(),
                scale_urls: None,
                positions: vec![EmoteSpan { start: 9, end: 11 }],
                aspect_ratio: Some(1.0),
                source: Some(EmoteSource::SevenTv),
                provider: Some(EmoteProvider::SevenTv),
                animated: Some(false),
                zero_width: Some(false),
                modifier: Some(false),
            },
        ];
        let zs_row = make_row(2, "Alice", "z! Kappa Pog", MessageKind::Message, zs_emotes);
        let zs_range = SelectionRange {
            start: SelectionPoint {
                row_idx: 0,
                unit: UnitId::Token(0),
                byte_offset: 0,
            },
            end: SelectionPoint {
                row_idx: 0,
                unit: UnitId::Token(1),
                byte_offset: "Pog".len(),
            },
        };
        assert_eq!(format_selected_text(&[zs_row], &fmt, zs_range), "KappaPog");
    }

    #[test]
    fn formats_modern_and_compact_multi_row_including_action_and_offscreen_middle_rows() {
        let rows = vec![
            make_row(1, "Alice", "first msg", MessageKind::Message, Vec::new()),
            make_row(2, "Bob", "waves happily", MessageKind::Action, Vec::new()),
            make_row(
                3,
                "Charlie",
                "@satont, check https://example.com/very/long/path/segment/exceeding/28/graphemes",
                MessageKind::Message,
                Vec::new(),
            ),
        ];
        let aliases = HashMap::new();
        let modern_fmt = SelectionRowFormat {
            compact: false,
            show_ts: true,
            ts_fmt: TimestampFormat::HhMm24,
            username_mode: UsernameDisplayMode::Localized,
            lang: Language::En,
            user_aliases: &aliases,
        };
        let last_tok = (rows[2].tokens.len() - 1) as u32;
        let last_len = rows[2].tokens[last_tok as usize].copy_text().len();
        let range = SelectionRange {
            start: SelectionPoint {
                row_idx: 0,
                unit: UnitId::Author,
                byte_offset: 0,
            },
            end: SelectionPoint {
                row_idx: 2,
                unit: UnitId::Token(last_tok),
                byte_offset: last_len,
            },
        };
        assert_eq!(
            format_selected_text(&rows, &modern_fmt, range),
            "Alice: first msg\nBob waves happily\nCharlie: @satont, check https://example.com/very/long/path/segment/exceeding/28/graphemes"
        );

        let compact_fmt = SelectionRowFormat {
            compact: true,
            show_ts: true,
            ts_fmt: TimestampFormat::HhMm24,
            username_mode: UsernameDisplayMode::Localized,
            lang: Language::En,
            user_aliases: &aliases,
        };
        let ts = format_timestamp(1_700_000_000_000, TimestampFormat::HhMm24);
        let compact_range = SelectionRange {
            start: SelectionPoint {
                row_idx: 0,
                unit: UnitId::CompactTimestamp,
                byte_offset: 0,
            },
            end: SelectionPoint {
                row_idx: 1,
                unit: UnitId::Token(1),
                byte_offset: "happily".len(),
            },
        };
        assert_eq!(
            format_selected_text(&rows, &compact_fmt, compact_range),
            format!("{ts} Alice: first msg\n{ts} Bob waves happily")
        );
    }

    #[test]
    fn double_click_unicode_word_bounds_and_anchor_drag_extension() {
        let row = make_row(
            1,
            "Alice",
            "привет, https://example.com/very/long/path/segment/exceeding/28/graphemes мир",
            MessageKind::Message,
            Vec::new(),
        );
        let aliases = HashMap::new();
        let fmt = SelectionRowFormat {
            compact: false,
            show_ts: false,
            ts_fmt: TimestampFormat::HhMm24,
            username_mode: UsernameDisplayMode::Localized,
            lang: Language::En,
            user_aliases: &aliases,
        };

        // Double-click inside Cyrillic word "привет," -> selects "привет" without punctuation
        let (ws, we) = word_bounds_for_point(
            &row,
            &fmt,
            SelectionPoint {
                row_idx: 0,
                unit: UnitId::Token(0),
                byte_offset: 4,
            },
            false,
        );
        assert_eq!(
            format_selected_text(
                &[Arc::clone(&row)],
                &fmt,
                SelectionRange { start: ws, end: we }
            ),
            "привет"
        );

        // Double-click any chunk of long URL -> selects entire URL across chunks, no trailing space
        let (us, ue) = word_bounds_for_point(
            &row,
            &fmt,
            SelectionPoint {
                row_idx: 0,
                unit: UnitId::Token(2),
                byte_offset: 3,
            },
            false,
        );
        assert_eq!(
            format_selected_text(
                &[Arc::clone(&row)],
                &fmt,
                SelectionRange { start: us, end: ue }
            ),
            "https://example.com/very/long/path/segment/exceeding/28/graphemes"
        );

        // Verify `anchor..anchor_end` is preserved when dragging backward OR forward!
        let mut st = ChatSelectionState {
            anchor: Some(us),
            anchor_end: Some(ue),
            focus: Some(ue),
            mode: SelectionMode::Word,
            ..ChatSelectionState::default()
        };
        // Drag backward to "привет" -> still includes the whole anchored URL!
        st.focus = Some(ws);
        let back_range = st.active_range().expect("backward range");
        assert_eq!(back_range.start, ws);
        assert_eq!(back_range.end, ue);
        assert_eq!(
            format_selected_text(&[Arc::clone(&row)], &fmt, back_range),
            "привет, https://example.com/very/long/path/segment/exceeding/28/graphemes"
        );

        // Drag forward to "мир" -> still starts at anchor `us`!
        let last_tok = (row.tokens.len() - 1) as u32;
        let mir_end = SelectionPoint {
            row_idx: 0,
            unit: UnitId::Token(last_tok),
            byte_offset: "мир".len(),
        };
        st.focus = Some(mir_end);
        let fwd_range = st.active_range().expect("forward range");
        assert_eq!(fwd_range.start, us);
        assert_eq!(fwd_range.end, mir_end);
        assert_eq!(
            format_selected_text(&[row], &fmt, fwd_range),
            "https://example.com/very/long/path/segment/exceeding/28/graphemes мир"
        );
    }

    #[test]
    fn formats_donation_card_row_selection_for_copy() {
        use crate::integrations::{DonationChatEntry, DonationProvider};

        let mut base = (*make_row(
            9,
            "test",
            "Donated 111 RUB · qwe",
            MessageKind::System,
            Vec::new(),
        ))
        .clone();
        base.donation = Some(DonationChatEntry {
            provider: DonationProvider::DonationAlerts,
            id: "9001".to_string(),
            username: "test".to_string(),
            amount: "111".to_string(),
            currency: "RUB".to_string(),
            message: "qwe".to_string(),
            timestamp_ms: 1_700_000_000_000,
        });
        let row = Arc::new(base);
        let aliases = HashMap::new();
        let fmt = SelectionRowFormat {
            compact: false,
            show_ts: true,
            ts_fmt: TimestampFormat::HhMm24,
            username_mode: UsernameDisplayMode::Localized,
            lang: Language::Ru,
            user_aliases: &aliases,
        };
        let range = SelectionRange {
            start: SelectionPoint {
                row_idx: 0,
                unit: UnitId::DonationAuthor,
                byte_offset: 0,
            },
            end: SelectionPoint {
                row_idx: 0,
                unit: UnitId::DonationMessage,
                byte_offset: 3,
            },
        };
        assert_eq!(
            format_selected_text(&[row], &fmt, range),
            "test donated 111 RUB\nqwe"
        );
    }
}
