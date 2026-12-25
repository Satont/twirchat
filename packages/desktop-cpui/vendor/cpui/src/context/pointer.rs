//! Pointer: hover, clicks, drags, scroll routing and which popup a press falls in.

use std::time::Duration;

use cpui_render::Rect;

use super::{Context, MOMENTUM_HANDOFF, ScrollFlow};
use crate::id::Id;
use crate::layout::NONE;
use crate::motion::MotionEffect;
use crate::platform::Instant;

/// Longest gap within a double click.
const DOUBLE_CLICK_TIME: Duration = Duration::from_millis(500);
/// Largest distance within a double click, in logical pixels.
const DOUBLE_CLICK_DISTANCE: f32 = 4.0;

/// How near the edge of a scroll area a drag scrolls it at least, in logical pixels. A taller
/// area scrolls from further off, up to three times as far.
const SCROLL_EDGE: f32 = 32.0;
/// How fast a drag at the very edge of a scroll area scrolls it, in logical pixels per second.
const SCROLL_SPEED: f32 = 960.0;
/// Wheel and trackpad scrolls this close together make one gesture, which keeps to one area,
/// unless [`Input::scroll_began`](crate::Input::scroll_began) tells a new one began.
const GESTURE: Duration = Duration::from_millis(300);
/// Logical pixels of wheel scroll that zoom by a factor of e, with Command over a pinch target.
const WHEEL_ZOOM: f32 = 200.0;

/// What [`Context::under_pointer`] returns.
type Hovered = (
    Option<Id>,
    Option<Id>,
    Option<Id>,
    [Option<Id>; 2],
    [Option<Id>; 2],
);

impl Context {
    /// Returns whether pointer motion changed the hover, requiring a redraw.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Hello;
    /// # impl cpui::App for Hello {
    /// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
    /// #         ui.button("Hello");
    /// #     }
    /// # }
    /// # fn main() -> Result<(), cpui::Error> {
    /// # let mut target = cpui::Offscreen::new(200.0, 100.0, 1.0)?;
    /// # let mut ctx = cpui::Context::new(cpui::Theme::light());
    /// # let mut app = Hello;
    /// # ctx.frame(&mut target, &mut app);
    /// ctx.input.pointer = Some((10.0, 10.0));
    /// if ctx.hover_changed() {
    ///     ctx.frame(&mut target, &mut app);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn hover_changed(&self) -> bool {
        let hot = (
            self.hot,
            self.hot_decoration,
            self.hot_tooltip,
            self.hot_scroll,
            self.hot_edge,
        );
        self.under_pointer() != hot
    }

    /// Returns whether motion of the pointer asks for a frame: the hover changed, a button is
    /// held, or the pointer is over a [`canvas`](crate::Ui::canvas) or
    /// [`custom_area`](crate::Ui::custom_area) that [tracks it](crate::Element::track_pointer).
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Hello;
    /// # impl cpui::App for Hello {
    /// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
    /// #         ui.button("Hello");
    /// #     }
    /// # }
    /// # fn main() -> Result<(), cpui::Error> {
    /// # let mut target = cpui::Offscreen::new(200.0, 100.0, 1.0)?;
    /// # let mut ctx = cpui::Context::new(cpui::Theme::light());
    /// # let mut app = Hello;
    /// # ctx.frame(&mut target, &mut app);
    /// ctx.input.pointer = Some((10.0, 10.0));
    /// if ctx.pointer_moved() {
    ///     ctx.frame(&mut target, &mut app);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn pointer_moved(&self) -> bool {
        self.hover_changed() || self.input.down || self.input.middle_down || self.pointer_tracked
    }

    /// The widget under the pointer, the decoration in it the pointer is on, the vertical and
    /// horizontal scroll areas it hovers, which a touch does not, and those of them whose
    /// scrollbar's edge it is at. A finger that scrolls is over nothing.
    pub(super) fn under_pointer(&self) -> Hovered {
        if self.touch_scrolling {
            return (None, None, None, [None; 2], [None; 2]);
        }
        // A press holds the pointer past the edge, where its last point still tells a drag where
        // it is: nothing out there is hovered.
        if self.pointer_outside {
            return (None, None, None, [None; 2], [None; 2]);
        }
        let top = |hits| self.topmost(hits).map(|(id, _)| id);
        let scrollers = match self.input.touch {
            true => [None; 2],
            false => [top(&self.scroll_hits), top(&self.scroll_hits_x)],
        };
        let edges = scrollers.map(|area| area.filter(|&id| self.on_scrollbar_edge(id)));
        let (widget, decoration) =
            self.input.pointer.map_or((None, None), |at| self.pointer_hit(at));
        let tooltip = if self.input.touch || self.tooltip_labels.is_empty() {
            None
        } else {
            self.input
                .pointer
                .and_then(|at| self.tooltip_at_pointer(at, decoration.or(widget)))
        };
        (widget, decoration, tooltip, scrollers, edges)
    }

    /// Labels observe hover in layout order, without taking part in press or touch routing.
    fn tooltip_at_pointer(&self, (x, y): (f32, f32), hit: Option<Id>) -> Option<Id> {
        let &(id, node) = self
            .tooltip_labels
            .iter()
            .filter(|&&(id, _)| self.rects_of(id).is_some_and(|(rect, _)| rect.contains(x, y)))
            .max_by_key(|&&(_, node)| (self.layers[node as usize], node))?;
        let layer = self.layers[node as usize];
        let above = hit.and_then(|hit| self.widgets.iter().rev().find(|&&(id, _)| id == hit));
        above
            .is_none_or(|&(_, n)| (layer, node) >= (self.layers[n as usize], n))
            .then_some(id)
    }

    /// The press owner and any decoration passing its press through, at a point in the last layout.
    pub(crate) fn pointer_hit(&self, at: (f32, f32)) -> (Option<Id>, Option<Id>) {
        let widget = topmost_at(&self.hits, at).map(|(id, _)| id);
        match widget.and_then(|id| self.pressed_through.get(&id)) {
            Some(&owner) => (Some(owner), widget),
            None => (widget, None),
        }
    }

    /// Finds the widget that takes the presses on each decoration: the nearest one it is in on
    /// its layer that is not a decoration itself. A decoration in none takes its own.
    pub(super) fn press_through_decorations(&mut self) {
        self.pressed_through.clear();
        if self.decorations.is_empty() {
            return;
        }
        // The widget of each node, if any, but decorations.
        let owners = &mut self.node_widgets;
        owners.clear();
        owners.resize(self.tree.nodes.len(), None);
        for &(id, node) in &self.widgets {
            owners[node as usize] = Some(id);
        }
        for &(_, node) in &self.decorations {
            owners[node as usize] = None;
        }
        for &(id, node) in &self.decorations {
            let layer = self.layers[node as usize];
            let mut at = self.tree.nodes[node as usize].parent;
            while at != NONE && self.layers[at as usize] == layer {
                if let Some(owner) = owners[at as usize] {
                    self.pressed_through.insert(id, owner);
                    break;
                }
                at = self.tree.nodes[at as usize].parent;
            }
        }
    }

    /// Returns whether the hovered widget handles drags, so touch movement should not scroll.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Hello;
    /// # impl cpui::App for Hello {
    /// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
    /// #         ui.button("Hello");
    /// #     }
    /// # }
    /// # fn main() -> Result<(), cpui::Error> {
    /// # let mut target = cpui::Offscreen::new(200.0, 100.0, 1.0)?;
    /// # let mut ctx = cpui::Context::new(cpui::Theme::light());
    /// # let mut app = Hello;
    /// # ctx.frame(&mut target, &mut app);
    /// ctx.input.pointer = Some((10.0, 10.0));
    /// // Finger movement scrolls unless the widget under it handles dragging.
    /// let scroll_by_touch = !ctx.pointer_grabbed();
    /// assert!(scroll_by_touch);
    /// # Ok(())
    /// # }
    /// ```
    pub fn pointer_grabbed(&self) -> bool {
        self.input
            .pointer
            .is_some_and(|at| self.pointer_hit(at).0.is_some_and(|id| self.grabbers.contains(&id)))
    }

    /// Whether the scroll area `id` is being dragged or flinging.
    pub(crate) fn scrolls(&self, id: Id) -> bool {
        self.inertia.iter().any(|i| i.target() == Some(id))
    }

    /// Stops a fling on a press in its scroll area that nothing above covers, and returns whether
    /// it did, so that the press is not a click. A press elsewhere reaches its widget, and the
    /// fling goes on.
    pub(crate) fn catch_fling(&mut self) -> bool {
        let Some((x, y)) = self.input.pointer else {
            return false;
        };
        let top = self.topmost(&self.hits).map(|(_, layer)| layer);
        let mut caught = false;
        for (inertia, hits) in self.inertia.iter_mut().zip([&self.scroll_hits, &self.scroll_hits_x])
        {
            let Some(id) = inertia.flinging() else {
                continue;
            };
            let on = hits.iter().any(|&(area, rect, layer)| {
                area == id && rect.contains(x, y) && top.is_none_or(|top| layer >= top)
            });
            caught |= on && inertia.catch();
        }
        caught
    }

    /// The area a scroll along `axis` (down, across) moves from `hit`, the innermost under the
    /// pointer: the one its gesture started in while the gesture goes on, so that it stops at
    /// that area's edge; else the innermost of `hit` and the areas around it that can still
    /// scroll in `delta`'s direction, so that a new gesture at an edge moves the area around.
    fn gesture_target(&self, axis: usize, hit: Id, delta: f32, now: Instant) -> Id {
        let chain = || std::iter::successors(Some(hit), |id| self.scroll.get(id)?.parent);
        if self.input.touch_scroll {
            if let Some(id) = self.inertia[axis].dragging() {
                return id;
            }
        } else if let Some((id, at)) = self.scroll_gesture[axis]
            && now.saturating_duration_since(at) < GESTURE
            && chain().any(|area| area == id)
        {
            return id;
        }
        let room = |id: &Id| self.scroll.get(id).is_some_and(|s| s.room(delta) > 0.0);
        chain().find(room).unwrap_or(hit)
    }

    /// The axes (down, across) a finger drag moves `targets` along: both of an area scrolling
    /// both ways, else the one the drag started along.
    fn drag_axes(&self, targets: [Option<Id>; 2], (dy, dx): (f32, f32)) -> [bool; 2] {
        let dragging = [0, 1].map(|axis| self.inertia[axis].dragging().is_some());
        if dragging != [false, false] {
            return dragging;
        }
        if let [Some(down), Some(across)] = targets
            && across == super::across(down)
        {
            return [true, true];
        }
        let sideways = targets[1].is_some() && (dx.abs() > dy.abs() || targets[0].is_none());
        [!sideways, sideways]
    }

    /// Finds the widget this frame's pinch zooms: the topmost under its center that asked for
    /// pinches in the last frame, and not covered by a higher layer. Over one, Command with the
    /// wheel pinches instead of scrolling. `top` is the topmost widget under the pointer.
    pub(super) fn route_pinch(&mut self, top: Option<(Id, u16)>) {
        self.pinched = None;
        let input = &self.input;
        let control = input.command || input.wheel_control;
        let wheel = control && !input.touch_scroll && (input.scroll, input.scroll_x) != (0.0, 0.0);
        let Some((x, y)) = input.pinch.map(|p| p.center).or(input.pointer.filter(|_| wheel)) else {
            return;
        };
        let mut best: Option<(Id, u16)> = None;
        for &(id, rect, layer) in &self.hits {
            if self.pinchers.contains(&id)
                && rect.contains(x, y)
                && best.is_none_or(|(_, top)| layer >= top)
            {
                best = Some((id, layer));
            }
        }
        let Some((id, layer)) = best else {
            return;
        };
        if top.is_some_and(|(_, above)| layer < above) {
            return;
        }
        self.pinched = Some(id);
        if wheel && input.pinch.is_none() {
            // A wheel notch zooms by about a fifth.
            let factor = (-(input.scroll + input.scroll_x) / WHEEL_ZOOM).exp();
            self.input.pinch_by(factor, (x, y));
            (self.input.scroll, self.input.scroll_x) = (0.0, 0.0);
        }
    }

    /// Ends a phased trackpad gesture; its momentum is over.
    fn end_scroll_flow(&mut self) {
        self.scroll_flow = ScrollFlow::default();
    }

    /// The area a phased trackpad gesture owns on `axis`, while it is still shown and not covered
    /// by a higher layer than `top`.
    fn scroll_owner(&self, axis: usize, top: Option<(Id, u16)>) -> Option<Id> {
        let id = self.scroll_flow.owner[axis]?;
        let hits = [&self.scroll_hits, &self.scroll_hits_x][axis];
        let &(_, visible, layer) = hits.iter().find(|&&(area, _, _)| area == id)?;
        let reachable = visible.w > 0.0
            && visible.h > 0.0
            && top.is_none_or(|(_, above)| layer >= above)
            && self.scroll.contains_key(&id);
        reachable.then_some(id)
    }

    /// `top` is the topmost widget under the pointer and its layer.
    pub(super) fn route_scroll(&mut self, top: Option<(Id, u16)>, now: Instant) {
        if self.input.scroll_began {
            self.scroll_gesture = [None; 2];
            // A finger touched the trackpad: the next scroll picks its area afresh, even while
            // the last gesture still coasts.
            self.scroll_flow = ScrollFlow {
                active: !self.input.scroll_notches,
                ..ScrollFlow::default()
            };
        } else if self
            .scroll_flow
            .ended
            .is_some_and(|at| now.saturating_duration_since(at) >= MOMENTUM_HANDOFF)
        {
            self.end_scroll_flow();
        }
        if self.input.scroll_ended {
            self.scroll_flow.ended = Some(now);
        }
        let (mut dx, mut dy) = (self.input.scroll_x, self.input.scroll);
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        let touch = self.input.touch_scroll;
        // Discrete wheel steps and backends without phases route each scroll on its own.
        let continuous = !touch && self.scroll_flow.active && !self.input.scroll_notches;
        if continuous {
            // Momentum that starts as the fingers lift goes on in the same area.
            self.scroll_flow.ended = None;
        } else if !touch && self.input.scroll_notches {
            // A wheel's notches are discrete scrolls, not the rest of a trackpad gesture.
            self.end_scroll_flow();
        }
        // Areas covered by a higher layer do not scroll.
        let reachable = |hits| {
            (self.topmost(hits)).filter(|&(_, layer)| top.is_none_or(|(_, above)| layer >= above))
        };
        let hits = [&self.scroll_hits, &self.scroll_hits_x].map(|h| reachable(h).map(|(id, _)| id));
        let input = hits[1].is_some_and(|id| self.editables.contains(&id));
        let swap = if continuous {
            // Keep a horizontal area the vertical wheel scrolled for the whole gesture.
            self.scroll_flow.swapped || (hits[0].is_none() && self.scroll_flow.owner[0].is_none())
        } else {
            hits[0].is_none()
        };
        if !touch && dx == 0.0 && !input && swap {
            // Only a horizontal area: the vertical wheel scrolls it, unless it is a text input,
            // whose text a wheel does not move.
            (dx, dy) = (dy, 0.0);
            if continuous {
                self.scroll_flow.swapped = true;
            }
        }
        let deltas = [dy, dx];
        let targets = if !touch && continuous {
            [0, 1].map(|axis| {
                if deltas[axis] == 0.0 {
                    return None;
                }
                if self.scroll_flow.owner[axis].is_some() {
                    // An area that closed or is covered takes the rest of the gesture with it.
                    return self.scroll_owner(axis, top);
                }
                let id = self.gesture_target(axis, hits[axis]?, deltas[axis], now);
                self.scroll_flow.owner[axis] = Some(id);
                Some(id)
            })
        } else {
            [0, 1].map(|axis| Some(self.gesture_target(axis, hits[axis]?, deltas[axis], now)))
        };
        let moved = if touch {
            self.drag_axes(targets, (dy, dx))
        } else {
            deltas.map(|delta| delta != 0.0)
        };
        // A wheel's notches glide, unless scroll motion is off.
        let glides =
            self.input.scroll_notches && !touch && self.theme.motion_enabled(MotionEffect::Scroll);
        for axis in 0..2 {
            let (Some(id), delta) = (targets[axis], deltas[axis]) else {
                continue;
            };
            if !moved[axis] {
                continue;
            }
            let scale = self.scroll.get(&id).map_or(1.0, |s| s.transform.scale);
            let delta = delta / scale;
            if !touch {
                self.scroll_gesture[axis] = Some((id, now));
            }
            if glides {
                let at = self.input.scroll_at.unwrap_or(now);
                self.inertia[axis].notch(id, delta, at, now, self.dt);
                continue;
            }
            if let Some(state) = self.scroll.get_mut(&id) {
                state.offset += delta;
                state.moved_at = Some(now);
            }
            if touch {
                self.inertia[axis].drag(id, delta, now);
            }
        }
    }

    /// Forgets the pointer as it leaves the window. A press, or the drag it began, holds it past
    /// the edge, where the system keeps sending its moves: its last point stays, so that drag
    /// selection and edge autoscroll go on until the release, and nothing out there is hovered.
    pub(crate) fn pointer_left(&mut self) {
        if self.input.down || self.input.middle_down || self.drag.is_some() || self.moves_window {
            self.pointer_outside = true;
        } else {
            self.input.pointer = None;
        }
    }

    /// Drops a press and what it began: a window that loses focus may never see the release.
    pub(crate) fn cancel_pointer(&mut self) {
        self.input.down = false;
        self.input.pressed = false;
        self.input.released = false;
        self.input.middle_down = false;
        self.input.middle_pressed = false;
        self.input.middle_released = false;
        self.active = None;
        self.middle_active = None;
        self.moves_window = false;
        self.drag_window = false;
        // A drag out to another program goes on: the focus went with it.
        if self.drag_out.is_none() {
            self.drag = None;
            self.pending_drag = None;
        }
    }

    /// Releasing on the pressed widget clicks it.
    pub(super) fn release(&mut self) {
        self.clicked = self.active.filter(|&a| self.hot == Some(a));
        self.released = self.active.take().or(self.released);
    }

    /// The widget the mouse pointer hovers. A touch does not hover.
    pub(crate) fn hovered(&self) -> Option<Id> {
        self.hot.filter(|_| !self.input.touch)
    }

    /// The decoration the mouse pointer is on in the hovered widget.
    pub(crate) fn hovered_decoration(&self) -> Option<Id> {
        self.hot_decoration.filter(|_| !self.input.touch)
    }

    /// Extends the click count if within [`DOUBLE_CLICK_TIME`] and [`DOUBLE_CLICK_DISTANCE`].
    pub(super) fn count_click(&mut self, now: Instant) {
        let at = self.input.pointer.unwrap_or_default();
        let near = self.last_press.is_some_and(|(t, p)| {
            now.saturating_duration_since(t) <= DOUBLE_CLICK_TIME
                && (at.0 - p.0).abs() <= DOUBLE_CLICK_DISTANCE
                && (at.1 - p.1).abs() <= DOUBLE_CLICK_DISTANCE
        });
        self.clicks = if near { self.clicks + 1 } else { 1 };
        self.last_press = Some((now, at));
    }

    /// Whether the pointer is further from where the primary button was pressed than a click
    /// moves.
    pub(crate) fn moved_from_press(&self) -> bool {
        let (Some((x, y)), Some((_, (px, py)))) = (self.input.pointer, self.last_press) else {
            return false;
        };
        (x - px).abs() > DOUBLE_CLICK_DISTANCE || (y - py).abs() > DOUBLE_CLICK_DISTANCE
    }

    /// Held and moved from the press position.
    pub(crate) fn dragged(&self) -> bool {
        let pressed_at = self.last_press.map(|(_, at)| at);
        self.input.down && self.input.pointer != pressed_at
    }

    /// Moves the window with the press that is held, once the pointer is further from where the
    /// press began than a click moves: until then the press is still a click, and from then it
    /// ends in none.
    pub(crate) fn move_window_with_press(&mut self) {
        self.moves_window = true;
        self.start_window_drag();
    }

    pub(super) fn start_window_drag(&mut self) {
        // Asked of one press, it ends with that press.
        self.moves_window &= self.input.down && !self.input.cancel;
        if self.moves_window && self.moved_from_press() {
            (self.moves_window, self.drag_window, self.active) = (false, true, None);
        }
    }

    /// Higher layers win, then later declarations.
    pub(super) fn topmost(&self, hits: &[(Id, Rect, u16)]) -> Option<(Id, u16)> {
        topmost_at(hits, self.input.pointer?)
    }

    /// Returns whether a widget in a [title bar](crate::Container::drag_window), such as its close
    /// button, is at `(x, y)` by the last layout. A host that resizes a window without decorations
    /// by its edges leaves the pointer to the interface there, so that the button is pressed in
    /// all of itself, its corner too.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Bar;
    /// # impl cpui::App for Bar {
    /// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
    /// #         ui.row().w_fill().drag_window().children(|ui| {
    /// #             ui.button("Close");
    /// #         });
    /// #     }
    /// # }
    /// # fn main() -> Result<(), cpui::Error> {
    /// # let mut target = cpui::Offscreen::new(200.0, 100.0, 1.0)?;
    /// # let mut ctx = cpui::Context::new(cpui::Theme::light());
    /// # let mut app = Bar;
    /// # ctx.frame(&mut target, &mut app);
    /// let (x, y) = (2.0, 2.0);
    /// if (x < 5.0 || y < 5.0) && !ctx.title_bar_widget_at(x, y) {
    ///     // Resize the window by its top left corner.
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn title_bar_widget_at(&self, x: f32, y: f32) -> bool {
        let widget = topmost_at(&self.hits, (x, y)).map(|(id, _)| id);
        let widget = widget.map(|id| self.pressed_through.get(&id).copied().unwrap_or(id));
        widget.is_some_and(|id| self.title_bar_widgets.contains(&id))
    }

    /// Returns where the widget marked as the window's
    /// [maximize button](crate::Element::maximize_button) is shown, by the last layout, in logical
    /// pixels. A host on Windows answers hit testing there as over the system's maximize button,
    /// for Snap Layouts.
    ///
    /// # Examples
    ///
    /// ```
    /// # struct Bar;
    /// # impl cpui::App for Bar {
    /// #     fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
    /// #         ui.button("Maximize").maximize_button();
    /// #     }
    /// # }
    /// # fn main() -> Result<(), cpui::Error> {
    /// # let mut target = cpui::Offscreen::new(200.0, 100.0, 1.0)?;
    /// # let mut ctx = cpui::Context::new(cpui::Theme::light());
    /// # let mut app = Bar;
    /// ctx.frame(&mut target, &mut app);
    /// if let Some(button) = ctx.maximize_button() {
    ///     // Answer `HTMAXBUTTON` over `button`.
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn maximize_button(&self) -> Option<Rect> {
        let id = self.maximize_button?;
        self.rects.get(&id).map(|&(visible, _)| visible)
    }

    /// Returns whether the pointer is in `panel` or a popup opened from it, by the last layout.
    pub(crate) fn pointer_inside(&self, panel: Id) -> bool {
        let Some((_, mut layer)) = self.topmost(&self.hits) else {
            return false;
        };
        let Some(own) = (self.hits.iter()).find(|h| h.0 == panel).map(|h| h.2) else {
            return false;
        };
        loop {
            if layer == own {
                return true;
            }
            if layer < own {
                return false;
            }
            layer = self.layer_parents[usize::from(layer)];
        }
    }

    /// Returns `(visible, full)` rects of `id` if `(x, y)` lies inside it without being occluded
    /// by a higher overlay layer.
    pub(crate) fn pointer_in_widget(&self, id: Id, x: f32, y: f32) -> Option<(Rect, Rect)> {
        let (visible, full) = self.rects_of(id)?;
        if !visible.contains(x, y) {
            return None;
        }
        let own = self.hits.iter().find(|h| h.0 == id).map(|h| h.2)?;
        if let Some((_, top)) = self.topmost(&self.hits)
            && top > own
        {
            return None;
        }
        Some((visible, full))
    }

    /// Scrolls the area under the pointer toward an edge it is near, faster nearer the edge, and
    /// the area the dragged widget came from once the pointer has left it, as when an item is
    /// carried past the end of its list. Returns whether it can go on scrolling, so that frames
    /// keep coming.
    pub(crate) fn drag_scroll(&mut self) -> bool {
        let Some((x, y)) = self.input.pointer else {
            return false;
        };
        // Areas covered by a higher layer, such as an open menu, do not scroll.
        let top = self.topmost(&self.hits).map(|(_, layer)| layer);
        let origin = self.drag.as_ref().map(|drag| drag.origin);
        let mut more = false;
        for horizontal in [false, true] {
            let hits = if horizontal {
                &self.scroll_hits_x
            } else {
                &self.scroll_hits
            };
            let Some((id, area, layer)) = aim(hits, (x, y), horizontal, origin) else {
                continue;
            };
            if top.is_some_and(|top| layer < top) {
                continue;
            }
            let (at, start, len) = match horizontal {
                true => (x, area.x, area.w),
                false => (y, area.y, area.h),
            };
            let band = edge(len);
            let toward = if at < start + band {
                ((at - start) / band - 1.0).max(-1.0)
            } else if at > start + len - band {
                (1.0 - (start + len - at) / band).min(1.0)
            } else {
                continue;
            };
            let Some(state) = self.scroll.get_mut(&id) else {
                continue;
            };
            let end = state.metrics().max_offset();
            let scale = state.transform.scale;
            state.offset = (state.offset + toward * SCROLL_SPEED * self.dt / scale).clamp(0.0, end);
            more |= if toward < 0.0 {
                state.offset > 0.0
            } else {
                state.offset < end
            };
        }
        more
    }
}

/// How near an edge of a scroll area `len` long a drag scrolls it: a sixth of it, within
/// [`SCROLL_EDGE`] and three times it, and never more than a quarter of a short area.
fn edge(len: f32) -> f32 {
    (len / 6.0).clamp(SCROLL_EDGE, SCROLL_EDGE * 3.0).min(len / 4.0)
}

/// The area one axis of a drag scrolls: the one the pointer is in, and when it is in none, the
/// nearest one the dragged widget started in, so that carrying an item past the end of its list
/// keeps the list moving.
fn aim(
    hits: &[(Id, Rect, u16)],
    at: (f32, f32),
    horizontal: bool,
    origin: Option<Rect>,
) -> Option<(Id, Rect, u16)> {
    let gap = |area: &Rect| {
        let (start, len) = match horizontal {
            true => (area.x, area.w),
            false => (area.y, area.h),
        };
        let at = match horizontal {
            true => at.0,
            false => at.1,
        };
        (start - at).max(at - start - len).max(0.0)
    };
    hits.iter()
        .rev()
        .filter(|(_, area, _)| {
            gap(area) == 0.0
                || origin.is_some_and(|origin| {
                    let shared = area.intersect(origin);
                    shared.w > 0.0 && shared.h > 0.0
                })
        })
        .min_by(|a, b| gap(&a.1).total_cmp(&gap(&b.1)).then(b.2.cmp(&a.2)))
        .map(|&(id, area, layer)| (id, area, layer))
}

/// The hit at `(x, y)`: higher layers win, then later declarations.
fn topmost_at(hits: &[(Id, Rect, u16)], (x, y): (f32, f32)) -> Option<(Id, u16)> {
    let mut best: Option<(Id, u16)> = None;
    for &(id, rect, layer) in hits {
        if rect.contains(x, y) && best.is_none_or(|(_, top)| layer >= top) {
            best = Some((id, layer));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Theme;

    #[test]
    fn a_press_keeps_the_pointer_past_the_edge() {
        let mut ctx = Context::new(Theme::light());
        ctx.input.pointer = Some((120.0, 80.0));
        ctx.input.down = true;
        ctx.pointer_left();
        assert_eq!(
            ctx.input.pointer,
            Some((120.0, 80.0)),
            "a drag goes on past the edge"
        );
        assert!(ctx.pointer_outside, "nothing past the edge is hovered");

        // Its button let go elsewhere, the pointer leaves with nothing to hold it.
        ctx.input.down = false;
        ctx.pointer_left();
        assert_eq!(ctx.input.pointer, None);
    }

    #[test]
    fn a_middle_button_drag_keeps_the_pointer_and_asks_for_frames() {
        let mut ctx = Context::new(Theme::light());
        ctx.input.pointer = Some((120.0, 80.0));
        ctx.begin();
        // The press starts over a widget that does not track the pointer, so nothing but the
        // held button can ask for the frames a pan needs.
        ctx.input.middle_down = true;
        ctx.input.pointer = Some((140.0, 90.0));
        assert!(
            ctx.pointer_moved(),
            "a held middle button asks for a frame on a move"
        );
        ctx.begin();
        assert!(ctx.settle, "moving with the middle button held settles");

        ctx.pointer_left();
        assert_eq!(
            ctx.input.pointer,
            Some((140.0, 90.0)),
            "a middle-button drag goes on past the edge"
        );
        assert!(ctx.pointer_outside, "nothing past the edge is hovered");

        // Its button let go elsewhere, the pointer leaves with nothing to hold it.
        ctx.input.middle_down = false;
        ctx.pointer_left();
        assert_eq!(ctx.input.pointer, None);
    }
}
