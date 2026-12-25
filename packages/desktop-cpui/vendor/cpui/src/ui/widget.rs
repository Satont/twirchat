//! Widget responses, the [`Widget`] trait and [`Element`], which places widgets.

use std::fmt::Display;
use std::ops::Range;

use cpui_render::Rect;

use super::{Kind, Ui};
use crate::id::Id;
use crate::input::Shortcut;
use crate::style::{Align, Edges, Inset, Length, Style};

/// A widget's interaction result.
///
/// # Examples
///
/// ```
/// # use cpui::CursorIcon;
/// # cpui::doctest::show(move |ui| {
/// let save = ui.button("Save").response();
/// if save.hovered() {
///     ui.set_cursor(CursorIcon::Pointer);
/// }
/// if save.clicked() {
///     // Save.
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Response {
    pub(crate) id: Id,
    pub(crate) last_rect: Rect,
    pub(crate) hovered: bool,
    pub(crate) pressed: bool,
    pub(crate) clicked: bool,
    /// A mouse press began on the widget in this pass.
    pub(crate) press_started: bool,
    pub(crate) clicks: u32,
    pub(crate) secondary_clicked: bool,
    pub(crate) middle_clicked: bool,
    pub(crate) focused: bool,
    pub(crate) lost_focus: bool,
    pub(crate) released: bool,
    /// Strength of the focus ring, 0 to 1: it fades in while focus is visible.
    pub(crate) ring: f32,
    pub(crate) changed: bool,
    pub(crate) submitted: bool,
    pub(crate) pasted: bool,
    /// The close button of an alert or a badge was pressed.
    pub(crate) closed: bool,
}

impl Response {
    /// The widget's id.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let a = ui.button("A").response();
    /// let b = ui.button("B").response();
    /// assert_ne!(a.id(), b.id());
    /// # });
    /// ```
    pub fn id(&self) -> Id {
        self.id
    }

    /// The widget's rectangle from last frame's layout, empty in the first frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Place;
    /// # cpui::doctest::show(move |ui| {
    /// let help = ui.button("Help").response();
    /// ui.overlay(Place::Below(help.rect())).children(|ui| {
    ///     ui.text("Shown below the button");
    /// });
    /// # });
    /// ```
    pub fn rect(&self) -> Rect {
        self.last_rect
    }

    /// The widget, or a part of it, as the input of a combobox, has keyboard focus.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut name = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let input = ui.text_input(&mut name).response();
    /// if input.focused() {
    ///     ui.text("Press Enter to save").muted();
    /// }
    /// # });
    /// ```
    pub fn focused(&self) -> bool {
        self.focused
    }

    /// How strongly a [focusable canvas](crate::Canvas::focusable) shows its focus ring, from 0
    /// to 1: above 0 only while it has focus from the keyboard, fading in. Built-in widgets draw
    /// their own ring and report 0. For a ring inside the drawing, or with
    /// [`Style::focus_ring`](crate::Style::focus_ring) on a box around it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let dial = ui.canvas(40, 40).focusable().paint(|_| {});
    /// assert!((0.0..=1.0).contains(&dial.focus_ring()));
    /// # });
    /// ```
    pub fn focus_ring(&self) -> f32 {
        self.ring
    }

    /// The mouse pointer is over the widget. A touch does not hover; see
    /// [`pressed`](Response::pressed).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::CursorIcon;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Open").hovered() {
    ///     ui.set_cursor(CursorIcon::Pointer);
    /// }
    /// # });
    /// ```
    pub fn hovered(&self) -> bool {
        self.hovered
    }

    /// The keyboard has left the widget this frame, by Tab, a press elsewhere or the app: the
    /// moment to check or keep what was typed. Moving between the parts of a built-in widget,
    /// into its own popup, as the calendar of a date picker, or into its edit menu does not
    /// count.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut name = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let field = ui.text_input(&mut name).response();
    /// if field.submitted() || field.lost_focus() {
    ///     // Rename the file.
    /// }
    /// # });
    /// ```
    pub fn lost_focus(&self) -> bool {
        self.lost_focus
    }

    /// A press on the widget has ended this frame, wherever the pointer was by then, or was
    /// cancelled: the end of a drag, as of a [slider](crate::Ui::slider), whose
    /// [`changed`](Self::changed) is true all the way.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut quality = 80.0;
    /// # cpui::doctest::show(move |ui| {
    /// let slider = ui.slider(&mut quality, 0.0..=100.0).response();
    /// // Dragged, once let go; changed with the keyboard, at once.
    /// if slider.released() || (slider.changed() && !slider.pressed()) {
    ///     // Encode the image anew.
    /// }
    /// # });
    /// ```
    pub fn released(&self) -> bool {
        self.released
    }

    /// The primary button is held after a press on the widget, or a finger rests on it without
    /// scrolling or tapped it a moment ago.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let held = ui.button("Hold").response().pressed();
    /// ui.text(if held { "Held" } else { "Released" });
    /// # });
    /// ```
    pub fn pressed(&self) -> bool {
        self.pressed
    }

    /// A click completed this frame.
    ///
    /// Space or Enter on a focused button or menu item also counts.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut count = 0;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Add").response().clicked() {
    ///     count += 1;
    /// }
    /// # });
    /// ```
    pub fn clicked(&self) -> bool {
        self.clicked
    }

    /// How many clicks in a row this frame's click completes: 1 for a single click, 2 for a double
    /// click, 3 for a triple click and so on, or 0 without a click.
    ///
    /// A run goes on while each press follows the last one soon and close by. Space or Enter on a
    /// focused button or menu item, and a click from assistive technology, count as 1.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let editor = ui.canvas(320, 120).paint(|_| {});
    /// match editor.clicks() {
    ///     1 => {}   // Place the caret.
    ///     2 => {}   // Select the word.
    ///     3.. => {} // Select the paragraph.
    ///     _ => {}
    /// }
    /// # });
    /// ```
    pub fn clicks(&self) -> u32 {
        self.clicks
    }

    /// Counts an activation as a single click, unless the pointer clicked: by keyboard, or by
    /// letting go on a menu row after the press that opened the menu.
    pub(crate) fn activate(&mut self) {
        self.clicked = true;
        self.clicks = self.clicks.max(1);
    }

    /// Takes in a click on a part of the widget, such as a table row.
    pub(crate) fn merge_clicks(&mut self, other: &Response) {
        self.clicked |= other.clicked;
        self.clicks = self.clicks.max(other.clicks);
    }

    /// This frame's click is a double click.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("report.txt").ghost().response().double_clicked() {
    ///     // Open the file.
    /// }
    /// # });
    /// ```
    pub fn double_clicked(&self) -> bool {
        self.clicks() == 2
    }

    /// The secondary (right) button was pressed on the widget this frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("photo.png").ghost().response().secondary_clicked() {
    ///     // Select the item before its context menu opens.
    /// }
    /// # });
    /// ```
    pub fn secondary_clicked(&self) -> bool {
        self.secondary_clicked
    }

    /// A middle-button click completed on the widget this frame, such as one that closes a tab.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("main.rs").ghost().response().middle_clicked() {
    ///     // Close the tab.
    /// }
    /// # });
    /// ```
    pub fn middle_clicked(&self) -> bool {
        self.middle_clicked
    }

    /// The widget's value changed this frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut query = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.text_input(&mut query).response().changed() {
    ///     // Search again.
    /// }
    /// # });
    /// ```
    pub fn changed(&self) -> bool {
        self.changed
    }

    /// Enter was pressed in a single-line text input.
    ///
    /// A tree item also reports it on a double click or Enter.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut message = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.text_input(&mut message).response().submitted() {
    ///     message.clear();
    /// }
    /// # });
    /// ```
    pub fn submitted(&self) -> bool {
        self.submitted
    }

    /// The user pasted into the text input this frame, with the keyboard or the touch menu,
    /// whether or not the clipboard held text. Read an image it held with
    /// [`Ui::clipboard_image`](crate::Ui::clipboard_image).
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut message = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let input = ui.textarea(&mut message).response();
    /// if input.pasted()
    ///     && let Some(image) = ui.clipboard_image()
    /// {
    ///     // Upload `image.png()`, then link it in the message.
    /// #   let _ = image;
    /// }
    /// # });
    /// ```
    pub fn pasted(&self) -> bool {
        self.pasted
    }

    /// Whether the [close button](Element::closable) of an alert or a badge was pressed, which is
    /// not a [click](Self::clicked) on it.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut open = true;
    /// # cpui::doctest::show(move |ui| {
    /// let alert = ui.alert("3 files were skipped.").closable().response();
    /// if alert.clicked() {
    ///     // Show which ones.
    /// }
    /// open = !alert.closed();
    /// # });
    /// ```
    pub fn closed(&self) -> bool {
        self.closed
    }

    /// Marks the value as changed. For custom widgets.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut on = false;
    /// # cpui::doctest::show(move |ui| {
    /// let mut response = ui.canvas(20, 20).paint(|_| {});
    /// if response.clicked() {
    ///     on = !on;
    ///     response.mark_changed();
    /// }
    /// # });
    /// ```
    pub fn mark_changed(&mut self) {
        self.changed = true;
    }
}

/// A widget that [`Ui::add`] can place.
///
/// # Examples
///
/// ```
/// use cpui::{Response, Ui, Widget};
///
/// struct Tag(&'static str);
///
/// impl Widget for Tag {
///     fn show(self, ui: &mut Ui<'_>) -> Response {
///         ui.button(self.0).outline().small().response()
///     }
/// }
///
/// # cpui::doctest::show(|ui| {
/// ui.add(Tag("Draft")).tooltip("Not published yet");
/// # });
/// ```
pub trait Widget {
    /// Declares the widget and returns its response.
    fn show(self, ui: &mut Ui<'_>) -> Response;
}

/// A widget being declared, returned by the widget methods of [`Ui`].
///
/// Chain settings; reading a result such as [`clicked`](Element::clicked), or ending the statement,
/// places it.
///
/// # Examples
///
/// ```
/// # use cpui::IconName;
/// # let mut name = String::new();
/// # cpui::doctest::show(move |ui| {
/// ui.text("Placed when the statement ends").muted();
/// if ui.button("Save").primary().disabled(name.is_empty()).clicked() {
///     // Save.
/// }
/// ui.button("Refresh").icon(IconName::Refresh).icon_only().tooltip("Refresh");
/// # });
/// ```
pub struct Element<'u, 'a, W: Widget> {
    pub(crate) ui: &'u mut Ui<'a>,
    widget: Option<W>,
    disabled: bool,
    /// Tab passes over it.
    skip_tab: bool,
    /// The window's maximize button.
    maximize: bool,
    /// A range of `strings`.
    pub(super) tooltip: Option<Range<u32>>,
    /// The shortcut shown after the tooltip.
    pub(super) tooltip_key: Option<Shortcut>,
    /// The accessible name, a range of `strings`.
    label: Option<Range<u32>>,
    aria_description: Option<Range<u32>>,
    /// What assistive technology is told the widget is and holds, where set.
    role: Option<accesskit::Role>,
    value: Option<Range<u32>>,
    range: Option<(f64, f64, f64, Option<f64>)>,
    /// Declared under its own id, so ids and `Ui::local` keys inside differ between instances.
    scoped: bool,
    /// Cross-axis alignment, and horizontal alignment in a stack.
    align_self: Option<Align>,
    justify_self: Option<Align>,
    /// Layout priority, grid column span and offset.
    layout_priority: Option<f32>,
    col_span: Option<u32>,
    offset: Option<(f32, f32)>,
    margin: Edges,
    absolute: bool,
    inset: Inset,
}

/// Forwards margin and absolute position methods to [`Style`], kept for the widget's box.
macro_rules! placed {
    ($($name:ident($($arg:ident: $ty:ty),*) => $example:literal;)*) => {
        $(
            #[doc = concat!("Same as [`Style::", stringify!($name), "`], for this widget.")]
            ///
            /// # Examples
            ///
            /// ```
            #[doc = concat!("# cpui::doctest::show(move |ui| {\nui.row().size(120, 40).children(|ui| {\n    ui.badge(3)", $example, ";\n});\n# });")]
            /// ```
            pub fn $name(mut self, $($arg: $ty),*) -> Self {
                let style = Style {
                    margin: self.margin,
                    absolute: self.absolute,
                    inset: self.inset,
                    ..Style::default()
                }
                .$name($($arg),*);
                (self.margin, self.absolute, self.inset) = (style.margin, style.absolute, style.inset);
                self
            }
        )*
    };
}

impl<'u, 'a, W: Widget> Element<'u, 'a, W> {
    pub(crate) fn new(ui: &'u mut Ui<'a>, widget: W) -> Element<'u, 'a, W> {
        Element {
            ui,
            widget: Some(widget),
            disabled: false,
            skip_tab: false,
            maximize: false,
            tooltip: None,
            tooltip_key: None,
            label: None,
            aria_description: None,
            role: None,
            value: None,
            range: None,
            scoped: false,
            align_self: None,
            justify_self: None,
            layout_priority: None,
            col_span: None,
            offset: None,
            margin: Edges::default(),
            absolute: false,
            inset: Inset::default(),
        }
    }

    pub(crate) fn scoped(ui: &'u mut Ui<'a>, widget: W) -> Element<'u, 'a, W> {
        let mut element = Element::new(ui, widget);
        element.scoped = true;
        element
    }

    pub(crate) fn spec(&mut self) -> &mut W {
        self.widget.as_mut().expect("an element is placed once")
    }

    /// Changes the widget being declared. This is how a widget defined outside CPUI gets settings
    /// that chain like the built-in ones, through a trait on its element.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Element, Response, Ui, Widget};
    ///
    /// struct Stars {
    ///     count: u32,
    /// }
    ///
    /// impl Widget for Stars {
    ///     fn show(self, ui: &mut Ui<'_>) -> Response {
    ///         ui.text("★".repeat(self.count as usize)).response()
    ///     }
    /// }
    ///
    /// trait StarsExt {
    ///     fn count(self, count: u32) -> Self;
    /// }
    ///
    /// impl StarsExt for Element<'_, '_, Stars> {
    ///     fn count(self, count: u32) -> Self {
    ///         self.with(|stars| stars.count = count)
    ///     }
    /// }
    ///
    /// # cpui::doctest::show(|ui| {
    /// ui.add(Stars { count: 3 }).count(5);
    /// # });
    /// ```
    pub fn with(mut self, f: impl FnOnce(&mut W)) -> Self {
        f(self.spec());
        self
    }

    /// Disables the widget when `disabled` is true.
    ///
    /// It is dimmed, ignores activation, and Tab skips it unless a button explicitly
    /// [stays focusable while disabled](Element::focusable_when_disabled).
    ///
    /// # Examples
    ///
    /// ```
    /// # let name = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.button("Submit").primary().disabled(name.is_empty());
    /// # });
    /// ```
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled |= disabled;
        self
    }

    /// Sets whether Tab stops at the widget (`true` by default). One it passes over still takes
    /// focus when pressed or [focused by the app](Ui::focus), and Tab goes on from it to its
    /// neighbors. For the window buttons of a title bar of the app's own, which keyboard users
    /// reach through the window's shortcuts instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// let close = ui.button("Close").icon(IconName::Close).icon_only().tooltip("Close");
    /// if close.tab_stop(false).clicked() {
    ///     ui.request_close();
    /// }
    /// # });
    /// ```
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.skip_tab = !tab_stop;
        self
    }

    /// Marks the widget as the window's maximize button, in a title bar of the app's own: on
    /// Windows 11, the pointer resting on it opens Snap Layouts, as on the system's button. It
    /// still takes its clicks, so maximize or restore the window when it is clicked. Ignored
    /// elsewhere.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// let maximized = ui.window_maximized();
    /// let maximize = ui.button("Maximize").icon(IconName::WindowMaximize).icon_only();
    /// if maximize.tooltip("Maximize").maximize_button().clicked() {
    ///     ui.set_window_maximized(!maximized);
    /// }
    /// # });
    /// ```
    pub fn maximize_button(mut self) -> Self {
        self.maximize = true;
        self
    }

    /// Shows `text` in a tooltip when the pointer rests on the widget, or while it has the
    /// keyboard focus. Escape closes it, before an open dialog, and so does activating the widget,
    /// until both the pointer and the focus have left it. For another side, alignment or delay,
    /// use [`Ui::tooltip_with`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// ui.button("Undo").icon(IconName::Undo).tooltip("Revert the last rename");
    /// # });
    /// ```
    pub fn tooltip(mut self, text: impl Display) -> Self {
        self.tooltip = Some(self.ui.push_text(text));
        self.tooltip_key = None;
        self
    }

    /// Names the widget for assistive technology without drawing anything.
    ///
    /// For a control whose label is separate. A control in [`Ui::field`] is already named.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut volume = 40.0;
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().gap(8).children(|ui| {
    ///     ui.text("Volume");
    ///     ui.slider(&mut volume, 0.0..=100.0).aria_label("Volume");
    /// });
    /// # });
    /// ```
    pub fn aria_label(mut self, text: impl Display) -> Self {
        self.label = Some(self.ui.push_text(text));
        self
    }

    /// Tells assistive technology more about the widget than its name does, such as what a
    /// setting changes, without drawing anything. It takes the place of the tooltip there, and
    /// the error of a [field](Ui::field) takes its place.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut sync = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.switch(&mut sync, "Sync").aria_description("Keeps this folder up to date");
    /// # });
    /// ```
    pub fn aria_description(mut self, text: impl Display) -> Self {
        self.aria_description = Some(self.ui.push_text(text));
        self
    }

    /// What assistive technology is told the widget is, for a widget drawn on a
    /// [canvas](Ui::canvas) or built from others. A canvas given a role, a name or a value is
    /// described as an image unless given another role.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::accesskit::Role;
    /// # cpui::doctest::show(move |ui| {
    /// # struct Gauge;
    /// # impl cpui::Widget for Gauge {
    /// #     fn show(self, ui: &mut cpui::Ui<'_>) -> cpui::Response { ui.canvas(80, 16).paint(|_| {}) }
    /// # }
    /// ui.add(Gauge).aria_role(Role::Meter).aria_label("Disk").aria_range(0.4, 0.0, 1.0);
    /// # });
    /// ```
    pub fn aria_role(mut self, role: accesskit::Role) -> Self {
        self.role = Some(role);
        self
    }

    /// The value assistive technology reads, as text: "3 of 5 stars", "Monday 4 March".
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::accesskit::Role;
    /// # let stars = 3;
    /// # cpui::doctest::show(move |ui| {
    /// # struct Rating;
    /// # impl cpui::Widget for Rating {
    /// #     fn show(self, ui: &mut cpui::Ui<'_>) -> cpui::Response { ui.canvas(100, 20).paint(|_| {}) }
    /// # }
    /// ui.add(Rating).aria_role(Role::Slider).aria_value(format_args!("{stars} of 5 stars"));
    /// # });
    /// ```
    pub fn aria_value(mut self, text: impl Display) -> Self {
        self.value = Some(self.ui.push_text(text));
        self
    }

    /// A numeric value between `min` and `max`, for sliders, meters and progress. Assistive
    /// technology steps it with the arrow keys, so handle those while focused.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::accesskit::Role;
    /// # cpui::doctest::show(move |ui| {
    /// # struct Rating;
    /// # impl cpui::Widget for Rating {
    /// #     fn show(self, ui: &mut cpui::Ui<'_>) -> cpui::Response { ui.canvas(100, 20).paint(|_| {}) }
    /// # }
    /// ui.add(Rating).aria_role(Role::Slider).aria_label("Quality").aria_range(3.0, 0.0, 5.0);
    /// # });
    /// ```
    pub fn aria_range(mut self, value: f64, min: f64, max: f64) -> Self {
        self.range = Some((value, min, max, None));
        self
    }

    /// Aligns to the cross-axis start (top in a [stack](Ui::stack)), overriding the container.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().h(80).gap(8).children(|ui| {
    ///     ui.text("Centered like the others");
    ///     ui.button("Top").self_start();
    /// });
    /// # });
    /// ```
    pub fn self_start(mut self) -> Self {
        self.align_self = Some(Align::Start);
        self
    }

    /// Centers this widget on the cross axis (vertically in a stack).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(240).children(|ui| {
    ///     ui.text("Left like the others");
    ///     ui.button("Centered").self_center();
    /// });
    /// # });
    /// ```
    pub fn self_center(mut self) -> Self {
        self.align_self = Some(Align::Center);
        self
    }

    /// Aligns this widget to the end of the cross axis (the bottom in a stack).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(240).gap(8).children(|ui| {
    ///     ui.text("A form");
    ///     ui.button("Save").primary().self_end();
    /// });
    /// # });
    /// ```
    pub fn self_end(mut self) -> Self {
        self.align_self = Some(Align::End);
        self
    }

    /// Stretches this widget on the cross axis if it has no fixed size there.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(240).gap(8).children(|ui| {
    ///     ui.button("As wide as its text");
    ///     ui.button("As wide as the column").self_stretch();
    /// });
    /// # });
    /// ```
    pub fn self_stretch(mut self) -> Self {
        self.align_self = Some(Align::Stretch);
        self
    }

    /// Sets the priority for keeping width when a row is too narrow.
    ///
    /// Text that can wrap or shorten narrows lowest first; the default is 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w(200).gap(8).children(|ui| {
    ///     // The path is shortened before the name is.
    ///     ui.text("report-final.pdf").truncate().layout_priority(1.0);
    ///     ui.text("/Users/ada/Documents/work").truncate().muted();
    /// });
    /// # });
    /// ```
    pub fn layout_priority(mut self, priority: f32) -> Self {
        self.layout_priority = Some(priority);
        self
    }

    /// Spans `columns` columns of the [grid](Ui::grid_cols).
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut note = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.grid_cols(2).gap(8).children(|ui| {
    ///     ui.button("Cancel");
    ///     ui.button("Save").primary();
    ///     ui.text_input(&mut note).col_span(2);
    /// });
    /// # });
    /// ```
    pub fn col_span(mut self, columns: u32) -> Self {
        self.col_span = Some(columns.max(1));
        self
    }

    /// Draws this widget `x` right and `y` down of its layout position, moving nothing else.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.stack().children(|ui| {
    ///     ui.row().size(40, 40).rounded(20).bg_muted().children(|_| {});
    ///     // Half outside the corner.
    ///     ui.badge(3).justify_self_end().offset(6, -6);
    /// });
    /// # });
    /// ```
    pub fn offset(mut self, x: impl Length, y: impl Length) -> Self {
        self.offset = Some((x.px(), y.px()));
        self
    }

    placed! {
        m(margin: impl Length) => ".m(8)";
        mx(margin: impl Length) => ".mx(8)";
        my(margin: impl Length) => ".my(8)";
        mt(margin: impl Length) => ".mt(8)";
        mr(margin: impl Length) => ".mr(8)";
        mb(margin: impl Length) => ".mb(8)";
        ml(margin: impl Length) => ".ml(8)";
        absolute() => ".absolute().top(0).right(0)";
        top(distance: impl Length) => ".absolute().top(-4)";
        right(distance: impl Length) => ".absolute().right(-4)";
        bottom(distance: impl Length) => ".absolute().bottom(0)";
        left(distance: impl Length) => ".absolute().left(0)";
        inset(distance: impl Length) => ".absolute().inset(4)";
        inset_x(distance: impl Length) => ".absolute().inset_x(0).bottom(0)";
        inset_y(distance: impl Length) => ".absolute().inset_y(0).left(0)";
    }

    /// In a [stack](Ui::stack), aligns to the left.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.stack().size(200, 80).center().children(|ui| {
    ///     ui.text("Centered");
    ///     ui.badge("Left").justify_self_start();
    /// });
    /// # });
    /// ```
    pub fn justify_self_start(mut self) -> Self {
        self.justify_self = Some(Align::Start);
        self
    }

    /// In a [stack](Ui::stack), centers horizontally.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.stack().size(200, 80).children(|ui| {
    ///     ui.badge("Top center").justify_self_center();
    /// });
    /// # });
    /// ```
    pub fn justify_self_center(mut self) -> Self {
        self.justify_self = Some(Align::Center);
        self
    }

    /// In a [stack](Ui::stack), aligns to the right.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.stack().children(|ui| {
    ///     ui.row().size(40, 40).rounded(20).bg_muted().children(|_| {});
    ///     ui.badge(3).justify_self_end();
    /// });
    /// # });
    /// ```
    pub fn justify_self_end(mut self) -> Self {
        self.justify_self = Some(Align::End);
        self
    }

    /// Applies `f` when `condition` is true.
    ///
    /// # Examples
    ///
    /// ```
    /// # let blocked = 2;
    /// # cpui::doctest::show(move |ui| {
    /// let danger = ui.theme().danger;
    /// ui.text(format_args!("{blocked} problems")).when(blocked > 0, |t| t.text_color(danger));
    /// # });
    /// ```
    pub fn when(self, condition: bool, f: impl FnOnce(Self) -> Self) -> Self {
        if condition { f(self) } else { self }
    }

    /// Applies `f` to the value when there is one.
    ///
    /// # Examples
    ///
    /// ```
    /// # let width: Option<f32> = Some(120.0);
    /// # cpui::doctest::show(move |ui| {
    /// ui.button("OK").when_some(width, |b, w| b.w(w));
    /// # });
    /// ```
    pub fn when_some<T>(self, value: Option<T>, f: impl FnOnce(Self, T) -> Self) -> Self {
        match value {
            Some(v) => f(self, v),
            None => self,
        }
    }

    /// Places the widget and returns its full interaction result.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let more = ui.button("More").response();
    /// ui.popover(&more).children(|ui| {
    ///     ui.text("Shown after clicking More");
    /// });
    /// # });
    /// ```
    pub fn response(mut self) -> Response {
        self.place()
    }

    /// Places the widget and returns whether it was clicked this frame.
    ///
    /// Space or Enter on buttons and menu items also counts.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut count = 0;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Add one").clicked() {
    ///     count += 1;
    /// }
    /// # });
    /// ```
    pub fn clicked(self) -> bool {
        self.response().clicked
    }

    /// Places the widget and returns how many clicks in a row this frame's click completes, or 0;
    /// see [`Response::clicks`].
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Chapter 3").ghost().clicks() == 3 {
    ///     // Select the whole chapter.
    /// }
    /// # });
    /// ```
    pub fn clicks(self) -> u32 {
        self.response().clicks()
    }

    /// Places the widget and returns whether it was double-clicked this frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("notes.txt").ghost().double_clicked() {
    ///     // Open the file.
    /// }
    /// # });
    /// ```
    pub fn double_clicked(self) -> bool {
        self.response().double_clicked()
    }

    /// Places the widget and returns whether it got a secondary (right) button press this frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("photo.png").ghost().secondary_clicked() {
    ///     // Select it.
    /// }
    /// # });
    /// ```
    pub fn secondary_clicked(self) -> bool {
        self.response().secondary_clicked
    }

    /// Places the widget and returns whether a middle-button click completed on it this frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("main.rs").ghost().middle_clicked() {
    ///     // Close the tab.
    /// }
    /// # });
    /// ```
    pub fn middle_clicked(self) -> bool {
        self.response().middle_clicked
    }

    /// Places the widget and returns whether the mouse pointer is over it. A touch does not hover.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::CursorIcon;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Open").hovered() {
    ///     ui.set_cursor(CursorIcon::Pointer);
    /// }
    /// # });
    /// ```
    pub fn hovered(self) -> bool {
        self.response().hovered
    }

    /// Places the widget and returns [`Response::lost_focus`].
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut port = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.text_input(&mut port).lost_focus() {
    ///     // Check the port.
    /// }
    /// # });
    /// ```
    pub fn lost_focus(self) -> bool {
        self.response().lost_focus
    }

    /// Places the widget and returns [`Response::released`].
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut volume = 0.5;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.slider(&mut volume, 0.0..=1.0).released() {
    ///     // Play a sample.
    /// }
    /// # });
    /// ```
    pub fn released(self) -> bool {
        self.response().released
    }

    /// Places the widget and returns whether its value changed this frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut dark = false;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.switch(&mut dark, "Dark mode").changed() {
    ///     // Apply the setting.
    /// }
    /// # });
    /// ```
    pub fn changed(self) -> bool {
        self.response().changed
    }

    /// Places the widget and returns [`Response::submitted`].
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut query = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.text_input(&mut query).placeholder("Search").submitted() {
    ///     // Search.
    /// }
    /// # });
    /// ```
    pub fn submitted(self) -> bool {
        self.response().submitted
    }

    fn place(&mut self) -> Response {
        let widget = self.widget.take().expect("an element is placed once");
        let outer = (
            self.ui.disabled,
            self.ui.disabled_by_parent,
            self.ui.tooltip_pending,
        );
        self.ui.disabled_by_parent = self.ui.disabled;
        self.ui.disabled |= self.disabled;
        // A widget's inner elements may carry its tooltip, as an icon-only button in a custom
        // widget does.
        self.ui.tooltip_pending |= self.tooltip.is_some();
        let described = self.ui.ctx.access.len();
        let first = self.ui.ctx.tree.nodes.len();
        let focusables = self.ui.ctx.focusables.len();
        let parts = self.ui.ctx.widgets.len();
        let around = std::mem::take(&mut self.ui.ctx.composite);
        let mut response = if self.scoped {
            let id = self.ui.next_id(Kind::Widget);
            self.ui.nested(id, |ui| widget.show(ui))
        } else {
            widget.show(self.ui)
        };
        (
            self.ui.disabled,
            self.ui.disabled_by_parent,
            self.ui.tooltip_pending,
        ) = outer;
        if std::mem::replace(&mut self.ui.ctx.composite, around) {
            let from = (parts, focusables);
            self.ui.take_from_parts(&mut response, from, self.disabled);
        }
        if self.skip_tab {
            let ctx = &mut *self.ui.ctx;
            let skipped = ctx.focusables[focusables..].iter().map(|&(id, _)| id);
            ctx.tab_skipped.extend(skipped);
        }
        // The first node is the widget's box in the container, so layout settings go there.
        if let Some(node) = self.ui.ctx.tree.nodes.get_mut(first) {
            if self.align_self.is_some() {
                node.style.align_self = self.align_self;
            }
            if self.justify_self.is_some() {
                node.style.justify_self = self.justify_self;
            }
            if let Some(priority) = self.layout_priority {
                node.style.layout_priority = priority;
            }
            if let Some(columns) = self.col_span {
                node.style.col_span = columns;
            }
            if let Some(offset) = self.offset {
                node.style.offset = offset;
            }
            if self.margin != Edges::default() {
                node.style.margin = self.margin;
            }
            if self.absolute {
                node.style.absolute = true;
            }
            if self.inset != Inset::default() {
                node.style.inset = self.inset;
            }
        }
        if self.maximize {
            self.ui.ctx.maximize_button = Some(response.id);
        }
        self.describe(response.id, described, first);
        // What only shows something, as plain text does, is not under the pointer by itself. It
        // goes under its own parts, as the links of a paragraph.
        let hit = |&(id, _): &(Id, u32)| id == response.id;
        if self.tooltip.is_some() && !self.ui.ctx.widgets[parts..].iter().any(hit) {
            let ctx = &mut *self.ui.ctx;
            ctx.widgets.insert(parts, (response.id, first as u32));
            ctx.decorations.push((response.id, first as u32));
        }
        if let Some(text) = self.tooltip.take() {
            self.ui.tooltip_range(&response, text, self.tooltip_key);
        }
        response
    }
}

impl<W: Widget> Element<'_, '_, W> {
    /// Applies the accessibility settings to the widget's description, from index `described`
    /// of this frame's. A widget without one, such as a canvas, gets one for its first node.
    fn describe(&mut self, id: Id, described: usize, first: usize) {
        let asked = self.label.is_some()
            || self.aria_description.is_some()
            || self.role.is_some()
            || self.value.is_some()
            || self.range.is_some();
        if !asked {
            return;
        }
        let ctx = &mut *self.ui.ctx;
        let found = ctx.access[described..].iter().rposition(|a| a.is_of(id));
        let at = match found {
            Some(at) => described + at,
            None if first < ctx.tree.nodes.len() => {
                let role = self.role.unwrap_or(accesskit::Role::Image);
                let mut access = crate::access::Access::new(id, first as u32, role);
                access.disabled = self.disabled || self.ui.disabled;
                ctx.access.push(access);
                ctx.access.len() - 1
            }
            None => return,
        };
        let access = &mut ctx.access[at];
        if let Some(role) = self.role {
            access.role = role;
        }
        if let Some(label) = self.label.take() {
            access.label = label;
        }
        if let Some(description) = self.aria_description.take() {
            access.description = description;
        }
        if let Some(value) = self.value.take() {
            access.value = value;
        }
        if let Some(range) = self.range {
            access.numeric = Some(range);
        }
    }
}

impl<W: Widget> Drop for Element<'_, '_, W> {
    fn drop(&mut self) {
        if self.widget.is_some() && !std::thread::panicking() {
            self.place();
        }
    }
}
