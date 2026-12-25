//! `Ui::canvas`, recorded draw commands, and `Ui::custom_area`, drawn by `App::paint`.

use std::fmt::Display;
use std::ops::Range;

use cpui_render::Rect;

use super::{Element, Kind, Painter, Response, Ui, Widget};
use crate::context::ImeTarget;
use crate::element::Content;
use crate::input::{Input, Key, KeySet};
use crate::style::{Length, Sizing, Style};

impl<'a> Ui<'a> {
    /// A canvas `width` by `height`, drawn with [`Canvas::paint`]. A plain length is a fixed size,
    /// as in `ui.canvas(Sizing::FILL, 40)`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Rect, Sizing};
    /// # let fraction = 0.6;
    /// # cpui::doctest::show(move |ui| {
    /// ui.canvas(Sizing::FILL, 8).paint(|p| {
    ///     let (w, h) = p.size();
    ///     let accent = p.theme().accent;
    ///     p.rounded(Rect::new(0.0, 0.0, w * fraction, h), 4.0, accent);
    /// });
    /// # });
    /// ```
    pub fn canvas(
        &mut self,
        width: impl Into<Sizing>,
        height: impl Into<Sizing>,
    ) -> Canvas<'_, 'a> {
        Canvas {
            ui: self,
            width: width.into(),
            height: height.into(),
            focusable: false,
            keys: KeySet::of(&[]),
            ime: false,
            radius: 0.0,
            passive: false,
            track_pointer: false,
            decoration: false,
            role: None,
            label: None,
            aria_description: None,
            value: None,
            range: None,
        }
    }

    /// An area that [`crate::App::paint`] draws directly with a [`cpui_render::Frame`]. Use it
    /// when an area needs the full drawing API or has a lot of content. `tag` is passed back
    /// when painting to tell the areas apart.
    ///
    /// It is redrawn every frame by default. With a [revision](Element::revision) it is redrawn
    /// only when the revision or its position changes, or something else redraws part of it. Like
    /// a canvas, it can also take keyboard focus, keys and text: an editor that needs the full
    /// drawing API takes its text here.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{App, Color, Frame, Rect, Sizing, Ui};
    ///
    /// struct Chart {
    ///     version: u64,
    /// }
    ///
    /// impl App for Chart {
    ///     fn ui(&mut self, ui: &mut Ui<'_>) {
    ///         ui.custom_area(0, Sizing::FILL, 120).revision(self.version);
    ///     }
    ///
    ///     fn paint(&mut self, _tag: u32, frame: &mut Frame<'_>, rect: Rect) {
    ///         frame.rounded(rect, 6.0, Color::hex(0x2563eb));
    ///     }
    /// }
    /// # cpui::doctest::run(Chart { version: 1 });
    /// ```
    pub fn custom_area(
        &mut self,
        tag: u32,
        width: impl Into<Sizing>,
        height: impl Into<Sizing>,
    ) -> Element<'_, 'a, CustomArea> {
        Element::new(self, CustomArea::new(tag, width.into(), height.into()))
    }
}

/// An area drawn by [`crate::App::paint`]; created by [`Ui::custom_area`].
///
/// # Examples
///
/// ```
/// # use cpui::Sizing;
/// # cpui::doctest::show(move |ui| {
/// ui.custom_area(0, Sizing::FILL, 80).opaque().focusable().aria_label("Map");
/// # });
/// ```
#[derive(Debug)]
pub struct CustomArea {
    tag: u32,
    width: Sizing,
    height: Sizing,
    opaque: bool,
    revision: Option<u64>,
    focusable: bool,
    /// Taken from the rest of the window while it has focus.
    keys: KeySet,
    /// Takes text through the keyboard and the input method while it has focus.
    ime: bool,
    radius: f32,
    passive: bool,
    /// Asks for a frame on every move of the pointer in it; see [`CustomArea::track_pointer`].
    track_pointer: bool,
}

impl CustomArea {
    fn new(tag: u32, width: Sizing, height: Sizing) -> CustomArea {
        CustomArea {
            tag,
            width,
            height,
            opaque: false,
            revision: None,
            focusable: false,
            keys: KeySet::of(&[]),
            ime: false,
            radius: 0.0,
            passive: false,
            track_pointer: false,
        }
    }
}

impl Element<'_, '_, CustomArea> {
    /// Declares that painting fills the whole area opaquely, so the background fill is skipped.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.custom_area(0, 200, 100).opaque();
    /// # });
    /// ```
    pub fn opaque(mut self) -> Self {
        self.spec().opaque = true;
        self
    }

    /// The content revision: the area is redrawn only when it or the area's position changes, or
    /// something else redraws part of it. Without one, it is redrawn every frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # let version = 3_u64;
    /// # cpui::doctest::show(move |ui| {
    /// ui.custom_area(0, 200, 100).revision(version);
    /// # });
    /// ```
    pub fn revision(mut self, revision: u64) -> Self {
        self.spec().revision = Some(revision);
        self
    }

    /// Takes keyboard focus: it is a Tab stop, a press focuses it, and while focused from the
    /// keyboard it shows the theme's focus ring around its box. [`Response::focused`] tells
    /// whether it has focus. Disabled, it takes none.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let map = ui.custom_area(0, 200, 120).focusable().response();
    /// if map.focused() {
    ///     // Pan with the arrow keys.
    /// }
    /// # });
    /// ```
    pub fn focusable(mut self) -> Self {
        self.spec().focusable = true;
        self
    }

    /// Keys the area handles while it has focus, read with [`Ui::key_pressed_on`]; the rest of
    /// the window, through [`Ui::key_pressed`], no longer sees them then. Also makes it
    /// [focusable](Self::focusable).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Key;
    /// # let mut x = 0_i32;
    /// # cpui::doctest::show(move |ui| {
    /// let map = ui.custom_area(0, 200, 120).keys(&[Key::Left, Key::Right]).response();
    /// if ui.key_pressed_on(&map, Key::Right) {
    ///     x += 10;
    /// }
    /// # });
    /// ```
    pub fn keys(mut self, keys: &[Key]) -> Self {
        let area = self.spec();
        area.focusable = true;
        area.keys = area.keys.union(KeySet::of(keys));
        self
    }

    /// Takes text while it has focus: typed, pasted and composed with an input method, read with
    /// [`Ui::ime_on`]. The area draws the text and the composition itself, and tells the input
    /// method where the caret is with [`Ui::set_ime_caret`], so the candidate window opens there.
    ///
    /// Also takes the editing keys of a text input, such as Backspace, Enter and the arrows, read
    /// with [`Ui::key_pressed_on`], and makes it [focusable](Self::focusable). With a
    /// [revision](Self::revision), change it when the text or the composition changes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Rect, Sizing};
    /// # let mut note = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let editor = ui.custom_area(0, Sizing::FILL, 24).ime().response();
    /// if let Some(ime) = ui.ime_on(&editor) {
    ///     note.push_str(ime.text());
    ///     ui.set_ime_caret(&editor, Rect::new(4.0, 2.0, 1.0, 20.0));
    /// }
    /// # });
    /// ```
    pub fn ime(mut self) -> Self {
        let area = self.spec();
        area.ime = true;
        area.focusable = true;
        area.keys = area.keys.union(KeySet::EDITING);
        self
    }

    /// The corner radius of the box, which its focus ring follows.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.custom_area(0, 120, 40).focusable().rounded(6);
    /// # });
    /// ```
    pub fn rounded(mut self, radius: impl Length) -> Self {
        self.spec().radius = radius.px().max(0.0);
        self
    }

    /// Lets the pointer pass through to what is under the area, such as the row or title bar
    /// it is drawn in: presses and hover go there, and the area reports neither. For art drawn
    /// behind or inside clickable content. Keyboard focus is unchanged.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.custom_area(0, cpui::Sizing::FILL, 40).pointer_events_none();
    /// # });
    /// ```
    pub fn pointer_events_none(mut self) -> Self {
        self.spec().passive = true;
        self
    }

    /// Asks for a frame on every move of the pointer over the area, where normally a frame
    /// follows only a change of the hovered widget, a drag or a touch. For anything drawn from
    /// the pointer's position, such as a link that shows the hand cursor, a crosshair, or a
    /// readout under the pointer, read with [`Ui::pointer`] and [`Ui::set_cursor`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{CursorIcon, Sizing};
    /// # cpui::doctest::show(move |ui| {
    /// let area = ui.custom_area(0, Sizing::FILL, 100).track_pointer().response();
    /// if area.hovered() {
    ///     let x = ui.pointer().map_or(0.0, |p| p.0 - area.rect().x);
    ///     let link = (100.0..200.0).contains(&x);
    ///     ui.set_cursor(if link { CursorIcon::Pointer } else { CursorIcon::Text });
    /// }
    /// # });
    /// ```
    pub fn track_pointer(mut self) -> Self {
        self.spec().track_pointer = true;
        self
    }
}

impl Widget for CustomArea {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let id = ui.next_id(Kind::Custom);
        let mut response = ui.respond(id);
        if self.track_pointer && response.hovered {
            ui.ctx.pointer_tracked = true;
        }
        if self.focusable {
            (response.focused, response.ring) = ui.take_focus(id, self.keys);
        }
        let theme = ui.ctx.theme;
        let style = Style::default().w(self.width).h(self.height).rounded(self.radius);
        let style = style.focus_ring(&theme, response.ring);
        let content = Content::Custom {
            key: self.tag,
            revision: self.revision,
        };
        let node = ui.leaf(style, (0.0, 0.0), content);
        ui.widget(id, node, self.passive);
        if self.focusable {
            ui.focus_order(id, node);
        }
        if self.ime && response.focused {
            // Until `Ui::set_ime_caret`, candidates open at the area.
            let size = ui.ctx.local_rect_of(id).map_or((0.0, 0.0), |r| (r.w, r.h));
            let caret = Rect::new(0.0, 0.0, size.0, size.1);
            ui.ctx.ime = Some(ImeTarget { id, node, caret });
        }
        if self.opaque {
            ui.ctx.opaque.push(node);
        }
        response
    }
}

/// A canvas being declared; created by [`Ui::canvas`].
///
/// # Examples
///
/// ```
/// # use cpui::Rect;
/// # cpui::doctest::show(move |ui| {
/// ui.canvas(16, 16).paint(|p| {
///     let accent = p.theme().accent;
///     p.rounded(Rect::new(0.0, 0.0, 16.0, 16.0), 8.0, accent);
/// });
/// # });
/// ```
#[must_use = "a canvas is placed by `paint`"]
pub struct Canvas<'u, 'a> {
    ui: &'u mut Ui<'a>,
    width: Sizing,
    height: Sizing,
    focusable: bool,
    /// Taken from the rest of the window while it has focus.
    keys: KeySet,
    /// Takes text through the keyboard and the input method while it has focus.
    ime: bool,
    radius: f32,
    passive: bool,
    /// Asks for a frame on every move of the pointer in it; see [`Canvas::track_pointer`].
    track_pointer: bool,
    /// Only shows something; see [`Canvas::decoration`].
    decoration: bool,
    /// How it is described to assistive technology; not at all unless one of these is set.
    role: Option<accesskit::Role>,
    label: Option<Range<u32>>,
    aria_description: Option<Range<u32>>,
    value: Option<Range<u32>>,
    range: Option<(f64, f64, f64)>,
}

impl Canvas<'_, '_> {
    /// Takes keyboard focus: it is a Tab stop, a press focuses it, and while focused from the
    /// keyboard it shows the theme's focus ring around its box. [`Response::focused`] tells
    /// whether it has focus. Disabled, it takes none.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Key, Rect};
    /// # let mut level = 3_u32;
    /// # cpui::doctest::show(move |ui| {
    /// let meter = ui.canvas(100, 12).focusable().keys(&[Key::Left, Key::Right]).paint(|p| {
    ///     let accent = p.theme().accent;
    ///     p.rect(Rect::new(0.0, 0.0, level as f32 * 10.0, 12.0), accent);
    /// });
    /// if ui.key_pressed_on(&meter, Key::Right) {
    ///     level = (level + 1).min(10);
    /// }
    /// # });
    /// ```
    pub fn focusable(mut self) -> Self {
        self.focusable = true;
        self
    }

    /// Keys the canvas handles while it has focus, read with [`Ui::key_pressed_on`]; the rest
    /// of the window, through [`Ui::key_pressed`], no longer sees them then. Also makes it
    /// [focusable](Self::focusable).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Key;
    /// # let mut on = false;
    /// # cpui::doctest::show(move |ui| {
    /// let lamp = ui.canvas(16, 16).keys(&[Key::Space, Key::Enter]).paint(|_| {});
    /// if lamp.clicked() || ui.key_pressed_on(&lamp, Key::Space) {
    ///     on = !on;
    /// }
    /// # });
    /// ```
    pub fn keys(mut self, keys: &[Key]) -> Self {
        self.focusable = true;
        self.keys = self.keys.union(KeySet::of(keys));
        self
    }

    /// Takes text while it has focus: typed, pasted and composed with an input method, read with
    /// [`Ui::ime_on`] or, while drawing, [`Painter::ime`]. The canvas draws the text and the
    /// composition itself, and tells the input method where the caret is with
    /// [`Painter::ime_caret`], so the candidate window opens there.
    ///
    /// Also takes the editing keys of a text input, such as Backspace, Enter and the arrows, read
    /// with [`Ui::key_pressed_on`], and makes it [focusable](Self::focusable).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Font, Key, Rect, Sizing};
    /// # let mut note = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let font = Font::ui(14.0);
    /// let editor = ui.canvas(Sizing::FILL, 20).ime().paint(|p| {
    ///     let color = p.theme().foreground;
    ///     let x = p.measure(font, &note);
    ///     p.text(font, (0.0, 0.0), &note, color);
    ///     if let Some(ime) = p.ime() {
    ///         p.text(font, (x, 0.0), ime.preedit(), color);
    ///         p.ime_caret(Rect::new(x, 0.0, 1.0, 20.0));
    ///     }
    /// });
    /// if let Some(ime) = ui.ime_on(&editor) {
    ///     note.push_str(ime.text());
    /// }
    /// if ui.key_pressed_on(&editor, Key::Backspace) {
    ///     note.pop();
    /// }
    /// # });
    /// ```
    pub fn ime(mut self) -> Self {
        self.ime = true;
        self.focusable = true;
        self.keys = self.keys.union(KeySet::EDITING);
        self
    }

    /// What assistive technology is told the canvas is: a slider, a meter, a button. Without
    /// one, a canvas given a name or a value is an image.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Key;
    /// # use cpui::accesskit::Role;
    /// # let stars = 3;
    /// # cpui::doctest::show(move |ui| {
    /// ui.canvas(100, 20)
    ///     .keys(&[Key::Left, Key::Right])
    ///     .aria_role(Role::Slider)
    ///     .aria_label("Rating")
    ///     .aria_range(stars as f64, 0.0, 5.0)
    ///     .paint(|_| {});
    /// # });
    /// ```
    pub fn aria_role(mut self, role: accesskit::Role) -> Self {
        self.role = Some(role);
        self
    }

    /// The name assistive technology reads.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.canvas(120, 40).aria_label("Sales this week").paint(|_| {});
    /// # });
    /// ```
    pub fn aria_label(mut self, text: impl Display) -> Self {
        self.label = Some(self.ui.push_text(text));
        self
    }

    /// Tells assistive technology more than the name does, without drawing anything.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.canvas(120, 40).aria_label("Sales").aria_description("Up since Monday").paint(|_| {});
    /// # });
    /// ```
    pub fn aria_description(mut self, text: impl Display) -> Self {
        self.aria_description = Some(self.ui.push_text(text));
        self
    }

    /// The value assistive technology reads, as text: "3 of 5 stars".
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::accesskit::Role;
    /// # cpui::doctest::show(move |ui| {
    /// ui.canvas(100, 20).aria_role(Role::Slider).aria_value("3 of 5 stars").paint(|_| {});
    /// # });
    /// ```
    pub fn aria_value(mut self, text: impl Display) -> Self {
        self.value = Some(self.ui.push_text(text));
        self
    }

    /// A numeric value between `min` and `max`, for a slider, meter or progress. Assistive
    /// technology steps a slider with the arrow keys, so take those with [`keys`](Self::keys).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::accesskit::Role;
    /// # cpui::doctest::show(move |ui| {
    /// ui.canvas(80, 8).aria_role(Role::Meter).aria_range(0.4, 0.0, 1.0).paint(|_| {});
    /// # });
    /// ```
    pub fn aria_range(mut self, value: f64, min: f64, max: f64) -> Self {
        self.range = Some((value, min, max));
        self
    }

    /// The corner radius of the box, which its focus ring follows.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.canvas(24, 24).focusable().rounded(12).paint(|_| {});
    /// # });
    /// ```
    pub fn rounded(mut self, radius: impl Length) -> Self {
        self.radius = radius.px().max(0.0);
        self
    }

    /// Lets the pointer pass through to what is under the canvas, such as the row it is drawn
    /// in: presses and hover go there, and the canvas reports neither. For glyphs, meters and
    /// art drawn inside or behind clickable content. Keyboard focus is unchanged.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Rect;
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().gap(8).children(|ui| {
    ///     ui.canvas(8, 8).pointer_events_none().paint(|p| {
    ///         p.rounded(Rect::new(0.0, 0.0, 8.0, 8.0), 4.0, p.theme().accent);
    ///     });
    ///     ui.text("Online");
    /// });
    /// # });
    /// ```
    pub fn pointer_events_none(mut self) -> Self {
        self.passive = true;
        self
    }

    /// Asks for a frame on every move of the pointer over the canvas, where normally a frame
    /// follows only a change of the hovered widget, a drag or a touch. For anything drawn from
    /// the pointer's position, such as a crosshair or a readout under the pointer, read with
    /// [`Ui::pointer`] and [`Ui::set_cursor`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::CursorIcon;
    /// # cpui::doctest::show(move |ui| {
    /// let chart = ui.canvas(200, 100).track_pointer().paint(|_| {});
    /// if chart.hovered() {
    ///     let x = ui.pointer().map_or(0.0, |p| p.0);
    ///     ui.set_cursor(CursorIcon::Crosshair);
    ///     ui.text(format_args!("x = {x:.0}"));
    /// }
    /// # });
    /// ```
    pub fn track_pointer(mut self) -> Self {
        self.track_pointer = true;
        self
    }

    /// Only shows something, as an icon does: in a widget that takes presses, such as a card
    /// clicked as a whole, they go to that widget, while it is still hovered for a tooltip.
    pub(super) fn decoration(mut self) -> Self {
        self.decoration = true;
        self
    }

    /// Places the canvas and returns its interaction result. `draw` runs immediately and records
    /// drawing commands with a [`Painter`], which are drawn at the canvas's position after
    /// layout.
    ///
    /// The canvas is not redrawn while the recorded commands match the previous frame's.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Rect;
    /// # cpui::doctest::show(move |ui| {
    /// let dot = ui.canvas(12, 12).paint(|p| {
    ///     let color = if p.response().hovered() {
    ///         p.theme().accent
    ///     } else {
    ///         p.theme().border_strong
    ///     };
    ///     p.rounded(Rect::new(0.0, 0.0, 12.0, 12.0), 6.0, color);
    /// });
    /// if dot.clicked() {
    ///     // Toggle something.
    /// }
    /// # });
    /// ```
    pub fn paint(self, draw: impl FnOnce(&mut Painter<'_>)) -> Response {
        let ui = self.ui;
        let id = ui.next_id(Kind::Canvas);
        let mut response = ui.respond(id);
        if self.track_pointer && response.hovered {
            ui.ctx.pointer_tracked = true;
        }
        if self.focusable {
            (response.focused, response.ring) = ui.take_focus(id, self.keys);
        }
        let size = ui.ctx.local_rect_of(id).map_or((0.0, 0.0), |r| (r.w, r.h));
        let start = ui.ctx.cmds.len() as u32;
        let ctx = &mut *ui.ctx;
        let (cmds, strings, paths, replay_path, theme) = (
            &mut ctx.cmds,
            &mut ctx.strings,
            &mut ctx.paths,
            &mut ctx.replay_path,
            &ctx.theme,
        );
        let ime = self.ime && response.focused;
        let mut painter = Painter {
            cmds,
            strings,
            paths,
            replay_path,
            renderer: ui.renderer,
            theme,
            size,
            response,
            opaque: false,
            ime: ime.then_some(&ctx.input),
            caret: None,
        };
        draw(&mut painter);
        let (opaque, caret) = (painter.opaque, painter.caret);
        let cmds = start..ui.ctx.cmds.len() as u32;
        let theme = ui.ctx.theme;
        let style = Style::default().w(self.width).h(self.height).rounded(self.radius);
        let style = style.focus_ring(&theme, response.ring);
        let node = ui.leaf(style, (0.0, 0.0), Content::Drawing { cmds, size });
        match self.decoration {
            true => ui.decoration(id, node),
            false => ui.widget(id, node, self.passive),
        }
        if self.focusable {
            ui.focus_order(id, node);
        }
        if ime {
            // Without a caret, candidates open at the canvas.
            let caret = caret.unwrap_or(Rect::new(0.0, 0.0, size.0, size.1));
            ui.ctx.ime = Some(ImeTarget { id, node, caret });
        }
        let described = self.role.is_some()
            || self.label.is_some()
            || self.aria_description.is_some()
            || self.value.is_some()
            || self.range.is_some();
        if described {
            let role = self.role.unwrap_or(accesskit::Role::Image);
            let disabled = ui.disabled;
            let access = ui.describe(id, node, role);
            access.label = self.label.unwrap_or(0..0);
            access.description = self.aria_description.unwrap_or(0..0);
            access.value = self.value.unwrap_or(0..0);
            access.numeric = self.range.map(|(value, min, max)| (value, min, max, None));
            access.disabled = disabled;
        }
        if opaque {
            ui.ctx.opaque.push(node);
        }
        response
    }
}

/// The text a canvas or custom area that takes text receives while it has focus; returned by
/// [`Ui::ime_on`] and [`Painter::ime`].
///
/// # Examples
///
/// ```
/// # use cpui::Sizing;
/// # let mut note = String::new();
/// # cpui::doctest::show(move |ui| {
/// let editor = ui.canvas(Sizing::FILL, 20).ime().paint(|_| {});
/// if let Some(ime) = ui.ime_on(&editor) {
///     note.push_str(ime.text());
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Ime<'a> {
    pub(super) input: &'a Input,
}

impl<'a> Ime<'a> {
    /// Text typed, pasted or committed by the input method this frame: insert it at the caret,
    /// replacing the selection. Enter and Backspace arrive as keys, not as text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Sizing;
    /// # let mut note = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let editor = ui.canvas(Sizing::FILL, 20).ime().paint(|_| {});
    /// if let Some(ime) = ui.ime_on(&editor) {
    ///     note.push_str(ime.text());
    /// }
    /// # });
    /// ```
    pub fn text(&self) -> &'a str {
        self.input.widget_text()
    }

    /// The user pasted with the keyboard this frame, whether or not the clipboard held text,
    /// which arrives in [`text`](Self::text). Read an image it held with
    /// [`Ui::clipboard_image`](crate::Ui::clipboard_image).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Sizing;
    /// # cpui::doctest::show(move |ui| {
    /// let editor = ui.canvas(Sizing::FILL, 20).ime().paint(|_| {});
    /// if ui.ime_on(&editor).is_some_and(|ime| ime.pasted())
    ///     && let Some(image) = ui.clipboard_image()
    /// {
    ///     // Insert the image at the caret.
    /// #   let _ = image;
    /// }
    /// # });
    /// ```
    pub fn pasted(&self) -> bool {
        self.input.widget_pasted()
    }

    /// Text the input method is composing, not committed yet: draw it at the caret, usually
    /// underlined, without adding it to the text. Empty when not composing.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Font, Sizing};
    /// # cpui::doctest::show(move |ui| {
    /// ui.canvas(Sizing::FILL, 20).ime().paint(|p| {
    ///     if let Some(ime) = p.ime() {
    ///         let font = Font::ui(14.0);
    ///         let (color, width) = (p.theme().foreground, p.measure(font, ime.preedit()));
    ///         p.text(font, (0.0, 0.0), ime.preedit(), color);
    ///         p.line((0.0, 19.0), (width, 19.0), 1.0, color);
    ///     }
    /// });
    /// # });
    /// ```
    pub fn preedit(&self) -> &'a str {
        &self.input.preedit
    }

    /// The input method's cursor in [`preedit`](Self::preedit), a byte range: empty for a caret,
    /// otherwise the segment being converted. `None` places the caret at the end.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Font, Rect, Sizing};
    /// # cpui::doctest::show(move |ui| {
    /// ui.canvas(Sizing::FILL, 20).ime().paint(|p| {
    ///     if let Some(ime) = p.ime() {
    ///         let font = Font::ui(14.0);
    ///         let before = match ime.preedit_cursor() {
    ///             Some(cursor) => &ime.preedit()[..cursor.start],
    ///             None => ime.preedit(),
    ///         };
    ///         let x = p.measure(font, before);
    ///         p.ime_caret(Rect::new(x, 0.0, 1.0, 20.0));
    ///     }
    /// });
    /// # });
    /// ```
    pub fn preedit_cursor(&self) -> Option<Range<usize>> {
        let preedit = &self.input.preedit;
        let (start, end) = self.input.preedit_cursor?;
        let valid =
            start <= end && preedit.is_char_boundary(start) && preedit.is_char_boundary(end);
        valid.then_some(start..end)
    }
}
