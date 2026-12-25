//! Virtual list: only visible rows are built, laid out and drawn.

pub(crate) mod rows;

use std::hash::Hash;
use std::ops::Range;

use rows::{Aim, Places, RowScope};
pub(crate) use rows::{ListRows, RowGoal, RowHeight, RowRequest};

use super::scroll::{ScrollSetup, Scrollbar};
use super::{Kind, Response, Ui};
use crate::context::{ScrollState, across, scroll_px};
use crate::element::Content;
use crate::id::Id;
use crate::motion::MotionEffect;
use crate::style::{Align, Length, Sizing, Style};

/// The least scroll from `offset` that shows a row `height` tall at `top`, or its top if it is
/// taller than `viewport`. The layout clamps it to the end.
pub(super) fn reveal(offset: f32, viewport: f32, top: f32, height: f32) -> f32 {
    offset.max(top + height - viewport).min(top).max(0.0)
}

/// What a virtual list shows.
pub(crate) struct Rows<'k> {
    pub(crate) count: usize,
    pub(crate) height: RowHeight,
    /// Without keys, a row's scope is that of its index.
    pub(crate) key: Option<RowScope<'k>>,
    pub(crate) stick_to_end: bool,
    /// For a list that also scrolls across: the id its positions are kept under, and the width
    /// its rows have at least.
    pub(crate) sideways: Option<(Id, f32)>,
}

/// A virtual list with its rows to build settled and their keys read.
struct Planned {
    id: Id,
    state: ScrollState,
    offset: f32,
    built: Range<usize>,
    /// The space of the rows before and after those built.
    above: f32,
    below: f32,
    /// The height of every row, if they have one.
    fixed: Option<f32>,
    /// Where the built rows' scopes start in `Context::row_scopes`, with keys.
    scopes: Option<usize>,
    /// The least width of rows that also scroll across.
    width: Option<f32>,
}

/// Rows of one height in any scroll area, of which only those near view are built; the others
/// leave their space. Created by [`Ui::begin_culled`].
pub(crate) struct Culled {
    id: Id,
    node: u32,
    window: (f32, f32),
    row_height: f32,
    next: usize,
    skipped: usize,
}

impl<'a> Ui<'a> {
    /// The part of `id`'s height to build rows in: last pass's visible part and a screen's
    /// height on each side, or the window's height before it was laid out. A pass whose visible
    /// part leaves it is rebuilt.
    pub(crate) fn cull_window(&self, id: Id) -> (f32, f32) {
        let margin = self.renderer.logical_size().1 / self.subtree_scale;
        match self.ctx.local_rects_of(id) {
            Some((visible, full)) if visible.h > 0.0 => {
                let top = visible.y - full.y;
                (top - margin, top + visible.h + margin)
            }
            Some(_) => (0.0, 0.0),
            None => (0.0, margin),
        }
    }

    /// Opens a column of rows `row_height` tall, identified by `id`, for [`Ui::culled_row`].
    pub(crate) fn begin_culled(&mut self, id: Id, row_height: f32) -> Culled {
        let window = self.cull_window(id);
        let node = self.open(Style::column().w_fill(), Content::Box);
        Culled {
            id,
            node,
            window,
            row_height,
            next: 0,
            skipped: 0,
        }
    }

    /// Whether to build the next row: it is near view, or `keep`. The space of the rows not
    /// built before it is placed first.
    pub(crate) fn culled_row(&mut self, rows: &mut Culled, keep: bool) -> bool {
        let top = rows.next as f32 * rows.row_height;
        rows.next += 1;
        if keep || (top + rows.row_height > rows.window.0 && top < rows.window.1) {
            self.culled_gap(rows);
            true
        } else {
            rows.skipped += 1;
            false
        }
    }

    /// Gives the item just described its index among all, built or not.
    pub(crate) fn set_position(&mut self, index: usize) {
        if let Some(access) = self.ctx.access.last_mut() {
            access.position_in_set = Some(index);
        }
    }

    /// Gives the container just described the number of its items, built or not.
    pub(crate) fn set_size(&mut self, count: usize) {
        if let Some(access) = self.ctx.access.last_mut() {
            access.size_of_set = Some(count);
        }
    }

    pub(crate) fn end_culled(&mut self, mut rows: Culled) {
        self.culled_gap(&mut rows);
        self.ctx.tree.close();
        let Culled {
            id, node, window, ..
        } = rows;
        self.ctx.culled.push((id, node, window.0, window.1));
    }

    fn culled_gap(&mut self, rows: &mut Culled) {
        let h = std::mem::take(&mut rows.skipped) as f32 * rows.row_height;
        if h > 0.0 {
            self.leaf(Style::default().w_fill().h(h), (0.0, 0.0), Content::Box);
        }
    }

    /// A virtual list of `count` rows, of one height unless
    /// [`estimated_row_height`](List::estimated_row_height) lets each take its own.
    /// [`List::show`] declares the visible rows.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(100_000).row_height(28).fill().show(|ui, row| {
    ///     ui.text(format_args!("Row {}", row + 1));
    /// });
    /// # });
    /// ```
    pub fn list(&mut self, count: usize) -> List<'_, 'a> {
        let height = RowHeight::Fixed(self.ctx.theme.row_height);
        List {
            ui: self,
            count,
            height,
            style: Style::column().w_fill(),
            stick_to_end: false,
            setup: ScrollSetup::default(),
        }
    }

    /// Scrolls the list of `list`, the result of [`List::show`] this or the previous frame, just
    /// enough to show row `row`: to its top if the row is above, to its bottom if below, and to
    /// its top if it is taller than the view.
    ///
    /// Takes effect this frame, and the rows far from the view are still not declared. A row past
    /// the end shows the last row. A row already shown asks for nothing, so calling this every
    /// frame to keep a selected row in view lets the window idle. A list made with
    /// [`scroll_smooth`](List::scroll_smooth) glides there instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut jump = Some(90_000);
    /// # cpui::doctest::show(move |ui| {
    /// let list = ui.list(100_000).row_height(24).h(240).show(|ui, row| {
    ///     ui.text(format_args!("Row {row}"));
    /// });
    /// if let Some(row) = jump.take() {
    ///     ui.scroll_to_row(&list, row);
    /// }
    /// # });
    /// ```
    pub fn scroll_to_row(&mut self, list: &Response, row: usize) {
        if let Some((state, rows)) = self.laid_rows(list.id)
            && let Some((top, height)) = rows.known(row)
            && reveal(state.offset, state.viewport, top, height) == state.offset
        {
            return;
        }
        self.request_row(list.id, row, Aim::Reveal(None));
    }

    /// Returns the row at the top of the list of `list`, the result of [`List::show`], and how
    /// far that row is scrolled up out of view in logical pixels, as of the last layout;
    /// `(0, 0.0)` for an empty list or one not laid out yet.
    ///
    /// Keep the two, or the row's key and the offset, to open the list at the same place the next
    /// time with [`Self::set_top_row`]. Unlike a scroll offset, they hold in a list with
    /// [estimated heights](List::estimated_row_height).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let feed = ui.list(500).estimated_row_height(48).h(240).show(|ui, row| {
    ///     ui.text(format_args!("Post {}", row + 1));
    /// });
    /// let (row, offset) = ui.top_row(&feed);
    /// # });
    /// ```
    pub fn top_row(&self, list: &Response) -> (usize, f32) {
        let Some((state, rows)) = self.laid_rows(list.id) else {
            return (0, 0.0);
        };
        let offset = state.metrics().offset;
        // A hair past the offset, so that rounding does not name the row before.
        let row = rows.row_at(offset + 0.01);
        (row, (offset - rows.span(row).0).max(0.0))
    }

    /// Scrolls the list of `list`, the result of [`List::show`] this or the previous frame, so
    /// that row `row` is at its top with `offset` logical pixels of it above, as far as the
    /// content allows: to open it where the user left off, or to jump to a row.
    ///
    /// Takes effect this frame and stops a fling, or in a list made with
    /// [`scroll_smooth`](List::scroll_smooth) starts a glide. A row past the end is the last, and
    /// an offset past the row is its height. A list that sticks to its end follows again once
    /// scrolled back there. Asked every frame, it lets the window idle while nothing moves.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut saved = Some((120, 8.0));
    /// # cpui::doctest::show(move |ui| {
    /// let feed = ui.list(500).h(240).show(|ui, row| {
    ///     ui.text(format_args!("Post {}", row + 1));
    /// });
    /// // Where the user left off last time.
    /// if let Some((row, offset)) = saved.take() {
    ///     ui.set_top_row(&feed, row, offset);
    /// }
    /// # });
    /// ```
    pub fn set_top_row(&mut self, list: &Response, row: usize, offset: impl Length) {
        let within = offset.px().max(0.0);
        self.ctx.offset_requests.retain(|&(id, _)| id != list.id);
        self.ctx.end_requests.retain(|&id| id != list.id);
        if let Some((state, rows)) = self.laid_rows(list.id)
            && let Some((top, height)) = rows.known(row)
        {
            let to = (top + within.min(height)).min(state.metrics().max_offset());
            if (to - state.offset).abs() < 0.01 {
                self.ctx.row_requests.retain(|r| r.list != list.id);
                return;
            }
        }
        self.request_row(list.id, row, Aim::Top(within));
    }

    /// The scroll state of the list `id` and where its rows are, as last laid out.
    fn laid_rows(&self, id: Id) -> Option<(&ScrollState, Places<'_>)> {
        let state = self.ctx.scroll.get(&id).filter(|state| state.laid_out())?;
        let rows = match self.ctx.lists.get(&id).and_then(|list| list.heights.as_ref()) {
            Some(heights) => Places::Own(heights),
            None if state.row > 0.0 => Places::Even {
                height: state.row,
                count: (state.extent / state.row).round() as usize,
            },
            None => return None,
        };
        Some((state, rows))
    }

    /// Asks for a row; the last request for a list counts.
    fn request_row(&mut self, list: Id, row: usize, aim: Aim) {
        let request = RowRequest { list, row, aim };
        match self.ctx.row_requests.iter_mut().find(|r| r.list == list) {
            // Asked again, it keeps the side it was reached from.
            Some(old)
                if old.row == row && matches!((old.aim, aim), (Aim::Reveal(_), Aim::Reveal(_))) => {
            }
            Some(old) => *old = request,
            None => self.ctx.row_requests.push(request),
        }
        self.ctx.relayout = true;
    }

    /// Takes up the row that the list `id` glides to from a frame before, when nothing asked for
    /// another this frame and nothing but the glide has moved it since. Returns whether it did.
    fn resume_goal(&mut self, id: Id, smooth: bool) -> bool {
        let asked = self.ctx.row_requests.iter().any(|r| r.list == id);
        let Some(at) = self.ctx.row_goals.iter().position(|g| g.list() == id) else {
            return false;
        };
        // The goal is set again while the glide goes on.
        let goal = self.ctx.row_goals.swap_remove(at);
        let offset = self.ctx.scroll.get(&id).map_or(0.0, |state| state.offset);
        let here = offset + self.ctx.glide_left(id).unwrap_or(0.0);
        // Asked again, it is a new goal; moved by the wheel or a press, it is no longer one.
        if asked || !smooth || !self.ctx.same_place(here, goal.aimed) {
            return false;
        }
        self.ctx.row_requests.push(goal.request);
        true
    }

    /// Glides the list of `request` toward offset `to`, and keeps the row as its goal while it
    /// does, for rows measured on the way move it. Returns whether to set the offset at once
    /// instead: when it is there already, or has glided as far as it goes, `resumed` from a frame
    /// before.
    fn glide_to_row(&mut self, request: RowRequest, to: f32, resumed: bool) -> bool {
        let id = request.list;
        let gliding = self.ctx.glide_left(id).is_some();
        let offset = self.ctx.scroll.get(&id).map_or(0.0, |state| state.offset);
        if !gliding && (resumed || self.ctx.same_place(to, offset)) || !self.ctx.glide_to(id, to) {
            return true;
        }
        self.ctx.row_goals.push(RowGoal { request, aimed: to });
        false
    }

    /// Calls `row` for visible rows only. With `hit`, the list takes the pointer below its rows.
    /// Returns the list's id and the start of the row widgets in `widgets`.
    pub(crate) fn virtual_list(
        &mut self,
        rows: Rows<'_>,
        style: Style,
        setup: ScrollSetup,
        hit: bool,
        row: impl FnMut(&mut Ui<'a>, usize),
    ) -> (Id, usize) {
        let plan = self.plan_rows(rows, setup);
        self.build_rows(plan, style, setup, hit, row)
    }

    /// Settles which rows of the next list to build, and reads their keys, so that what `key`
    /// borrows is free again when the rows are declared.
    fn plan_rows(&mut self, rows: Rows<'_>, setup: ScrollSetup) -> Planned {
        let Rows {
            count,
            height,
            key,
            stick_to_end,
            sideways,
        } = rows;
        let id = match sideways {
            Some((id, _)) => id,
            None => self.next_id(Kind::List),
        };
        if let Some(snap) = setup.snap {
            self.ctx.snaps.push((id, snap));
        }
        let fallback = self.renderer.logical_size().1;
        if stick_to_end {
            self.ctx.sticky.push(id);
        }
        let fixed = matches!(height, RowHeight::Fixed(_));
        // The height of every row, or the one expected of a row not measured.
        let (RowHeight::Fixed(each) | RowHeight::Estimated(each)) = height;
        // Dropped if the list no longer needs it.
        let previous = self.ctx.lists.remove(&id);
        let mut kept = (!fixed || key.is_some()).then(|| previous.unwrap_or_default());
        if let Some(list) = &mut kept {
            // At its start, a list stays there and shows what is added before; one that sticks to
            // its end takes that for history and keeps its place.
            let at_start = (self.ctx.scroll.get(&id)).is_none_or(|state| state.offset <= 0.5);
            let follow = key.filter(|_| stick_to_end || !at_start);
            let moved = list.update(count, height, follow.map(|key| (id, key)));
            if let Some(state) = self.ctx.scroll.get_mut(&id) {
                state.shift(moved);
            }
        }
        let even = Places::Even {
            height: each,
            count,
        };
        let places = kept.as_ref().map_or(even, ListRows::places);

        let smooth = setup.smooth && self.ctx.theme.motion_enabled(MotionEffect::Scroll);
        let resumed = self.resume_goal(id, smooth);
        let mut target = None;
        if let Some(at) = self.ctx.row_requests.iter().position(|r| r.list == id) {
            let RowRequest { row, aim, .. } = self.ctx.row_requests[at];
            let index = row.min(count.saturating_sub(1));
            let state = self.ctx.scroll.entry(id).or_default();
            let viewport = if state.viewport > 0.0 {
                state.viewport
            } else {
                fallback
            };
            let (top, tall) = places.span(index);
            let offset = match aim {
                Aim::Reveal(side) => {
                    let from = side.unwrap_or(state.offset);
                    let offset = reveal(from, viewport, top, tall);
                    if offset != from {
                        let side = f32::INFINITY.copysign(from - offset);
                        self.ctx.row_requests[at].aim = Aim::Reveal(Some(side));
                    }
                    offset
                }
                Aim::Top(within) => {
                    let offset = top + within.min(tall);
                    // With the rows from it to the end measured, it stops at the end here, or
                    // each pass would move it past and the layout back.
                    if places.measured_from(index) {
                        offset.min((places.total() - state.viewport).max(0.0))
                    } else {
                        offset
                    }
                }
            };
            let request = self.ctx.row_requests[at];
            // Rows not measured are only estimated, so those lists look again each pass.
            if fixed {
                self.ctx.row_requests.swap_remove(at);
            }
            // A glide goes there instead of jumping, and the row is held only once it is there.
            if !smooth || self.glide_to_row(request, offset, resumed) {
                let state = self.ctx.scroll.entry(id).or_default();
                // A fling or wheel glide would carry it off.
                if offset != state.offset {
                    state.offset = offset;
                    self.ctx.stop_scrolling(id);
                }
                target = (count > 0).then_some(index);
            }
        }
        self.ctx.scroll.entry(id).or_default().row = if fixed { each } else { 0.0 };
        let state = self.scroll_state(id, self.has_corner(id));
        let (offset, viewport) = (state.offset, state.viewport);
        let viewport = if viewport > 0.0 { viewport } else { fallback };
        let (built, above, below) = match places {
            Places::Own(heights) => {
                // What stays put: the row asked for, else the end if there, else the top row.
                let rest = target.unwrap_or_else(|| {
                    if offset > 0.0 && offset >= heights.total() - viewport - 1.0 {
                        count
                    } else {
                        kept.as_ref().map_or(0, |list| list.top)
                    }
                });
                let built = heights.window(offset, viewport, rest);
                let above = heights.offset_of(built.start);
                let below = heights.total() - heights.offset_of(built.end);
                (built, above, below.max(0.0))
            }
            Places::Even { .. } => {
                // Negative values and NaN become 0.
                let first = ((offset / each).floor() as usize).min(count);
                let last = (((offset + viewport) / each).ceil() as usize + 1).min(count);
                (
                    first..last,
                    first as f32 * each,
                    (count - last) as f32 * each,
                )
            }
        };
        let top = places.row_at(offset);
        if let Some(mut list) = kept {
            list.held = match target {
                Some(row) => row,
                None if built.contains(&list.top) && list.places().known(list.top).is_some() => {
                    list.top
                }
                None => top,
            };
            list.top = top;
            list.key = (key.filter(|_| count > 0)).map(|key| key(id, top));
            list.built = built.clone();
            list.seen = self.ctx.frames;
            self.ctx.lists.insert(id, list);
        }
        let scopes = key.map(|key| {
            let first = self.ctx.row_scopes.len();
            for index in built.clone() {
                let scope = key(id, index);
                self.ctx.check_key(scope);
                self.ctx.row_scopes.push(scope);
            }
            first
        });
        Planned {
            id,
            state,
            offset,
            built,
            above,
            below,
            fixed: fixed.then_some(each),
            scopes,
            width: sideways.map(|(_, width)| width),
        }
    }

    fn build_rows(
        &mut self,
        plan: Planned,
        style: Style,
        setup: ScrollSetup,
        hit: bool,
        mut row: impl FnMut(&mut Ui<'a>, usize),
    ) -> (Id, usize) {
        let Planned {
            id,
            state,
            offset,
            built,
            above,
            below,
            fixed,
            scopes,
            width,
        } = plan;
        let corner = self.has_corner(id);
        let x = width.map(|_| self.scroll_state(across(id), corner));
        let node = self.open(
            Style {
                clip: true,
                gap: 0.0,
                ..setup.make_room(style, true, x.is_some_and(|x| x.overflows()))
            },
            Content::Box,
        );
        let scale = self.effective_scale();
        let scroll_x = x.map_or(0, |x| scroll_px(x.offset, scale));
        self.ctx.tree.nodes[node as usize].scroll = (scroll_x, scroll_px(offset, scale));
        self.ctx.scrollers.push((id, node, false));
        if x.is_some() {
            self.pan(node);
            self.ctx.scrollers.push((across(id), node, true));
        }
        if hit {
            self.ctx.widgets.push((id, node));
        }
        let widgets = self.ctx.widgets.len();
        // As wide as the rows, so that there is as far to scroll across with none built.
        let wide = width.map_or(Style::default(), |width| Style::default().w(width));
        self.leaf(wide.h(above), (0.0, 0.0), Content::Box);
        let single_line = std::mem::replace(&mut self.single_line, fixed.is_some());
        let row_style = Style::row().w_fill().min_w(width.unwrap_or(0.0));
        let row_style = fixed.map_or(row_style, |height| row_style.h(height));
        for (n, index) in built.enumerate() {
            self.open(row_style, Content::Box);
            let scope = match scopes {
                Some(first) => self.ctx.row_scopes[first + n],
                None => id.with(index),
            };
            self.nested(scope, |ui| row(ui, index));
            self.ctx.tree.close();
        }
        self.single_line = single_line;
        self.leaf(Style::default().h(below), (0.0, 0.0), Content::Box);
        self.scrollbar(id, state, corner, setup.show);
        if let Some(x) = x {
            self.scrollbar(across(id), x, corner, setup.show);
        }
        self.ctx.tree.close();
        (id, widgets)
    }
}

/// A virtual list being declared; created by [`Ui::list`]. It fills its container's width by
/// default.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.list(1000).row_height(24).h(240).show(|ui, row| {
///     ui.text(format_args!("Line {}", row + 1));
/// });
/// # });
/// ```
#[must_use = "a list is placed by `show`"]
pub struct List<'u, 'a> {
    ui: &'u mut Ui<'a>,
    count: usize,
    height: RowHeight,
    style: Style,
    stick_to_end: bool,
    setup: ScrollSetup,
}

impl<'u, 'a> List<'u, 'a> {
    /// The row height in logical pixels. The default is the theme's row height. Rows hold text,
    /// so the height grows with the window's text size as the theme's heights do. It replaces
    /// [`estimated_row_height`](List::estimated_row_height): the last one set counts.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(100).row_height(20).h(200).show(|ui, row| {
    ///     ui.text(row).text_sm();
    /// });
    /// # });
    /// ```
    pub fn row_height(mut self, height: impl Length) -> Self {
        self.height = RowHeight::Fixed(self.ui.ctx.theme.taller(height.px().max(1.0)));
        self
    }

    /// Lets each row be as tall as its content, with text that wraps, as in a chat or a feed.
    /// `height` is what a row is expected to take: rows are measured as they come into view and
    /// count as that tall before, so the scrollbar adjusts a little as it goes.
    ///
    /// The rows in view stay where they are as the heights above them change. To keep them there
    /// when rows are added or removed above, too, give them a [`row_key`](List::row_key). It
    /// replaces [`row_height`](List::row_height), and grows with the text size as that does.
    ///
    /// Scroll offsets count a row not measured yet at the estimate, so one kept from an earlier
    /// run only comes close to the place it was read at; keep that with
    /// [`Ui::top_row`](crate::Ui::top_row) instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # let messages = ["Hi", "The build finished with two warnings and one skipped test."];
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(messages.len()).estimated_row_height(48).h(240).stick_to_end().show(|ui, row| {
    ///     ui.text(messages[row]);
    /// });
    /// # });
    /// ```
    pub fn estimated_row_height(mut self, height: impl Length) -> Self {
        self.height = RowHeight::Estimated(self.ui.ctx.theme.taller(height.px().max(1.0)));
        self
    }

    /// The width; a plain length is a fixed width.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(100).w(160).h(200).show(|ui, row| {
    ///     ui.text(row);
    /// });
    /// # });
    /// ```
    pub fn w(mut self, width: impl Into<Sizing>) -> Self {
        self.style = self.style.w(width);
        self
    }

    /// The height; a plain length is a fixed height.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(100).h(240).show(|ui, row| {
    ///     ui.text(row);
    /// });
    /// # });
    /// ```
    pub fn h(mut self, height: impl Into<Sizing>) -> Self {
        self.style = self.style.h(height);
        self
    }

    /// Takes the remaining height.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().fill().children(|ui| {
    ///     ui.heading("Log");
    ///     ui.list(500).h_fill().show(|ui, row| {
    ///         ui.text(row);
    ///     });
    /// });
    /// # });
    /// ```
    pub fn h_fill(mut self) -> Self {
        self.style = self.style.h_fill();
        self
    }

    /// Takes the remaining width and height.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(500).fill().show(|ui, row| {
    ///     ui.text(row);
    /// });
    /// # });
    /// ```
    pub fn fill(mut self) -> Self {
        self.style = self.style.fill();
        self
    }

    /// A 1 logical pixel border in the theme's [`border`](crate::Theme::border) color.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(100).h(200).bordered().rounded_md().show(|ui, row| {
    ///     ui.text(row);
    /// });
    /// # });
    /// ```
    pub fn bordered(mut self) -> Self {
        self.style = self.style.border(1, self.ui.ctx.theme.border);
        self
    }

    /// The theme's control [`radius`](crate::Theme::radius).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(100).h(200).bordered().rounded_md().show(|ui, row| {
    ///     ui.text(row);
    /// });
    /// # });
    /// ```
    pub fn rounded_md(mut self) -> Self {
        self.style = self.style.rounded(self.ui.ctx.theme.radius);
        self
    }

    /// Replaces the list's style with `style`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Style;
    /// # cpui::doctest::show(move |ui| {
    /// let t = ui.theme();
    /// let framed = Style::column().w_fill().h(200).border(1, t.border).rounded(t.radius);
    /// ui.list(50).style(framed).show(|ui, row| {
    ///     ui.text(row);
    /// });
    /// # });
    /// ```
    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// Keeps the list at its last row while it is there. Rows added at the end stay in view, as
    /// in a chat or a log, until the user scrolls away, and follow again once they scroll back.
    /// The list starts at its end.
    ///
    /// # Examples
    ///
    /// ```
    /// # let messages = vec!["Started", "Waiting for approval"];
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(messages.len()).h(240).stick_to_end().show(|ui, row| {
    ///     ui.text(messages[row]);
    /// });
    /// # });
    /// ```
    pub fn stick_to_end(mut self) -> Self {
        self.stick_to_end = true;
        self
    }

    /// Sets when the list's scrollbar shows: by default while the pointer is over it and while
    /// it scrolls.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Scrollbar;
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(500).h(240).scrollbar(Scrollbar::Scroll).show(|ui, row| {
    ///     ui.text(format_args!("Row {}", row + 1));
    /// });
    /// # });
    /// ```
    pub fn scrollbar(mut self, show: Scrollbar) -> Self {
        self.setup.show = show;
        self
    }

    /// Keeps a strip of the list for its scrollbar, so that the bar covers no row, and showing
    /// or hiding it moves nothing: for rows with buttons at their far edge.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(50).h(240).scrollbar_gutter().show(|ui, row| {
    ///     ui.row().w_fill().justify_between().children(|ui| {
    ///         ui.text(format_args!("Process {}", row + 1));
    ///         ui.button("Remove").icon(IconName::Close).icon_only().tooltip("Remove");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn scrollbar_gutter(mut self) -> Self {
        self.setup.gutter = true;
        self
    }

    /// Brings the list to rest with a row's start at its start: once the user stops
    /// scrolling it, it glides to the nearest, as a carousel or a paged list does. Scrolling from
    /// code leaves it where it puts it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(500).h(240).snap_start().show(|ui, row| {
    ///     ui.text(format_args!("Row {}", row + 1));
    /// });
    /// # });
    /// ```
    pub fn snap_start(mut self) -> Self {
        self.setup.snap = Some(Align::Start);
        self
    }

    /// Brings the list to rest with a row's center at its center: once the user stops
    /// scrolling it, it glides to the nearest, as a carousel or a paged list does. Scrolling from
    /// code leaves it where it puts it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(500).h(240).snap_center().show(|ui, row| {
    ///     ui.text(format_args!("Row {}", row + 1));
    /// });
    /// # });
    /// ```
    pub fn snap_center(mut self) -> Self {
        self.setup.snap = Some(Align::Center);
        self
    }

    /// Brings the list to rest with a row's end at its end: once the user stops
    /// scrolling it, it glides to the nearest, as a carousel or a paged list does. Scrolling from
    /// code leaves it where it puts it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(500).h(240).snap_end().show(|ui, row| {
    ///     ui.text(format_args!("Row {}", row + 1));
    /// });
    /// # });
    /// ```
    pub fn snap_end(mut self) -> Self {
        self.setup.snap = Some(Align::End);
        self
    }

    /// Makes the list glide to a row that code scrolls it to, with [`Ui::scroll_to_row`] or
    /// [`Ui::set_top_row`], instead of jumping, as `scroll-smooth` does. The wheel, a touch and
    /// the scrollbar still take it at once, and a window whose theme has no motion jumps.
    ///
    /// In a list with [estimated heights](List::estimated_row_height) the glide aims at where the
    /// row is expected, follows it as rows on the way are measured, and ends with the row in
    /// place.
    ///
    /// One list glides at a time, as one wheel does: a list that is scrolled while another glides
    /// jumps.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut jump = Some(90_000);
    /// # cpui::doctest::show(move |ui| {
    /// let list = ui.list(100_000).row_height(24).h(240).scroll_smooth().show(|ui, row| {
    ///     ui.text(format_args!("Row {row}"));
    /// });
    /// if let Some(row) = jump.take() {
    ///     ui.scroll_to_row(&list, row);
    /// }
    /// # });
    /// ```
    pub fn scroll_smooth(mut self) -> Self {
        self.setup.smooth = true;
        self
    }

    /// Places the list and returns its interaction result. `row` is called only for the visible
    /// rows, each keyed by its index; see [`row_key`](List::row_key) for rows that move. At any
    /// scroll position only one screen of rows is built, laid out and drawn.
    ///
    /// As with containers, the pointer over a widget in a row counts as over the list. Pass the
    /// result to [`Ui::context_menu`] for a context menu on the list.
    ///
    /// # Examples
    ///
    /// ```
    /// # let names = ["Alpha", "Beta", "Gamma"];
    /// # cpui::doctest::show(move |ui| {
    /// let list = ui.list(names.len()).h(120).show(|ui, row| {
    ///     ui.text(names[row]);
    /// });
    /// ui.context_menu(&list).children(|ui| {
    ///     ui.menu_item("Copy all");
    /// });
    /// # });
    /// ```
    pub fn show(self, row: impl FnMut(&mut Ui<'a>, usize)) -> Response {
        self.plan(None).show(row)
    }

    /// Names each row by something that stays with it, such as a message's number, for rows that
    /// come and go. When rows are added or removed above the view, as when older messages load,
    /// the rows in view stay where they are, and what a row holds, such as keyboard focus, stays
    /// with that row.
    ///
    /// A list at its start stays there and shows the rows added before it, as a feed with the
    /// newest first does. With [`stick_to_end`](List::stick_to_end), where those are older
    /// messages, it stays on the rows it shows.
    ///
    /// Keys differ between rows. `key` is called here, not later, so [`KeyedList::show`] may
    /// change the data it reads; for the same reason this comes after the list's other settings.
    /// It reads the keys of the rows to build, and of others only to find the top row again after
    /// it moved.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut todos = vec![(17_u64, false), (18, true)];
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(todos.len()).h(240).row_key(|row| todos[row].0).show(|ui, row| {
    ///     ui.checkbox(&mut todos[row].1, "Done");
    /// });
    /// # });
    /// ```
    pub fn row_key<K: Hash>(self, key: impl Fn(usize) -> K) -> KeyedList<'u, 'a> {
        let scope = |list: Id, index| list.with(("key", key(index)));
        self.plan(Some(&scope))
    }

    fn plan(self, key: Option<RowScope<'_>>) -> KeyedList<'u, 'a> {
        let rows = Rows {
            count: self.count,
            height: self.height,
            key,
            stick_to_end: self.stick_to_end,
            sideways: None,
        };
        let plan = self.ui.plan_rows(rows, self.setup);
        KeyedList {
            ui: self.ui,
            plan,
            style: self.style,
            setup: self.setup,
        }
    }
}

/// A virtual list whose rows have keys, ready to place; created by [`List::row_key`].
///
/// # Examples
///
/// ```
/// # let names = ["Alpha", "Beta"];
/// # cpui::doctest::show(move |ui| {
/// let keyed = ui.list(names.len()).h(120).row_key(|row| names[row]);
/// keyed.show(|ui, row| {
///     ui.text(names[row]);
/// });
/// # });
/// ```
#[must_use = "a list is placed by `show`"]
pub struct KeyedList<'u, 'a> {
    ui: &'u mut Ui<'a>,
    plan: Planned,
    style: Style,
    setup: ScrollSetup,
}

impl<'a> KeyedList<'_, 'a> {
    /// Places the list, as [`List::show`] does.
    ///
    /// # Examples
    ///
    /// ```
    /// # let lines = [(1, "Started"), (2, "Done")];
    /// # cpui::doctest::show(move |ui| {
    /// ui.list(lines.len()).h(120).row_key(|row| lines[row].0).show(|ui, row| {
    ///     ui.text(lines[row].1);
    /// });
    /// # });
    /// ```
    pub fn show(self, row: impl FnMut(&mut Ui<'a>, usize)) -> Response {
        let ui = self.ui;
        let live = !ui.disabled;
        let (id, widgets) = ui.build_rows(self.plan, self.style, self.setup, live, row);
        let mut response = ui.respond(id);
        response.hovered = live && ui.within(id, widgets, ui.ctx.hovered());
        response.pressed = live && ui.within(id, widgets, ui.ctx.active.or(ui.ctx.touched));
        response.secondary_clicked = live && ui.within(id, widgets, ui.ctx.secondary);
        response.middle_clicked = live && ui.within(id, widgets, ui.ctx.middle_clicked);
        response
    }
}
