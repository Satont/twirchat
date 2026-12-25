//! Toggle group: toggles for one choice, or several, among a few.

use std::fmt::Display;
use std::ops::Range;

use super::toggle::{Face, INSET};
use super::{Element, IconSource, Response, Size, Ui, Widget};
use crate::element::Content;
use crate::id::Id;
use crate::style::Style;

/// A group's one Tab stop and the toggles it moves among, kept from pass to pass.
#[derive(Debug, Default)]
struct Roving {
    /// Enabled toggles in order, of the previous pass and this one so far.
    last: Vec<Id>,
    items: Vec<Id>,
    /// The first enabled toggle pressed, of the previous pass and this one so far.
    was_pressed: Option<Id>,
    pressed: Option<Id>,
    /// The toggle Tab stops at, `None` before the group was first declared.
    stop: Option<Id>,
}

/// What the application keeps: one value or none, or several in the order they were pressed.
#[derive(Debug)]
enum Chosen<'v, V> {
    One(&'v mut Option<V>),
    Many(&'v mut Vec<V>),
}

/// A toggle group being declared, created by [`Ui::toggle_group`] or
/// [`Ui::multi_toggle_group`].
///
/// # Examples
///
/// ```
/// # let mut view = Some("list");
/// # cpui::doctest::show(move |ui| {
/// ui.toggle_group(&mut view).outline().children(|group| {
///     group.item("list", "List");
///     group.item("grid", "Grid");
/// });
/// # });
/// ```
#[must_use = "a toggle group is declared by `children`"]
pub struct ToggleGroup<'u, 'a, V> {
    ui: &'u mut Ui<'a>,
    chosen: Chosen<'u, V>,
    outline: bool,
    size: Size,
    label: Option<Range<u32>>,
    aria_description: Option<Range<u32>>,
}

/// Declares the toggles of a [`ToggleGroup`], passed to the closure of
/// [`ToggleGroup::children`].
pub struct ToggleGroupUi<'u, 'a, 'v, V> {
    ui: &'u mut Ui<'a>,
    chosen: &'u mut Chosen<'v, V>,
    outline: bool,
    size: Size,
    changed: bool,
    roving: Box<Roving>,
}

/// One toggle of a group, declared with [`ToggleGroupUi::item`] and set up through
/// [`Element`].
pub struct ToggleItem<'g, 'v, V> {
    chosen: &'g mut Chosen<'v, V>,
    changed: &'g mut bool,
    roving: &'g mut Roving,
    value: V,
    face: Face,
}

impl<V> std::fmt::Debug for ToggleItem<'_, '_, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToggleItem").finish_non_exhaustive()
    }
}

impl<V> std::fmt::Debug for ToggleGroupUi<'_, '_, '_, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToggleGroupUi").finish_non_exhaustive()
    }
}

impl<V> std::fmt::Debug for ToggleGroup<'_, '_, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToggleGroup").finish_non_exhaustive()
    }
}

impl<'a> Ui<'a> {
    /// Toggles of which one is pressed, or none: pressing one sets `value` to its value and
    /// releases the others, and pressing it again sets `None`. For a few options shown side by
    /// side, such as a text alignment; [`tabs`](Ui::tabs) suit pages, where one is always
    /// chosen.
    ///
    /// The group is one Tab stop: the pressed toggle, or the first. Arrows move focus to the
    /// previous or next toggle, wrapping, and Home and End to the ends; Space and Enter press.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut align = Some(0);
    /// # cpui::doctest::show(move |ui| {
    /// let changed = ui.toggle_group(&mut align).children(|group| {
    ///     group.item(0, "Left");
    ///     group.item(1, "Center");
    ///     group.item(2, "Right");
    /// });
    /// if changed {
    ///     // Align the paragraph.
    /// }
    /// # });
    /// ```
    pub fn toggle_group<'u, V: PartialEq>(
        &'u mut self,
        value: &'u mut Option<V>,
    ) -> ToggleGroup<'u, 'a, V> {
        ToggleGroup {
            ui: self,
            chosen: Chosen::One(value),
            outline: false,
            size: Size::Medium,
            label: None,
            aria_description: None,
        }
    }

    /// Toggles of which any number are pressed. `values` holds their values in the order they
    /// were pressed.
    ///
    /// The keyboard works as in [`toggle_group`](Ui::toggle_group); Tab stops at the first
    /// pressed toggle.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut styles = vec!["bold"];
    /// # cpui::doctest::show(move |ui| {
    /// ui.multi_toggle_group(&mut styles).children(|group| {
    ///     group.item("bold", "Bold");
    ///     group.item("italic", "Italic");
    /// });
    /// # });
    /// ```
    pub fn multi_toggle_group<'u, V: PartialEq>(
        &'u mut self,
        values: &'u mut Vec<V>,
    ) -> ToggleGroup<'u, 'a, V> {
        ToggleGroup {
            ui: self,
            chosen: Chosen::Many(values),
            outline: false,
            size: Size::Medium,
            label: None,
            aria_description: None,
        }
    }
}

impl<'a, V: PartialEq> ToggleGroup<'_, 'a, V> {
    /// A border around the group.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut view = Some(0);
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle_group(&mut view).outline().children(|group| {
    ///     group.item(0, "Day");
    ///     group.item(1, "Week");
    /// });
    /// # });
    /// ```
    pub fn outline(mut self) -> Self {
        self.outline = true;
        self
    }

    /// The small size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut view = Some(0);
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle_group(&mut view).small().children(|group| {
    ///     group.item(0, "Day");
    ///     group.item(1, "Week");
    /// });
    /// # });
    /// ```
    pub fn small(mut self) -> Self {
        self.size = Size::Small;
        self
    }

    /// The large size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut view = Some(0);
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle_group(&mut view).large().children(|group| {
    ///     group.item(0, "Day");
    ///     group.item(1, "Week");
    /// });
    /// # });
    /// ```
    pub fn large(mut self) -> Self {
        self.size = Size::Large;
        self
    }

    /// Names the group for screen readers, as a form label would.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut align = Some(0);
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle_group(&mut align).aria_label("Alignment").children(|group| {
    ///     group.item(0, "Left");
    ///     group.item(1, "Right");
    /// });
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
    /// # let mut align = Some(0);
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle_group(&mut align).aria_description("Applies to the paragraph").children(|group| {
    ///     group.item(0, "Left");
    /// });
    /// # });
    /// ```
    pub fn aria_description(mut self, text: impl Display) -> Self {
        self.aria_description = Some(self.ui.push_text(text));
        self
    }

    /// Declares the toggles with `f`, and returns whether one was pressed or released this
    /// frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut marks: Vec<u8> = Vec::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.multi_toggle_group(&mut marks).children(|group| {
    ///     group.item(0, "Star").icon(IconName::Star).icon_only().tooltip("Star");
    ///     group.item(1, "Lock").icon(IconName::Lock).icon_only().tooltip("Lock");
    /// });
    /// # });
    /// ```
    pub fn children(mut self, f: impl FnOnce(&mut ToggleGroupUi<'_, 'a, '_, V>)) -> bool {
        let ui = self.ui;
        let t = ui.ctx.theme;
        let height = self.size.height(&t);
        // With a border the toggles sit inside it; without, they stand side by side.
        let style = match self.outline {
            true => {
                let style = Style::row().h(height).p(INSET).gap(2).items_stretch();
                style.border(1, t.border_strong).rounded(t.radius)
            }
            false => Style::row().gap(2),
        };
        let node = ui.open(style, Content::Box);
        let id = ui.next_id(super::Kind::Container);
        let key = id.with("roving");
        let mut roving = match ui.ctx.locals.remove(&key) {
            Some((kept, _)) => kept.downcast::<Roving>().unwrap_or_default(),
            None => Box::default(),
        };
        std::mem::swap(&mut roving.items, &mut roving.last);
        roving.items.clear();
        roving.was_pressed = roving.pressed.take();
        // As in Radix: arrows move focus only, and pressing stays with Space and Enter, so that
        // a single choice can still be released.
        ui.roving_focus(&roving.last, true);
        let focus = ui.ctx.focus.filter(|f| roving.last.contains(f));
        // Entering the group lands on the first pressed toggle, or the first.
        roving.stop = focus.or(roving.was_pressed).or(roving.last.first().copied());
        let items = ui.ctx.access.len();
        let mut group = ToggleGroupUi {
            ui,
            chosen: &mut self.chosen,
            outline: self.outline,
            size: self.size,
            changed: false,
            roving,
        };
        f(&mut group);
        let ToggleGroupUi {
            ui,
            changed,
            roving,
            ..
        } = group;
        let frame = ui.ctx.frames;
        ui.ctx.locals.insert(key, (roving as Box<dyn std::any::Any>, frame));
        ui.ctx.tree.close();
        // The toggles are its parts, so that a field names the whole.
        for access in &mut ui.ctx.access[items..] {
            access.owner.get_or_insert(id);
        }
        let access = ui.describe(id, node, accesskit::Role::Group);
        access.label = self.label.unwrap_or_default();
        access.description = self.aria_description.unwrap_or_default();
        changed
    }
}

impl<'a, 'v, V: PartialEq> ToggleGroupUi<'_, 'a, 'v, V> {
    /// A toggle for `value`, named by `text`.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut zoom = Some(100);
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle_group(&mut zoom).children(|group| {
    ///     group.item(50, "50%");
    ///     group.item(100, "100%");
    ///     group.item(200, "200%").disabled(true);
    /// });
    /// # });
    /// ```
    pub fn item(&mut self, value: V, text: impl Display) -> Element<'_, 'a, ToggleItem<'_, 'v, V>> {
        let text = self.ui.push_text(text);
        let item = ToggleItem {
            chosen: &mut *self.chosen,
            changed: &mut self.changed,
            roving: &mut self.roving,
            value,
            face: Face {
                text,
                icon: None,
                icon_only: false,
                outline: false,
                size: self.size,
                inside: self.outline,
                tab_stop: true,
            },
        };
        Element::new(&mut *self.ui, item)
    }
}

impl<V: PartialEq> Element<'_, '_, ToggleItem<'_, '_, V>> {
    /// The icon before the text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut view = Some(0);
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle_group(&mut view).children(|group| {
    ///     group.item(0, "List").icon(IconName::List);
    ///     group.item(1, "Images").icon(IconName::Image);
    /// });
    /// # });
    /// ```
    pub fn icon(self, icon: impl Into<IconSource>) -> Self {
        self.with(|item| item.face.icon = Some(icon.into()))
    }

    /// Shows only the icon, in a square. The text still names the toggle to screen readers; add
    /// a [tooltip](Element::tooltip) for everyone else.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut view = Some(0);
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle_group(&mut view).outline().children(|group| {
    ///     group.item(0, "List").icon(IconName::List).icon_only().tooltip("List");
    ///     group.item(1, "Images").icon(IconName::Image).icon_only().tooltip("Images");
    /// });
    /// # });
    /// ```
    pub fn icon_only(self) -> Self {
        self.with(|item| item.face.icon_only = true)
    }
}

impl<V: PartialEq> Widget for ToggleItem<'_, '_, V> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let ToggleItem {
            chosen,
            changed,
            roving,
            value,
            mut face,
        } = self;
        // One Tab stop for the group: the focused item, else the first pressed one of last
        // frame, else the first.
        let id = ui.peek_id(super::Kind::Button);
        let first = roving.stop.is_none() && roving.items.is_empty();
        face.tab_stop = ui.ctx.focus == Some(id) || roving.stop == Some(id) || first;
        let mut pressed = false;
        let response = face.show(ui, |clicked| {
            *changed |= clicked;
            pressed = match chosen {
                Chosen::One(current) => {
                    let pressed = current.as_ref() == Some(&value);
                    if clicked {
                        **current = (!pressed).then_some(value);
                    }
                    pressed != clicked
                }
                Chosen::Many(values) => {
                    let at = values.iter().position(|v| *v == value);
                    match (clicked, at) {
                        (true, Some(at)) => drop(values.remove(at)),
                        (true, None) => values.push(value),
                        (false, _) => {}
                    }
                    at.is_some() != clicked
                }
            };
            pressed
        });
        if ui.disabled {
            return response;
        }
        roving.items.push(id);
        if pressed && roving.pressed.is_none() {
            roving.pressed = Some(id);
        }
        response
    }
}
