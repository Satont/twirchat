//! Scroll areas and scrollbars, shared by `Ui::scroll`, virtual lists, tables and popups.

use std::time::Duration;

use cpui_render::Rect;

use super::{Kind, Response, Ui};
use crate::context::{Context, ScrollState, across, scroll_px};
use crate::element::Content;
use crate::id::Id;
use crate::layout::{NONE, Pin};
use crate::style::{Align, Direction, Length, Sizing, Style};

/// Reads the viewport from the same scroll scope that declares the panel's children.
pub(super) fn with_body_viewport<'a, R>(
    owner: Id,
    f: impl FnOnce(&mut Ui<'a>, Option<Rect>) -> R,
) -> impl FnOnce(&mut Ui<'a>) -> R {
    move |ui| {
        let viewport = ui.read_scroll_viewport(ui.parent, owner);
        f(ui, viewport)
    }
}

/// Logical pixels, as are those below: the bar's width, and its width under the pointer.
const BAR: f32 = 6.0;
const BAR_WIDE: f32 = 10.0;
const BAR_INSET: f32 = 2.0;
const BAR_MIN: f32 = 24.0;
/// The space a gutter keeps for the bar at its widest.
const GUTTER: f32 = BAR_WIDE + 2.0 * BAR_INSET;
/// How long a scrollbar stays after what showed it stops.
const HIDE_DELAY: Duration = Duration::from_millis(600);

/// When a scroll area shows its scrollbar; see
/// [`Container::scrollbar`](crate::Container::scrollbar).
///
/// A scrollbar shows only while the content overflows, widens under the pointer, and fades a
/// moment after what showed it stops.
///
/// # Examples
///
/// ```
/// # use cpui::Scrollbar;
/// # cpui::doctest::show(move |ui| {
/// ui.scroll().h(120).scrollbar(Scrollbar::Scroll).children(|ui| {
///     for n in 1..=20 {
///         ui.text(format_args!("Line {n}"));
///     }
/// });
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Scrollbar {
    /// While the pointer is over the area, and while it scrolls.
    #[default]
    Hover,
    /// While the area scrolls, and while the pointer is at the bar's edge, where it can be
    /// grabbed.
    Scroll,
    /// Whenever the content overflows.
    Auto,
    /// Never; the area still scrolls by wheel, touch and keyboard.
    Never,
}

/// How far an area is scrolled along its axis, how much of its content shows and how long the
/// content is, in logical pixels; read with [`Ui::scroll_metrics`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let (_, source) = ui.scroll().h(160).children_with_response(|ui| {
///     for n in 1..=50 {
///         ui.text(format_args!("Line {n}"));
///     }
/// });
/// let (_, preview) = ui.scroll().h(160).children_with_response(|ui| {
///     for n in 1..=200 {
///         ui.text(format_args!("Line {n}"));
///     }
/// });
/// // The preview follows the source, as far through its own content.
/// if let (Some(from), Some(to)) = (ui.scroll_metrics(&source), ui.scroll_metrics(&preview)) {
///     ui.set_scroll_offset(&preview, to.max_offset() * from.progress());
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[non_exhaustive]
pub struct ScrollMetrics {
    /// How far it is scrolled from its start.
    pub offset: f32,
    /// How much of the content shows.
    pub viewport: f32,
    /// How long the content is.
    pub extent: f32,
}

impl ScrollMetrics {
    /// How far it can scroll: what of the content does not show, 0 if it all does.
    pub fn max_offset(self) -> f32 {
        (self.extent - self.viewport).max(0.0)
    }

    /// How far through the content it is scrolled, from 0 at the start to 1 at the end; 0 if the
    /// content all shows.
    pub fn progress(self) -> f32 {
        match self.max_offset() {
            max if max > 0.0 => (self.offset / max).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }
}

/// How a scroll area's scrollbars show, whether they keep space of their own, and where the area
/// comes to rest.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ScrollSetup {
    pub(crate) show: Scrollbar,
    pub(crate) gutter: bool,
    /// The edge, or the center, of a child that the area's own comes to rest on.
    pub(crate) snap: Option<Align>,
    /// Whether code that scrolls the area to a row makes it glide there.
    pub(crate) smooth: bool,
}

impl ScrollSetup {
    /// `style` with room for the bars down the right (`down`) and along the bottom (`across`)
    /// when they keep their own space, so that showing them moves nothing.
    pub(crate) fn make_room(self, mut style: Style, down: bool, across: bool) -> Style {
        if self.gutter && self.show != Scrollbar::Never {
            style.padding.right += if down { GUTTER } else { 0.0 };
            style.padding.bottom += if across { GUTTER } else { 0.0 };
        }
        style
    }
}

/// The thumb's offset and length and the track length; `None` if the content fits.
fn thumb_of(state: &ScrollState, corner: bool) -> Option<(f32, f32, f32)> {
    let (view, extent) = (state.viewport, state.extent);
    let side = if state.horizontal {
        state.frame.w
    } else {
        state.frame.h
    };
    // With both bars shown, each stops short of the other at its widest.
    let track = side - 2.0 * BAR_INSET - if corner { BAR_WIDE + BAR_INSET } else { 0.0 };
    if extent <= view || view <= 0.0 || track <= 0.0 {
        return None;
    }
    let len = (track * view / extent).max(BAR_MIN).min(track);
    let top = (track - len) * (state.offset / (extent - view)).clamp(0.0, 1.0);
    Some((top, len, track))
}

impl<'a> Ui<'a> {
    /// Returns whether the scroll area or list of `area` shows the end of its content, or all of
    /// it, as of the last layout: for example to offer a way to the newest messages when the
    /// user has scrolled away from them. An area not laid out yet is at its end.
    ///
    /// `area` is the result of [`List::show`](crate::List::show) or, for a scroll area, of
    /// [`Container::children_with_response`](crate::Container::children_with_response).
    ///
    /// # Examples
    ///
    /// ```
    /// # let messages = vec!["Started", "Waiting for approval"];
    /// # cpui::doctest::show(move |ui| {
    /// let list = ui.list(messages.len()).h(240).stick_to_end().show(|ui, row| {
    ///     ui.text(messages[row]);
    /// });
    /// if !ui.is_scrolled_to_end(&list) && ui.button("Newest").clicked() {
    ///     ui.scroll_to_end(&list);
    /// }
    /// # });
    /// ```
    ///
    /// To load more as the user reaches the end, ask this every frame rather than waiting for an
    /// event: while the end shows and nothing is on its way, start loading. A page too short to
    /// fill the area leaves the end in view, and is followed by another.
    ///
    /// ```
    /// # let mut posts = vec!["First"];
    /// # let mut loading = false;
    /// # cpui::doctest::show(move |ui| {
    /// let feed = ui.list(posts.len()).h(240).show(|ui, row| {
    ///     ui.text(posts[row]);
    /// });
    /// if ui.is_scrolled_to_end(&feed) && !loading {
    ///     loading = true;
    ///     // Fetch the next page; set `loading` to false when it arrives.
    /// }
    /// # });
    /// ```
    pub fn is_scrolled_to_end(&self, area: &Response) -> bool {
        self.ctx.scroll.get(&area.id).is_none_or(ScrollState::at_end)
    }

    /// Scrolls the scroll area or list of `area` to the end of its content, including content
    /// added this frame. Takes effect this frame. An area that sticks to its end follows again
    /// from there.
    ///
    /// `area` is the result of [`List::show`](crate::List::show) or, for a scroll area, of
    /// [`Container::children_with_response`](crate::Container::children_with_response), this or
    /// the previous frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut jump = true;
    /// # cpui::doctest::show(move |ui| {
    /// let (_, log) = ui.scroll().w_fill().h(160).children_with_response(|ui| {
    ///     for n in 1..=50 {
    ///         ui.text(format_args!("Line {n}"));
    ///     }
    /// });
    /// if std::mem::take(&mut jump) {
    ///     ui.scroll_to_end(&log);
    /// }
    /// # });
    /// ```
    pub fn scroll_to_end(&mut self, area: &Response) {
        self.ctx.offset_requests.retain(|&(id, _)| id != area.id);
        // The layout of this pass takes it, and lays out again only if it moves.
        if !self.ctx.end_requests.contains(&area.id) {
            self.ctx.end_requests.push(area.id);
        }
    }

    /// Returns how far the scroll area, list, table or text input of `area` is scrolled from its
    /// start, in logical pixels along its axis (down for an area scrolling
    /// [both ways](crate::Container::both_axes)), as of the last layout; 0 for an area not laid out
    /// yet. Keep it to open the area at the same place the next time with
    /// [`Self::set_scroll_offset`]; for a list, [`Self::top_row`] keeps the place by its row.
    ///
    /// `area` is the result of [`List::show`](crate::List::show), of
    /// [`Container::children_with_response`](crate::Container::children_with_response) for a
    /// scroll area, of a table or of a text input.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let feed = ui.list(500).h(240).show(|ui, row| {
    ///     ui.text(format_args!("Post {}", row + 1));
    /// });
    /// if ui.scroll_offset(&feed) > 0.0 && ui.button("Back to top").clicked() {
    ///     ui.set_scroll_offset(&feed, 0);
    /// }
    /// # });
    /// ```
    pub fn scroll_offset(&self, area: &Response) -> f32 {
        self.offset_of(area.id)
    }

    /// Returns how far a table, a multiline input whose lines are
    /// [not wrapped](crate::Element::no_wrap), or a scroll area that scrolls
    /// [both ways](crate::Container::both_axes), is scrolled from its left, in logical pixels, as
    /// of the last layout; 0 for another area or one not laid out yet. [`Self::scroll_offset`]
    /// gives how far it is scrolled down.
    ///
    /// `area` is the result of
    /// [`Container::children_with_response`](crate::Container::children_with_response) or of a
    /// table.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let (_, sheet) = ui.scroll().both_axes().w_fill().h(160).children_with_response(|ui| {
    ///     for n in 1..=50 {
    ///         ui.text(format_args!("Row {n}")).w(800);
    ///     }
    /// });
    /// let (x, y) = (ui.scroll_offset_x(&sheet), ui.scroll_offset(&sheet));
    /// if (x, y) != (0.0, 0.0) && ui.button("Back to the top left").clicked() {
    ///     ui.set_scroll_offset_x(&sheet, 0);
    ///     ui.set_scroll_offset(&sheet, 0);
    /// }
    /// # });
    /// ```
    pub fn scroll_offset_x(&self, area: &Response) -> f32 {
        self.offset_of(across(area.id))
    }

    /// Returns how far the scroll area, list, table or text input of `area` is scrolled along its
    /// axis (down for an area scrolling [both ways](crate::Container::both_axes)), how much of its
    /// content shows and how long the content is, as of the last layout; `None` before it is
    /// laid out.
    ///
    /// `area` is the result of [`List::show`](crate::List::show), of
    /// [`Container::children_with_response`](crate::Container::children_with_response) for a
    /// scroll area, of a table or of a text input.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let feed = ui.list(500).h(240).show(|ui, row| {
    ///     ui.text(format_args!("Post {}", row + 1));
    /// });
    /// // Near the end: time to load more.
    /// let near_end = ui.scroll_metrics(&feed).is_some_and(|m| m.max_offset() - m.offset < 400.0);
    /// # });
    /// ```
    pub fn scroll_metrics(&self, area: &Response) -> Option<ScrollMetrics> {
        self.metrics_of(area.id)
    }

    /// Returns the scroll area's clipped viewport in window logical pixels, as of the latest layout.
    /// Includes padding inside the clip, but does not account for overlapping widgets. Pass the
    /// response of a scroll container, list, table, or scrollable text input. Returns `None` before
    /// the first layout or for a response that does not identify a scroll area.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let (_, area) = ui.scroll().h(120).children_with_response(|ui| {
    ///     for n in 0..20 {
    ///         ui.text(format_args!("Row {n}"));
    ///     }
    /// });
    /// let _viewport = ui.scroll_viewport(&area);
    /// # });
    /// ```
    pub fn scroll_viewport(&mut self, area: &Response) -> Option<Rect> {
        self.read_scroll_viewport(area.id, area.id)
    }

    fn read_scroll_viewport(&mut self, id: Id, owner: Id) -> Option<Rect> {
        if self.inert {
            return None;
        }
        let state = match self.ctx.scroll.get_mut(&id) {
            Some(state) => state,
            None if self.ctx.scrollers.iter().any(|&(area, _, _)| area == id) => {
                self.ctx.scroll.entry(id).or_default()
            }
            None => return None,
        };
        state.viewport_query = Some(owner);
        state.viewport_for(id, owner)
    }

    /// Returns what [`Self::scroll_metrics`] does across, for a scroll area that scrolls
    /// [both ways](crate::Container::both_axes); `None` for another area.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let (_, sheet) = ui.scroll().both_axes().w_fill().h(160).children_with_response(|ui| {
    ///     for n in 1..=50 {
    ///         ui.text(format_args!("Row {n}")).w(800);
    ///     }
    /// });
    /// let across = ui.scroll_metrics_x(&sheet).map_or(0.0, |m| m.progress());
    /// # });
    /// ```
    pub fn scroll_metrics_x(&self, area: &Response) -> Option<ScrollMetrics> {
        self.metrics_of(across(area.id))
    }

    fn metrics_of(&self, id: Id) -> Option<ScrollMetrics> {
        let state = self.ctx.scroll.get(&id).filter(|s| s.laid_out())?;
        Some(state.metrics())
    }

    fn offset_of(&self, id: Id) -> f32 {
        self.ctx.scroll.get(&id).map_or(0.0, |s| s.metrics().offset)
    }

    /// Scrolls the scroll area, list, table or text input of `area` to `offset` logical pixels
    /// from its start along its axis (down for an area scrolling
    /// [both ways](crate::Container::both_axes)), as far as its content allows. Takes effect this
    /// frame, and stops a fling. An area that sticks to its end follows again once scrolled back
    /// there. Asked every frame, as to keep two areas in step, it lets the window idle while
    /// nothing moves.
    ///
    /// `area` is the result of [`List::show`](crate::List::show), of
    /// [`Container::children_with_response`](crate::Container::children_with_response) for a
    /// scroll area, of a table or of a text input, this or the previous frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut saved = Some(480.0);
    /// # cpui::doctest::show(move |ui| {
    /// let (_, notes) = ui.scroll().w_fill().h(160).children_with_response(|ui| {
    ///     for n in 1..=50 {
    ///         ui.text(format_args!("Note {n}"));
    ///     }
    /// });
    /// // Where the user left off last time.
    /// if let Some(offset) = saved.take() {
    ///     ui.set_scroll_offset(&notes, offset);
    /// }
    /// # });
    /// ```
    pub fn set_scroll_offset(&mut self, area: &Response, offset: impl Length) {
        self.request_offset(area.id, offset.px());
    }

    /// Scrolls a table, or a scroll area that scrolls
    /// [both ways](crate::Container::both_axes), to `offset` logical pixels from its left, as far
    /// as its content allows, as [`Self::set_scroll_offset`] does down. Other areas ignore it.
    ///
    /// `area` is the result of
    /// [`Container::children_with_response`](crate::Container::children_with_response) or of a
    /// table, this or the previous frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut saved = Some((320.0, 480.0));
    /// # cpui::doctest::show(move |ui| {
    /// let (_, sheet) = ui.scroll().both_axes().w_fill().h(160).children_with_response(|ui| {
    ///     for n in 1..=50 {
    ///         ui.text(format_args!("Row {n}")).w(800);
    ///     }
    /// });
    /// // Where the user left off last time.
    /// if let Some((x, y)) = saved.take() {
    ///     ui.set_scroll_offset_x(&sheet, x);
    ///     ui.set_scroll_offset(&sheet, y);
    /// }
    /// # });
    /// ```
    pub fn set_scroll_offset_x(&mut self, area: &Response, offset: impl Length) {
        self.request_offset(across(area.id), offset.px());
    }

    fn request_offset(&mut self, id: Id, offset: f32) {
        let requests = &mut self.ctx.offset_requests;
        requests.retain(|&(other, _)| other != id);
        requests.push((id, offset.max(0.0)));
        self.ctx.end_requests.retain(|&other| other != id);
    }

    /// A scroll area along `style`'s direction, or down and across with `both_axes`, set up as
    /// `setup` says.
    pub(crate) fn scroll_area<R>(
        &mut self,
        style: Style,
        both_axes: bool,
        setup: ScrollSetup,
        f: impl FnOnce(&mut Ui<'a>) -> R,
    ) -> R {
        let id = self.next_id(Kind::Scroll);
        // A row that wraps runs out of room downward.
        let horizontal = !both_axes && style.direction == Direction::Row && !style.wrap;
        let x_id = across(id);
        let corner = both_axes && self.has_corner(id);
        let state = self.scroll_state(id, corner);
        let x_state = both_axes.then(|| self.scroll_state(x_id, corner));
        let style = setup.make_room(style, both_axes || !horizontal, both_axes || horizontal);
        let node = self.open(
            Style {
                clip: true,
                ..style
            },
            Content::Box,
        );
        // Within what the content allows: input and momentum can push the offset past an edge,
        // and the layout clamps it back; drawing it as clamped keeps the content from moving
        // past the edge for the pass that runs before that clamp.
        let scale = self.effective_scale();
        let px = |state: &ScrollState| scroll_px(state.metrics().offset, scale);
        let scroll = match (x_state, horizontal) {
            (Some(x_state), _) => (px(&x_state), px(&state)),
            (None, true) => (px(&state), 0),
            (None, false) => (0, px(&state)),
        };
        let n = &mut self.ctx.tree.nodes[node as usize];
        (n.scroll, n.both_axes) = (scroll, both_axes);
        self.ctx.scrollers.push((id, node, horizontal));
        if both_axes {
            self.ctx.scrollers.push((x_id, node, true));
        }
        if let Some(snap) = setup.snap.filter(|_| !both_axes) {
            self.ctx.snaps.push((id, snap));
        }
        let result = self.nested(id, f);
        self.scrollbar(id, state, corner, setup.show);
        if let Some(x_state) = x_state {
            self.scrollbar(x_id, x_state, corner, setup.show);
        }
        self.ctx.tree.close();
        result
    }

    /// Makes the open `node` one that scrolls content across. It narrows below that content
    /// unless an area around it already scrolls across and nothing between sets a width: that
    /// area then does the scrolling.
    pub(super) fn pan(&mut self, node: u32) {
        let nodes = &self.ctx.tree.nodes;
        let (mut at, mut held) = (node as usize, false);
        while !held && nodes[at].float.is_none() && nodes[at].parent != NONE {
            at = nodes[at].parent as usize;
            held = (self.ctx.scrollers.iter()).any(|&(_, n, across)| across && n as usize == at);
            let style = &nodes[at].style;
            if matches!(style.width, Sizing::Fixed(_)) || style.max_width.is_finite() {
                break;
            }
        }
        let node = &mut self.ctx.tree.nodes[node as usize];
        (node.pans, node.yields) = (true, !held);
    }

    /// Whether the area `id` overflowed both ways, so that its bars meet in a corner.
    pub(super) fn has_corner(&self, id: Id) -> bool {
        let overflows = |id| self.ctx.scroll.get(&id).is_some_and(ScrollState::overflows);
        overflows(id) && overflows(across(id))
    }

    /// Last frame's state of scroll area `id`, first applying a scrollbar drag.
    pub(super) fn scroll_state(&mut self, id: Id, corner: bool) -> ScrollState {
        let thumb = thumb_id(id);
        let ctx = &mut *self.ctx;
        let now = ctx.now();
        let Some(state) = ctx.scroll.get_mut(&id) else {
            return ScrollState::default();
        };
        let (Some((start, len, track)), Some(pointer)) =
            (thumb_of(state, corner), ctx.input.pointer)
        else {
            return *state;
        };
        let (x, y) = state.transform.inverse_point(pointer);
        let at = if state.horizontal {
            x - state.frame.x - BAR_INSET
        } else {
            y - state.frame.y - BAR_INSET
        };
        if ctx.input.pressed && ctx.hot == Some(thumb) {
            state.grab = at - start;
        } else if ctx.active == Some(thumb) && track > len {
            let t = ((at - state.grab) / (track - len)).clamp(0.0, 1.0);
            state.offset = t * (state.extent - state.viewport);
            state.moved_at = Some(now);
            let dragged = *state;
            ctx.stop_scrolling(id);
            return dragged;
        }
        *state
    }

    /// Places the scrollbar of the open area `id` on overflow, shown as `show` says and while
    /// dragged or scrolled, and for [`HIDE_DELAY`] after; wider under the pointer.
    pub(super) fn scrollbar(&mut self, id: Id, state: ScrollState, corner: bool, show: Scrollbar) {
        let Some((start, len, _)) = thumb_of(&state, corner) else {
            return;
        };
        let thumb = thumb_id(id);
        // Read directly rather than through `respond`: like `scroll_state`, a disabled scope
        // still scrolls.
        let ctx = &mut *self.ctx;
        let over_area = ctx.hot_scroll.contains(&Some(id));
        let on_edge = ctx.hot_edge.contains(&Some(id));
        let pressed = ctx.active == Some(thumb);
        // Pressing a scrollbar leaves the focus where it is.
        ctx.focus_claimed |= pressed && ctx.input.pressed;
        let wanted = show != Scrollbar::Never
            && (pressed
                || ctx.scrolls(id)
                || match show {
                    Scrollbar::Hover => over_area,
                    Scrollbar::Scroll => on_edge,
                    _ => true,
                });
        let now = ctx.now();
        let wanted_at = match wanted {
            true => Some(now),
            false => state.wanted_at,
        };
        if let Some(state) = ctx.scroll.get_mut(&id) {
            state.wanted_at = wanted_at;
        }
        // Scrolled by input or its momentum, or wanted, a moment ago.
        let last = wanted_at.max(state.moved_at.filter(|_| show != Scrollbar::Never));
        let lingers = last.is_some_and(|at| now.saturating_duration_since(at) < HIDE_DELAY);
        let shown = wanted || lingers;
        if lingers
            && !wanted
            && let Some(at) = last
        {
            ctx.wake_at(at + HIDE_DELAY);
        }
        let alpha = ctx.animate(thumb, 0, if shown { 1.0 } else { 0.0 });
        if alpha <= 0.0 {
            return;
        }
        let wide = ctx.animate(thumb, 1, if on_edge || pressed { 1.0 } else { 0.0 });
        let width = BAR + (BAR_WIDE - BAR) * wide;
        let color = self.ctx.theme.foreground.alpha((0.3 + 0.2 * wide) * alpha);
        let style = Style::default().bg(color).rounded(width / 2.0);
        let (size, pin) = if state.horizontal {
            let pin = Pin::Bottom {
                left: BAR_INSET + start,
                bottom: BAR_INSET,
            };
            ((len, width), pin)
        } else {
            let pin = Pin::Right {
                right: BAR_INSET,
                top: BAR_INSET + start,
            };
            ((width, len), pin)
        };
        let node = self.ctx.tree.pinned(style, size, pin);
        self.ctx.elements.push(Content::Box);
        self.ctx.widgets.push((thumb, node));
        self.ctx.grabbers.push(thumb);
    }
}

/// The scrollbar thumb of the scroll area `id`.
pub(super) fn thumb_id(id: Id) -> Id {
    id.with("thumb")
}

impl Context {
    /// Whether the pointer is in the strip along the edge of the scroll area `id` where its bar
    /// is, at its widest.
    pub(crate) fn on_scrollbar_edge(&self, id: Id) -> bool {
        let area = self.scroll.get(&id).filter(|state| state.overflows());
        area.zip(self.input.pointer).is_some_and(|(state, pointer)| {
            let (x, y) = state.transform.inverse_point(pointer);
            match state.horizontal {
                true => y >= state.frame.bottom() - GUTTER && x >= state.frame.x,
                // Not over a header above the area.
                false => x >= state.frame.right() - GUTTER && y >= state.frame.y,
            }
        })
    }
}
