//! Dragging a value from one widget and dropping it on another in the same window.

use std::any::Any;

use super::{Response, Ui};
use crate::context::Context;
use crate::drag_out::{DragEnd, DragOut};
use crate::id::Id;
use crate::input::{Key, TOUCH_SLOP};
use crate::layout::Place;

/// How far the mouse moves while held before a press becomes a drag, in logical pixels.
const MOUSE_SLOP: f32 = 4.0;
/// Where the preview sits from the pointer, in logical pixels.
const PREVIEW_OFFSET: (f32, f32) = (12.0, 12.0);

/// A press on a drag source that becomes a drag once the pointer moves far enough.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingDrag {
    pub(crate) source: Id,
    pub(crate) origin: (f32, f32),
}

/// A drag in progress, carrying the value of its source.
pub(crate) struct ActiveDrag {
    pub(crate) source: Id,
    /// The source's rect when the drag started: the scroll area it is in still scrolls once the
    /// pointer has left it, as when an item is carried past the end of its list.
    pub(crate) origin: cpui_render::Rect,
    pub(crate) payload: Box<dyn Any>,
    /// Released this frame; targets have this frame to take the payload.
    pub(crate) dropped: bool,
    /// The pointer is outside the window.
    pub(crate) outside: bool,
    /// Near the edge of a scroll area, which it scrolls every frame.
    pub(crate) scrolls: bool,
}

/// A widget that takes dragged values of type `T`, returned by [`Ui::drop_target`].
///
/// # Examples
///
/// ```
/// # #[derive(Clone, Copy)]
/// # struct Tab(usize);
/// # cpui::doctest::show(move |ui| {
/// let slot = ui.button("Drop here").outline().response();
/// let mut target = ui.drop_target::<Tab>(&slot);
/// if target.hovered() {
///     // Highlight the drop zone.
/// }
/// if let Some(Tab(_index)) = target.drop() {
///     // Move the tab here.
/// }
/// # });
/// ```
pub struct DropTarget<'u, T: 'static> {
    ctx: &'u mut Context,
    hovered: bool,
    relative: Option<(f32, f32)>,
    _marker: std::marker::PhantomData<T>,
}

impl<T: 'static> DropTarget<'_, T> {
    /// Whether a drag carrying a `T` is over the target, such as to highlight it.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Card(u32);
    /// # cpui::doctest::show(move |ui| {
    /// let lane = ui.button("Done").outline().response();
    /// let target = ui.drop_target::<Card>(&lane);
    /// if target.hovered() {
    ///     ui.text("Release to move here").muted();
    /// }
    /// # });
    /// ```
    pub fn hovered(&self) -> bool {
        self.hovered
    }

    /// The dragged value while a drag carrying a `T` is over the target.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Card(&'static str);
    /// # cpui::doctest::show(move |ui| {
    /// let lane = ui.button("Done").outline().response();
    /// let title = ui.drop_target::<Card>(&lane).payload().map(|c| c.0);
    /// if let Some(title) = title {
    ///     ui.text(title);
    /// }
    /// # });
    /// ```
    pub fn payload(&self) -> Option<&T> {
        self.hovered
            .then(|| self.ctx.drag.as_ref()?.payload.downcast_ref::<T>())
            .flatten()
    }

    /// Where the pointer is in the target while a drag carrying a `T` is over it, from 0 to 1
    /// across and down, such as to drop before or after an item, or at an edge of a pane.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Tab(usize);
    /// # cpui::doctest::show(move |ui| {
    /// let pane = ui.canvas(200, 120).paint(|_| {});
    /// let target = ui.drop_target::<Tab>(&pane);
    /// if let Some((rx, _ry)) = target.pointer_relative() {
    ///     let left_half = rx < 0.5;
    ///     let _ = left_half;
    /// }
    /// # });
    /// ```
    pub fn pointer_relative(&self) -> Option<(f32, f32)> {
        self.relative
    }

    /// Takes the value dropped on the target this frame. Once taken, targets declared later,
    /// such as one around this one, get `None`.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Tab(usize);
    /// # cpui::doctest::show(move |ui| {
    /// let slot = ui.button("Tab 2").ghost().response();
    /// if let Some(Tab(_from)) = ui.drop_target::<Tab>(&slot).drop() {
    ///     // Reorder tabs.
    /// }
    /// # });
    /// ```
    pub fn drop(&mut self) -> Option<T> {
        if !self.hovered {
            return None;
        }
        let ready = self.ctx.drag.as_ref().is_some_and(|d| d.dropped && d.payload.is::<T>());
        if !ready {
            return None;
        }
        let drag = self.ctx.drag.take()?;
        self.hovered = false;
        self.relative = None;
        self.ctx.settle = true;
        drag.payload.downcast::<T>().ok().map(|b| *b)
    }
}

impl Context {
    pub(crate) fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Follows the drag at the start of a frame: Escape cancels it, a release drops it, and near
    /// the edge of a scroll area it scrolls.
    pub(crate) fn drag_begin(&mut self, window: (f32, f32)) {
        self.drag_out_over = self.input.drag_ended.is_some();
        let Some(drag) = &mut self.drag else {
            // A touch that turned into scrolling, or a release, ends a press that could drag.
            if self.input.cancel || !self.input.down {
                self.pending_drag = None;
            }
            return;
        };
        let released = self.input.released || !self.input.down;
        // Escape cancels the drag, and not also a popup or dialog around it.
        let escape = self.input.keys.contains(&Key::Escape);
        if escape {
            self.input.keys.retain(|&key| key != Key::Escape);
        }
        // A touch the system cancels ends the drag without a drop.
        if escape || self.input.cancel {
            (self.drag, self.pending_drag, self.settle) = (None, None, true);
            return;
        }
        drag.outside = is_outside(self.input.pointer, window);
        drag.dropped = released;
        if released {
            self.settle = true;
            return;
        }
        let scrolls = self.drag_scroll();
        self.repaint |= scrolls;
        if let Some(drag) = &mut self.drag {
            drag.scrolls = scrolls;
        }
    }

    pub(crate) fn drag_end_frame(&mut self) {
        // Its source reads how a drag out ended in the frame it did; a source that is gone by
        // then does not keep the next drag out from starting.
        if std::mem::take(&mut self.drag_out_over) {
            self.drag_out_source = None;
        }
        if self.drag.as_ref().is_some_and(|d| d.dropped) {
            self.drag = None;
        }
        if !self.input.down {
            self.pending_drag = None;
        }
    }
}

fn is_outside(pointer: Option<(f32, f32)>, (w, h): (f32, f32)) -> bool {
    match pointer {
        None => true,
        Some((x, y)) => x < 0.0 || y < 0.0 || x > w || y > h,
    }
}

impl<'a> Ui<'a> {
    /// Makes the widget of `response` a drag source carrying a `T`, and returns whether it is
    /// being dragged.
    ///
    /// A drag starts when the pointer moves a few pixels while pressed on the widget, which then
    /// is not clicked. On a touch screen it starts from a long press, so that a finger still
    /// scrolls from the widget; moving after the long press closes a menu it opened. `payload`
    /// is called once, as the drag starts. The widget must be one the pointer can press, such as
    /// a button or a container built with
    /// [`children_with_response`](crate::Container::children_with_response).
    ///
    /// The value can be dropped on a [`drop_target`](Self::drop_target) in the same window, or
    /// outside it ([`take_dropped_outside`](Self::take_dropped_outside)). Escape cancels the drag.
    /// Files, and on Windows and macOS text, dragged in from other applications arrive in
    /// [`dropped_files`](Self::dropped_files) and [`dropped_text`](Self::dropped_text).
    ///
    /// # Examples
    ///
    /// ```
    /// # #[derive(Clone, Copy)]
    /// # struct DragTab(usize);
    /// # cpui::doctest::show(move |ui| {
    /// let tab = ui.button("main.rs").ghost().response();
    /// let dragging = ui.drag_source(&tab, || DragTab(0));
    /// let _ = dragging;
    /// # });
    /// ```
    pub fn drag_source<T: 'static>(
        &mut self,
        response: &Response,
        payload: impl FnOnce() -> T,
    ) -> bool {
        if self.disabled {
            return false;
        }
        let id = response.id;
        if let Some(drag) = &self.ctx.drag {
            return drag.source == id && !drag.dropped;
        }
        if !self.pressed_far(id) {
            return false;
        }
        let input = &self.ctx.input;
        let outside = is_outside(input.pointer, self.renderer.logical_size());
        let ctx = &mut *self.ctx;
        // The source is not clicked as the drag ends, and a menu opened by a long press closes.
        (ctx.pending_drag, ctx.active, ctx.touched) = (None, None, None);
        ctx.menus.clear();
        ctx.drag = Some(ActiveDrag {
            source: id,
            origin: response.rect(),
            payload: Box::new(payload()),
            dropped: false,
            outside,
            // The next frame checks whether it starts near an edge.
            scrolls: true,
        });
        ctx.settle = true;
        true
    }

    /// Whether a press on the widget `id` has moved far enough to be a drag: a few pixels of a
    /// mouse, or any move after the long press of a finger.
    fn pressed_far(&mut self, id: Id) -> bool {
        let ctx = &mut *self.ctx;
        let input = &ctx.input;
        let pressed =
            (input.pressed && ctx.active == Some(id)) || (input.touch && ctx.secondary == Some(id));
        if pressed && let Some(origin) = input.pointer {
            ctx.pending_drag = Some(PendingDrag { source: id, origin });
        }
        let slop = if input.touch { TOUCH_SLOP } else { MOUSE_SLOP };
        let far = |(x, y): (f32, f32), (ox, oy): (f32, f32)| (x - ox).hypot(y - oy) >= slop;
        ctx.pending_drag.is_some_and(|pending| {
            pending.source == id
                && input.down
                && input.pointer.is_some_and(|at| far(at, pending.origin))
        })
    }

    /// Makes the widget of `response` a source of text or files for other programs, and returns
    /// how a drag from it ended, on the frame after it did.
    ///
    /// A drag starts as it does for [`drag_source`](Self::drag_source), and the system takes it
    /// over until it is released: the user can drop it on another program, or on this window,
    /// where it arrives in [`dropped_text`](Self::dropped_text) or
    /// [`dropped_files`](Self::dropped_files). Programs get a copy, so the app keeps what it
    /// has. `payload` is called once, as the drag starts, and a drag of nothing does not start.
    /// On Windows and macOS only: elsewhere the drag ends as cancelled at once.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{DragEnd, DragOut};
    ///
    /// # cpui::doctest::show(move |ui| {
    /// let link = ui.button("https://example.com").link().response();
    /// if ui.drag_out(&link, || DragOut::text("https://example.com")) == Some(DragEnd::Dropped) {
    ///     // Dropped on another program.
    /// }
    /// # });
    /// ```
    pub fn drag_out(
        &mut self,
        response: &Response,
        payload: impl FnOnce() -> DragOut,
    ) -> Option<DragEnd> {
        if self.disabled {
            return None;
        }
        let id = response.id;
        let ctx = &mut *self.ctx;
        if ctx.drag_out_source == Some(id)
            && let Some(end) = ctx.input.drag_ended.take()
        {
            ctx.drag_out_source = None;
            return Some(end);
        }
        if ctx.drag.is_some() || ctx.drag_out_source.is_some() || !self.pressed_far(id) {
            return None;
        }
        let ctx = &mut *self.ctx;
        // The source is not clicked as the drag ends, and a menu opened by a long press closes.
        (ctx.pending_drag, ctx.active, ctx.touched) = (None, None, None);
        ctx.menus.clear();
        let out = payload();
        if !out.is_empty() {
            (ctx.drag_out, ctx.drag_out_source) = (Some(out), Some(id));
            ctx.settle = true;
        }
        None
    }

    /// Whether a drag is in progress.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.is_dragging() {
    ///     ui.text("Dragging…").muted();
    /// }
    /// # });
    /// ```
    pub fn is_dragging(&self) -> bool {
        self.ctx.drag.as_ref().is_some_and(|d| !d.dropped)
    }

    /// The value being dragged, if it is a `T`.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct DragFile(&'static str);
    /// # cpui::doctest::show(move |ui| {
    /// if let Some(file) = ui.drag_payload::<DragFile>() {
    ///     ui.text(file.0);
    /// }
    /// # });
    /// ```
    pub fn drag_payload<T: 'static>(&self) -> Option<&T> {
        self.ctx
            .drag
            .as_ref()
            .filter(|d| !d.dropped)
            .and_then(|d| d.payload.downcast_ref::<T>())
    }

    /// Whether the pointer of a drag in progress is outside the window, such as to hint that
    /// dropping there opens a window.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.drag_outside_window() {
    ///     // Show a detach-window hint.
    /// }
    /// # });
    /// ```
    pub fn drag_outside_window(&self) -> bool {
        self.ctx.drag.as_ref().is_some_and(|d| !d.dropped && d.outside)
    }

    /// Takes a `T` dropped outside the window this frame, such as a tab to open in a window of
    /// its own with [`Ui::open_window`].
    ///
    /// # Examples
    ///
    /// ```
    /// # struct DragTab(usize);
    /// # cpui::doctest::show(move |ui| {
    /// if let Some(DragTab(_index)) = ui.take_dropped_outside::<DragTab>() {
    ///     // Open a detached window.
    /// }
    /// # });
    /// ```
    pub fn take_dropped_outside<T: 'static>(&mut self) -> Option<T> {
        let ready = self
            .ctx
            .drag
            .as_ref()
            .is_some_and(|d| d.dropped && d.outside && d.payload.is::<T>());
        if !ready {
            return None;
        }
        let drag = self.ctx.drag.take()?;
        self.ctx.settle = true;
        drag.payload.downcast::<T>().ok().map(|b| *b)
    }

    /// Shows `f` in a panel beside the pointer while a drag is in progress inside the window. The
    /// panel looks like a popover's and lets the pointer through to the drop targets under it.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct DragTab(&'static str);
    /// # cpui::doctest::show(move |ui| {
    /// if let Some(tab) = ui.drag_payload::<DragTab>() {
    ///     let title = tab.0;
    ///     ui.drag_preview(|ui| {
    ///         ui.text(title);
    ///     });
    /// }
    /// # });
    /// ```
    pub fn drag_preview(&mut self, f: impl FnOnce(&mut Ui<'a>)) {
        let Some(drag) = &self.ctx.drag else {
            return;
        };
        if drag.dropped || drag.outside {
            return;
        }
        let Some((x, y)) = self.ctx.input.pointer else {
            return;
        };
        // A panel like a popover's, a little see-through to show what is under it.
        let style = self.panel_style(self.ctx.theme.spacing).opacity(0.9);
        let place = Place::At(x + PREVIEW_OFFSET.0, y + PREVIEW_OFFSET.1);
        self.float_layer(place, style, false, f);
    }

    /// Makes the widget of `response` take dragged values of type `T`. The part of it shown
    /// counts, not what a popup covers or a scroll area clips, and a container takes drops on
    /// its children.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct DragTab(usize);
    /// # cpui::doctest::show(move |ui| {
    /// let zone = ui.canvas(200, 100).paint(|_| {});
    /// let mut target = ui.drop_target::<DragTab>(&zone);
    /// if target.hovered() {
    ///     // Draw a docking indicator.
    /// }
    /// if let Some(DragTab(_tab)) = target.drop() {
    ///     // Dock the tab here.
    /// }
    /// # });
    /// ```
    pub fn drop_target<T: 'static>(&mut self, response: &Response) -> DropTarget<'_, T> {
        let mut hovered = false;
        let mut relative = None;
        if !self.disabled
            && self.ctx.drag.as_ref().is_some_and(|d| !d.outside && d.payload.is::<T>())
            && let Some((x, y)) = self.ctx.input.pointer
            && let Some((visible, full)) = self.ctx.pointer_in_widget(response.id, x, y)
            && visible.contains(x, y)
        {
            hovered = true;
            let rx = if full.w > 0.0 {
                ((x - full.x) / full.w).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let ry = if full.h > 0.0 {
                ((y - full.y) / full.h).clamp(0.0, 1.0)
            } else {
                0.0
            };
            relative = Some((rx, ry));
        }
        DropTarget {
            ctx: self.ctx,
            hovered,
            relative,
            _marker: std::marker::PhantomData,
        }
    }
}
