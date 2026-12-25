//! Panels that float over the window, which the user moves and resizes.

use std::fmt::Display;
use std::ops::Range;

use cpui_render::Rect;

use super::resizable::STEP;
use super::scroll::{ScrollSetup, with_body_viewport};
use super::{IconName, Kind, Response, Ui};
use crate::element::Content;
use crate::id::Id;
use crate::input::{CursorIcon, Key, KeySet};
use crate::layout::{FLOAT_GAP, Place};
use crate::style::{Length, Style};
use crate::theme::Theme;

/// How deep the grab area along each edge of a resizable panel reaches inside it.
const EDGE: f32 = 4.0;
/// How long the grab area of each corner is along both edges.
const CORNER: f32 = 12.0;
/// The width of a panel that is given none, at a text scale of 1.
const WIDTH: f32 = 280.0;
/// The size below which the user cannot resize a panel, at a text scale of 1.
const MIN_SIZE: (f32, f32) = (160.0, 96.0);
/// The keys that move a focused title bar, or with Shift resize the panel.
const KEYS: [Key; 4] = [Key::Left, Key::Right, Key::Up, Key::Down];

/// The sides and corners of a panel the user resizes by: where each is, as `-1` for the start of
/// an axis (left, top), `1` for its end and `0` between, and the cursor over it.
const HANDLES: [(&str, (i8, i8), CursorIcon); 8] = [
    ("n", (0, -1), CursorIcon::ResizeVertical),
    ("s", (0, 1), CursorIcon::ResizeVertical),
    ("w", (-1, 0), CursorIcon::ResizeHorizontal),
    ("e", (1, 0), CursorIcon::ResizeHorizontal),
    ("nw", (-1, -1), CursorIcon::ResizeNwse),
    ("se", (1, 1), CursorIcon::ResizeNwse),
    ("ne", (1, -1), CursorIcon::ResizeNesw),
    ("sw", (-1, 1), CursorIcon::ResizeNesw),
];

/// A panel that floats over the window, created by [`Ui::floating_panel`].
///
/// The user moves it by its title bar and, if it is [`resizable`](Self::resizable), resizes it by
/// its edges. The app keeps where it is, and its size, as it keeps the size of a
/// [split](Ui::resizable): it can restore them, and keep them for the next run.
///
/// # Examples
///
/// ```
/// # let mut at = (24.0, 24.0);
/// # cpui::doctest::show(move |ui| {
/// ui.floating_panel(&mut at).title("Layers").children(|ui| {
///     ui.checkbox(&mut true, "Background");
///     ui.checkbox(&mut false, "Guides");
/// });
/// # });
/// ```
#[must_use = "a floating panel is declared by `children`"]
pub struct FloatingPanel<'u, 'a> {
    ui: &'u mut Ui<'a>,
    at: &'u mut (f32, f32),
    title: Option<Range<u32>>,
    width: Option<f32>,
    size: Option<&'u mut (f32, f32)>,
    min_size: Option<(f32, f32)>,
    closable: bool,
}

impl<'a> Ui<'a> {
    /// A panel over the window with its top left corner at `at`, in logical pixels from the
    /// window's, which the user moves by its title bar. The app keeps `at`: the panel writes the
    /// user's moves to it, and is shown where it says.
    ///
    /// It floats above what is declared before it, takes no space, and stays inside the window.
    /// Unlike a [dialog](Ui::dialog), it blocks nothing, and it is there for as long as it is
    /// declared: [`closable`](FloatingPanel::closable) tells when the user asks to close it.
    ///
    /// The title bar takes the focus, showing the focus ring when reached from the keyboard.
    /// Arrow keys move the panel, and with Shift resize a [resizable](FloatingPanel::resizable)
    /// one.
    ///
    /// # Examples
    ///
    /// ```
    /// # let (mut at, mut shown) = ((24.0, 24.0), true);
    /// # cpui::doctest::show(move |ui| {
    /// if shown {
    ///     let panel = ui.floating_panel(&mut at).title("Inspector").closable().w(240);
    ///     let ((), response) = panel.children_with_response(|ui| {
    ///         ui.text("Nothing selected").muted();
    ///     });
    ///     shown = !response.closed();
    /// }
    /// # });
    /// ```
    pub fn floating_panel<'u>(&'u mut self, at: &'u mut (f32, f32)) -> FloatingPanel<'u, 'a> {
        FloatingPanel {
            ui: self,
            at,
            title: None,
            width: None,
            size: None,
            min_size: None,
            closable: false,
        }
    }
}

impl<'u, 'a> FloatingPanel<'u, 'a> {
    /// The title shown in the title bar, which also names the panel for assistive technology.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut at = (24.0, 24.0);
    /// # cpui::doctest::show(move |ui| {
    /// ui.floating_panel(&mut at).title("Palette").children(|ui| {
    ///     ui.text("Colors");
    /// });
    /// # });
    /// ```
    pub fn title(mut self, title: impl Display) -> Self {
        self.title = Some(self.ui.push_text(title));
        self
    }

    /// Adds a close button to the title bar. [`Response::closed`] tells when it is pressed, and
    /// the app stops declaring the panel.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut at = (24.0, 24.0);
    /// # cpui::doctest::show(move |ui| {
    /// let panel = ui.floating_panel(&mut at).title("Help").closable();
    /// let ((), response) = panel.children_with_response(|ui| {
    ///     ui.text("Press F1 for the full help.");
    /// });
    /// if response.closed() {
    ///     // Stop declaring it.
    /// }
    /// # });
    /// ```
    pub fn closable(mut self) -> Self {
        self.closable = true;
        self
    }

    /// The width, 280 by default; the height is that of the content, up to the window's. A
    /// [resizable](Self::resizable) panel has the size the app keeps instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut at = (24.0, 24.0);
    /// # cpui::doctest::show(move |ui| {
    /// ui.floating_panel(&mut at).title("Layers").w(200).children(|ui| {
    ///     ui.text("Background");
    /// });
    /// # });
    /// ```
    pub fn w(mut self, width: impl Length) -> Self {
        self.width = Some(width.px());
        self
    }

    /// Lets the user resize the panel by its edges and corners. The app keeps `size`, the width
    /// and the height, and the panel writes the user's changes to it; the content scrolls where
    /// it does not fit.
    ///
    /// # Examples
    ///
    /// ```
    /// # let (mut at, mut size) = ((24.0, 24.0), (320.0, 200.0));
    /// # cpui::doctest::show(move |ui| {
    /// ui.floating_panel(&mut at).title("Log").resizable(&mut size).children(|ui| {
    ///     ui.text("Nothing logged yet");
    /// });
    /// # });
    /// ```
    pub fn resizable(mut self, size: &'u mut (f32, f32)) -> Self {
        self.size = Some(size);
        self
    }

    /// The smallest width and height the user can resize the panel to, 160 by 96 by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # let (mut at, mut size) = ((24.0, 24.0), (320.0, 200.0));
    /// # cpui::doctest::show(move |ui| {
    /// let panel = ui.floating_panel(&mut at).resizable(&mut size).min_size(240, 120);
    /// panel.children(|ui| {
    ///     ui.text("Notes");
    /// });
    /// # });
    /// ```
    pub fn min_size(mut self, width: impl Length, height: impl Length) -> Self {
        self.min_size = Some((width.px(), height.px()));
        self
    }

    /// Declares the content with `f`, a column that scrolls where it does not fit.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut at = (24.0, 24.0);
    /// # cpui::doctest::show(move |ui| {
    /// let pinned = ui.floating_panel(&mut at).title("Tools").children(|ui| {
    ///     ui.button("Pin").clicked()
    /// });
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        self.children_with_response(f).0
    }

    /// Declares the content with `f` and passes it the clipped viewport of the scrolling body.
    ///
    /// The title bar is outside the viewport. The rectangle is in window logical pixels, as of
    /// the latest layout, or `None` before it is measured. Returns the closure's result and the
    /// panel's [`Response`], like [`Self::children_with_response`].
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut at = (24.0, 24.0);
    /// # cpui::doctest::show(move |ui| {
    /// let (_, panel) = ui.floating_panel(&mut at).title("Log").children_with_viewport(|ui, view| {
    ///     ui.text("Ready");
    ///     let _height = view.map(|view| view.h);
    /// });
    /// let _moving = panel.pressed();
    /// # });
    /// ```
    pub fn children_with_viewport<R>(
        self,
        f: impl FnOnce(&mut Ui<'a>, Option<Rect>) -> R,
    ) -> (R, Response) {
        let owner = self.ui.peek_id(Kind::Overlay);
        self.children_with_response(with_body_viewport(owner, f))
    }

    /// Declares the content with `f`, and returns its result with the panel's [`Response`]:
    /// [`closed`](Response::closed) tells when the close button is pressed, and
    /// [`pressed`](Response::pressed) while a press that began in the panel is held, for bringing
    /// it to the front.
    ///
    /// A panel is in front of those declared before it. To bring the one that is pressed to the
    /// front, declare each under a [key](Ui::key), which keeps what the panel is through a change
    /// of order, and move it last:
    ///
    /// ```
    /// # let mut panels = vec![("Layers", (24.0, 24.0)), ("Inspector", (64.0, 64.0))];
    /// # cpui::doctest::show(move |ui| {
    /// let mut front = None;
    /// for (i, (name, at)) in panels.iter_mut().enumerate() {
    ///     let ((), panel) = ui.key(*name, |ui| {
    ///         let panel = ui.floating_panel(at).title(*name);
    ///         panel.children_with_response(|ui| {
    ///             ui.text("Content");
    ///         })
    ///     });
    ///     if panel.pressed() {
    ///         front = Some(i);
    ///     }
    /// }
    /// if let Some(i) = front {
    ///     let panel = panels.remove(i);
    ///     panels.push(panel);
    /// }
    /// # });
    /// ```
    pub fn children_with_response<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> (R, Response) {
        let FloatingPanel {
            ui,
            at,
            title,
            width,
            size,
            min_size,
            closable,
        } = self;
        let t = ui.ctx.theme;
        let id = ui.peek_id(Kind::Overlay);
        let window = ui.renderer.logical_size();
        let min = min_size.unwrap_or((t.wider(MIN_SIZE.0), t.wider(MIN_SIZE.1)));
        let mut placed = Placed {
            at: *at,
            size: size.as_deref().copied(),
            whole: ui.ctx.full_rect_of(id),
            window,
            min,
        };
        let title_id = id.with("title");
        let (focused, ring) = ui.take_focus(title_id, KeySet::of(&KEYS));
        ui.panel_moved(id, title_id, focused, &mut placed);
        if placed.size.is_some() {
            ui.panel_resized(id, &mut placed);
        }
        // Only what the user did is written: fitting a smaller window is for display.
        *at = placed.at;
        if let (Some(kept), Some(size)) = (size, placed.size) {
            *kept = size;
        }

        let room = |length: f32| (length - 2.0 * FLOAT_GAP).max(0.0);
        // The border takes no room of its own, so the padding keeps the content off it.
        let style = ui.panel_style(1.0).gap(0.0);
        let style = match placed.size {
            Some((w, h)) => style.w(w.min(room(window.0))).h(h.min(room(window.1))),
            None => style.w(width.unwrap_or_else(|| t.wider(WIDTH)).min(room(window.0))),
        };
        let fixed = placed.size.is_some();
        // What the panel has besides its body: the title bar, the separator and the border.
        let chrome = t.control_height + 3.0;
        let widgets = ui.ctx.widgets.len();
        let place = Place::At(placed.at.0, placed.at.1);
        let ((closed, result), panel, node) = ui.float_layer(place, style, true, |ui| {
            let closed = ui.panel_title(title_id, title.clone(), closable, ring, &t);
            ui.separator();
            let body = Style::column().w_fill().p(t.spacing * 2.0).gap(t.spacing);
            let body = match fixed {
                true => body.h_fill(),
                // A panel taller than the window scrolls.
                false => body.max_h((room(window.1) - chrome).max(0.0)),
            };
            let result = ui.scroll_area(body, false, ScrollSetup::default(), f);
            if fixed {
                ui.panel_handles(id);
            }
            (closed, result)
        });
        let mut response = ui.respond(panel);
        response.pressed = ui.ctx.active.is_some_and(|a| ui.within(panel, widgets, Some(a)));
        response.hovered = ui.within(panel, widgets, ui.ctx.hovered());
        response.closed = closed;
        let access = ui.describe(panel, node, accesskit::Role::Dialog);
        if let Some(title) = title {
            access.label = title;
        }
        (result, response)
    }
}

/// Where a panel is and how large, which the user's input this frame may change.
struct Placed {
    at: (f32, f32),
    size: Option<(f32, f32)>,
    /// Where the panel was last frame, if it was there.
    whole: Option<Rect>,
    window: (f32, f32),
    min: (f32, f32),
}

impl Placed {
    /// `at` for a panel `extent` large, where the layout keeps it inside the window.
    fn inside(&self, at: (f32, f32), extent: (f32, f32)) -> (f32, f32) {
        let along =
            |at: f32, extent: f32, window: f32| at.min(window - FLOAT_GAP - extent).max(FLOAT_GAP);
        (
            along(at.0, extent.0, self.window.0),
            along(at.1, extent.1, self.window.1),
        )
    }
}

impl<'a> Ui<'a> {
    /// Moves the panel with a press held on its title bar, or with the arrow keys while `focused`,
    /// which with Shift resize it.
    fn panel_moved(&mut self, id: Id, title_id: Id, focused: bool, placed: &mut Placed) {
        let response = self.respond(title_id);
        let Some(whole) = placed.whole else {
            return;
        };
        let extent = (whole.w, whole.h);
        if let Some((x, y)) = self.ctx.input.pointer {
            // Where on the bar it was taken, so that the panel does not jump to the pointer.
            if self.ctx.input.pressed && self.ctx.hot == Some(title_id) {
                let grab = (x - whole.x, y - whole.y);
                self.local_mut((id, "grab"), || grab, |kept| *kept = grab);
            }
            if response.pressed {
                let grab = self.local((id, "grab"), || (0.0, 0.0));
                placed.at = placed.inside((x - grab.0, y - grab.1), extent);
            }
        }
        if !focused {
            return;
        }
        let shift = self.ctx.input.shift;
        for &key in self.ctx.input.widget_keys() {
            let (dx, dy) = match key {
                Key::Left => (-STEP, 0.0),
                Key::Right => (STEP, 0.0),
                Key::Up => (0.0, -STEP),
                Key::Down => (0.0, STEP),
                _ => continue,
            };
            match placed.size.filter(|_| shift) {
                Some((w, h)) => {
                    let (min, window) = (placed.min, placed.window);
                    let (_, w) = stretch(1, (placed.at.0, w), dx, (min.0, window.0));
                    let (_, h) = stretch(1, (placed.at.1, h), dy, (min.1, window.1));
                    placed.size = Some((w, h));
                }
                None => placed.at = placed.inside((placed.at.0 + dx, placed.at.1 + dy), extent),
            }
        }
    }

    /// Resizes the panel with a press held on one of its edges or corners.
    fn panel_resized(&mut self, id: Id, placed: &mut Placed) {
        for (name, (sx, sy), cursor) in HANDLES {
            let handle = id.with(name);
            let response = self.respond(handle);
            if response.hovered || response.pressed {
                self.ctx.cursor = cursor;
            }
            let (Some((x, y)), Some(whole)) = (self.ctx.input.pointer, placed.whole) else {
                continue;
            };
            if self.ctx.input.pressed && self.ctx.hot == Some(handle) {
                let start = [whole.x, whole.y, whole.w, whole.h, x, y];
                self.local_mut((id, "start"), || start, |kept| *kept = start);
            }
            if !response.pressed {
                continue;
            }
            let [left, top, w, h, from_x, from_y] = self.local((id, "start"), || [0.0; 6]);
            let (dx, dy) = (x - from_x, y - from_y);
            // The edge the pointer takes moves to it, and the one opposite stays where it is.
            let (left, w) = stretch(sx, (left, w), dx, (placed.min.0, placed.window.0));
            let (top, h) = stretch(sy, (top, h), dy, (placed.min.1, placed.window.1));
            placed.at = (left, top);
            placed.size = Some((w, h));
        }
    }

    /// The title bar of a panel: its title, and the close button where it has one. Returns
    /// whether that was pressed.
    fn panel_title(
        &mut self,
        id: Id,
        title: Option<Range<u32>>,
        closable: bool,
        ring: f32,
        t: &Theme,
    ) -> bool {
        let style = Style::row()
            .w_fill()
            .h(t.control_height)
            .pl(t.spacing * 1.5)
            .pr(t.spacing / 2.0)
            .gap(t.spacing)
            .rounded_t(t.radius_lg)
            .focus_ring(t, ring);
        let node = self.open(style, Content::Box);
        self.interactive(id, node);
        if !self.disabled {
            self.ctx.grabbers.push(id);
        }
        match title.clone() {
            Some(title) => {
                self.text_from(title).font_semibold().truncate().w_fill();
            }
            None => self.spacer(),
        }
        let mut closed = false;
        if closable {
            let close = self.ctx.locale().close;
            closed = self.nested(id.with("close"), |ui| {
                let button = ui.button(close).icon(IconName::Close).icon_only();
                button.ghost().small().tooltip(close).clicked()
            });
        }
        self.ctx.tree.close();
        let access = self.describe(id, node, accesskit::Role::TitleBar);
        if let Some(title) = title {
            access.label = title;
        }
        closed
    }

    /// The areas along the edges and at the corners of a panel that resize it, over the content.
    fn panel_handles(&mut self, id: Id) {
        if self.disabled {
            return;
        }
        for (name, (sx, sy), _) in HANDLES {
            let handle = id.with(name);
            // A side lies between the corners, a corner reaches along both edges.
            let mut style = Style::default().absolute();
            style = match sx {
                -1 => style.left(0),
                1 => style.right(0),
                _ => style.left(CORNER).right(CORNER),
            };
            style = match sy {
                -1 => style.top(0),
                1 => style.bottom(0),
                _ => style.top(CORNER).bottom(CORNER),
            };
            let corner = sx != 0 && sy != 0;
            if sx != 0 {
                style = style.w(if corner { CORNER } else { EDGE });
            }
            if sy != 0 {
                style = style.h(if corner { CORNER } else { EDGE });
            }
            let node = self.open(style, Content::Box);
            self.ctx.widgets.push((handle, node));
            self.ctx.tree.close();
        }
    }
}

/// The start and length along one axis of a panel at `from` and `length` once its `side`
/// (`-1` start, `1` end) is moved by `delta`, at least `min` long and inside a window `window`
/// long.
fn stretch(
    side: i8,
    (from, length): (f32, f32),
    delta: f32,
    (min, window): (f32, f32),
) -> (f32, f32) {
    match side {
        1 => (
            from,
            (length + delta).clamp(min, (window - FLOAT_GAP - from).max(min)),
        ),
        -1 => {
            let end = from + length;
            let start = (from + delta).clamp(FLOAT_GAP, (end - min).max(FLOAT_GAP));
            (start, end - start)
        }
        _ => (from, length),
    }
}
