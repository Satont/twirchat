//! Segmented control: a choice of exactly one among a few, shown side by side on a track along
//! which a card slides to the chosen segment.

use std::fmt::Display;
use std::ops::Range;

use super::collapsible::REVEAL;
use super::tabs::{card, slide};
use super::toggle::INSET;
use super::{Element, IconSource, Kind, Response, Size, Ui, Widget};
use crate::element::Content;
use crate::id::Id;
use crate::input::KeySet;
use crate::style::Style;

/// What a control knows of its segments, kept from pass to pass: their order for the arrow keys,
/// and the selected one for its Tab stop and its card.
#[derive(Debug, Default)]
struct Segments {
    /// Enabled segments in order, of this pass so far and the previous one.
    items: Vec<Id>,
    last: Vec<Id>,
    /// The selected segment, of this pass so far and the previous one.
    selected: Option<Id>,
    was_selected: Option<Id>,
    /// The segment the arrow keys moved to this pass, selected when declared.
    target: Option<Id>,
}

/// A segmented control being declared, created by [`Ui::segmented`].
///
/// # Examples
///
/// ```
/// # let mut mode = "off";
/// # cpui::doctest::show(move |ui| {
/// ui.segmented(&mut mode).small().children(|group| {
///     group.item("off", "Off");
///     group.item("on", "On");
/// });
/// # });
/// ```
#[must_use = "a segmented control is declared by `children`"]
pub struct Segmented<'u, 'a, V> {
    ui: &'u mut Ui<'a>,
    value: &'u mut V,
    size: Size,
    fill: bool,
    label: Option<Range<u32>>,
    aria_description: Option<Range<u32>>,
}

/// Declares the segments of a [`Segmented`] control, passed to the closure of
/// [`Segmented::children`].
pub struct SegmentedUi<'u, 'a, 'v, V> {
    ui: &'u mut Ui<'a>,
    value: &'u mut &'v mut V,
    size: Size,
    fill: bool,
    /// The card slides under the segments, which then draw no fill of their own.
    slides: bool,
    /// The whole control is disabled and dimmed, not just some segments.
    dimmed: bool,
    /// How much of a segment shows before the next one, which keeps a gap only after one.
    before: f32,
    changed: bool,
    segments: Box<Segments>,
}

/// One segment, declared with [`SegmentedUi::item`] and set up through [`Element`].
pub struct SegmentedItem<'g, 'v, V> {
    value: &'g mut &'v mut V,
    changed: &'g mut bool,
    before: &'g mut f32,
    segments: &'g mut Segments,
    choice: V,
    text: Range<u32>,
    icon: Option<IconSource>,
    icon_only: bool,
    badge: Range<u32>,
    hidden: bool,
    size: Size,
    fill: bool,
    slides: bool,
    dimmed: bool,
}

impl<V> std::fmt::Debug for Segmented<'_, '_, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Segmented").finish_non_exhaustive()
    }
}

impl<V> std::fmt::Debug for SegmentedUi<'_, '_, '_, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SegmentedUi").finish_non_exhaustive()
    }
}

impl<V> std::fmt::Debug for SegmentedItem<'_, '_, V> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SegmentedItem").finish_non_exhaustive()
    }
}

impl<'a> Ui<'a> {
    /// A segmented control: segments of which exactly one is chosen, as a set of radio buttons
    /// is, side by side on a track. Clicking a segment sets `value` to its value; a card slides
    /// to it. For a setting among a few options in a form; [`tabs`](Ui::tabs) switch pages, and
    /// [`toggle_group`](Ui::toggle_group) lets the choice be released.
    ///
    /// The control is one Tab stop: the chosen segment, or the first. Arrows choose the previous
    /// or next segment, wrapping and skipping disabled ones, and Home and End the ends.
    ///
    /// # Examples
    ///
    /// ```
    /// #[derive(PartialEq, Clone, Copy)]
    /// enum Input {
    ///     Off,
    ///     Native,
    ///     English,
    /// }
    /// # let mut input = Input::Native;
    /// # cpui::doctest::show(move |ui| {
    /// let changed = ui.segmented(&mut input).aria_label("Input mode").children(|group| {
    ///     group.item(Input::Off, "Off");
    ///     group.item(Input::Native, "Native");
    ///     group.item(Input::English, "English");
    /// });
    /// if changed {
    ///     // Switch the input mode.
    /// }
    /// # });
    /// ```
    pub fn segmented<'u, V: PartialEq>(&'u mut self, value: &'u mut V) -> Segmented<'u, 'a, V> {
        Segmented {
            ui: self,
            value,
            size: Size::Medium,
            fill: false,
            label: None,
            aria_description: None,
        }
    }
}

impl<'a, V: PartialEq> Segmented<'_, 'a, V> {
    /// The small size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut view = 0;
    /// # cpui::doctest::show(move |ui| {
    /// ui.segmented(&mut view).small().children(|group| {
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
    /// # let mut view = 0;
    /// # cpui::doctest::show(move |ui| {
    /// ui.segmented(&mut view).large().children(|group| {
    ///     group.item(0, "Day");
    ///     group.item(1, "Week");
    /// });
    /// # });
    /// ```
    pub fn large(mut self) -> Self {
        self.size = Size::Large;
        self
    }

    /// Takes the available width and shares it equally among the segments. By default each is
    /// as wide as its content.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut view = 0;
    /// # cpui::doctest::show(move |ui| {
    /// ui.segmented(&mut view).w_fill().children(|group| {
    ///     group.item(0, "Day");
    ///     group.item(1, "Week");
    ///     group.item(2, "Month");
    /// });
    /// # });
    /// ```
    pub fn w_fill(mut self) -> Self {
        self.fill = true;
        self
    }

    /// Names the control for screen readers, as a form label would.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut theme = 0;
    /// # cpui::doctest::show(move |ui| {
    /// ui.segmented(&mut theme).aria_label("Theme").children(|group| {
    ///     group.item(0, "Light");
    ///     group.item(1, "Dark");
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
    /// # let mut theme = 0;
    /// # cpui::doctest::show(move |ui| {
    /// ui.segmented(&mut theme).aria_description("Applies to every window").children(|group| {
    ///     group.item(0, "Light");
    ///     group.item(1, "Dark");
    /// });
    /// # });
    /// ```
    pub fn aria_description(mut self, text: impl Display) -> Self {
        self.aria_description = Some(self.ui.push_text(text));
        self
    }

    /// Declares the segments with `f`, and returns whether the choice changed this frame.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut view = 0;
    /// # cpui::doctest::show(move |ui| {
    /// ui.segmented(&mut view).children(|group| {
    ///     group.item(0, "List").icon(IconName::List).icon_only().tooltip("List");
    ///     group.item(1, "Images").icon(IconName::Image).icon_only().tooltip("Images");
    /// });
    /// # });
    /// ```
    pub fn children(mut self, f: impl FnOnce(&mut SegmentedUi<'_, 'a, '_, V>)) -> bool {
        let ui = self.ui;
        let t = ui.ctx.theme;
        let id = ui.next_id(Kind::Container);
        let key = id.with("segments");
        let mut segments = match ui.ctx.locals.remove(&key) {
            Some((kept, _)) => kept.downcast::<Segments>().unwrap_or_default(),
            None => Box::default(),
        };
        std::mem::swap(&mut segments.items, &mut segments.last);
        segments.items.clear();
        segments.was_selected = segments.selected.take();
        segments.target = ui.roving_focus(&segments.last, true);
        let style = Style::stack().h(self.size.height(&t)).p(INSET);
        let style = style.bg(t.muted).rounded(t.radius).dimmed(&t, ui.disabled);
        let node = ui.open(if self.fill { style.w_fill() } else { style }, Content::Box);
        // Laid out as a widget, for where the card goes; it takes no input itself.
        ui.ctx.widgets.push((id, node));
        let at = segments.was_selected.and_then(|item| slide(ui, id, item, INSET, 0.0));
        if let Some((x, w, h)) = at {
            ui.leaf(card(&t).w(w).h(h).offset(x, 0), (0.0, 0.0), Content::Box);
        }
        let items = ui.ctx.access.len();
        // Each segment keeps the gap before it, so that one hiding takes its gap along.
        let row = Style::row().h_fill().items_stretch();
        ui.open(if self.fill { row.w_fill() } else { row }, Content::Box);
        let dimmed = ui.disabled;
        let mut group = SegmentedUi {
            ui,
            value: &mut self.value,
            size: self.size,
            fill: self.fill,
            slides: at.is_some(),
            dimmed,
            before: 0.0,
            changed: false,
            segments,
        };
        f(&mut group);
        let SegmentedUi {
            ui,
            changed,
            segments,
            ..
        } = group;
        ui.ctx.tree.close();
        let frame = ui.ctx.frames;
        ui.ctx.locals.insert(key, (segments as Box<dyn std::any::Any>, frame));
        ui.ctx.tree.close();
        // The segments are its parts, so that a field names the whole.
        for access in &mut ui.ctx.access[items..] {
            access.owner.get_or_insert(id);
        }
        let access = ui.describe(id, node, accesskit::Role::RadioGroup);
        access.label = self.label.unwrap_or_default();
        access.description = self.aria_description.unwrap_or_default();
        changed
    }
}

impl<'a, 'v, V: PartialEq> SegmentedUi<'_, 'a, 'v, V> {
    /// A segment for `value`, named by `text`.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut zoom = 100;
    /// # cpui::doctest::show(move |ui| {
    /// ui.segmented(&mut zoom).children(|group| {
    ///     group.item(50, "50%");
    ///     group.item(100, "100%");
    ///     group.item(200, "200%").disabled(true);
    /// });
    /// # });
    /// ```
    pub fn item(
        &mut self,
        value: V,
        text: impl Display,
    ) -> Element<'_, 'a, SegmentedItem<'_, 'v, V>> {
        let text = self.ui.push_text(text);
        let segment = SegmentedItem {
            value: &mut *self.value,
            changed: &mut self.changed,
            before: &mut self.before,
            segments: &mut self.segments,
            choice: value,
            text,
            icon: None,
            icon_only: false,
            badge: 0..0,
            hidden: false,
            size: self.size,
            fill: self.fill,
            slides: self.slides,
            dimmed: self.dimmed,
        };
        Element::new(&mut *self.ui, segment)
    }
}

impl<V: PartialEq> Element<'_, '_, SegmentedItem<'_, '_, V>> {
    /// The icon before the text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut theme = 0;
    /// # cpui::doctest::show(move |ui| {
    /// ui.segmented(&mut theme).children(|group| {
    ///     group.item(0, "Light").icon(IconName::Sun);
    ///     group.item(1, "Dark").icon(IconName::Moon);
    /// });
    /// # });
    /// ```
    pub fn icon(self, icon: impl Into<IconSource>) -> Self {
        self.with(|segment| segment.icon = Some(icon.into()))
    }

    /// Shows only the icon, in a square. The text still names the segment to screen readers; add
    /// a [tooltip](Element::tooltip) for everyone else.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut align = 0;
    /// # cpui::doctest::show(move |ui| {
    /// ui.segmented(&mut align).children(|group| {
    ///     group.item(0, "Left").icon(IconName::AlignLeft).icon_only().tooltip("Left");
    ///     group.item(1, "Right").icon(IconName::AlignRight).icon_only().tooltip("Right");
    /// });
    /// # });
    /// ```
    pub fn icon_only(self) -> Self {
        self.with(|segment| segment.icon_only = true)
    }

    /// Text after the segment's own, such as a count of changes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let (mut view, changes) = (0, 3);
    /// # cpui::doctest::show(move |ui| {
    /// ui.segmented(&mut view).children(|group| {
    ///     group.item(0, "Files").icon(IconName::File).icon_only().tooltip("Files");
    ///     group.item(1, "Changes").icon(IconName::GitBranch).icon_only().tooltip("Changes").badge(changes);
    /// });
    /// # });
    /// ```
    pub fn badge(self, text: impl Display) -> Self {
        let text = self.ui.push_text(text);
        self.with(|segment| segment.badge = text)
    }

    /// Hides the segment, which narrows away as its content fades, and widens back when shown
    /// again. Keep declaring it, so that it can. Hidden, it cannot be chosen or take focus, and
    /// screen readers skip it; choose another value when hiding the chosen one.
    ///
    /// # Examples
    ///
    /// ```
    /// # let (mut view, in_repository) = (0, false);
    /// # cpui::doctest::show(move |ui| {
    /// ui.segmented(&mut view).children(|group| {
    ///     group.item(0, "Files");
    ///     group.item(1, "Search");
    ///     group.item(2, "Commit").hidden(!in_repository);
    /// });
    /// # });
    /// ```
    pub fn hidden(self, hidden: bool) -> Self {
        self.with(|segment| segment.hidden = hidden)
    }
}

impl<V: PartialEq> Widget for SegmentedItem<'_, '_, V> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let SegmentedItem {
            value,
            changed,
            before,
            segments,
            choice,
            text,
            icon,
            icon_only,
            badge,
            hidden,
            size,
            fill,
            slides,
            dimmed,
        } = self;
        let id = ui.next_id(Kind::Button);
        let mut response = ui.respond(id);
        // How much of the segment shows, as it hides or shows again.
        let shown = ui.ctx.animate_slower(id, 2, f32::from(!hidden), REVEAL);
        if shown <= 0.0 {
            return response;
        }
        let disabled = ui.disabled || hidden;
        let (focused, ring) = match hidden {
            true => (false, 0.0),
            false => ui.take_focus(id, KeySet::ACTIVATE),
        };
        let mut selected = **value == choice;
        let chosen = response.clicked || ui.activated(focused) || segments.target == Some(id);
        if chosen && !selected && !disabled {
            **value = choice;
            (selected, response.changed) = (true, true);
            *changed = true;
        }
        let t = ui.ctx.theme;
        let on = ui.ctx.animate(id, 0, f32::from(selected));
        let hover = ui.ctx.animate(id, 1, f32::from(response.hovered));
        let (height, font) = (size.height(&t), size.font(&t));
        let icon_only = icon_only && icon.is_some();
        debug_assert!(
            !icon_only || ui.tooltip_pending,
            "an icon-only segment needs a tooltip"
        );
        let (px, gap) = (size.padding(&t) * 10.0 / 14.0, t.spacing * 0.75);
        let faded = if ui.disabled && !dimmed {
            t.disabled_opacity
        } else {
            1.0
        };
        let mut style = Style::row()
            .px(px)
            .gap(gap)
            .center()
            .rounded(t.radius_sm)
            .focus_ring(&t, ring)
            .opacity(faded * shown);
        let space = INSET * shown.min(*before);
        if space > 0.0 {
            ui.leaf(Style::default().w(space), (0.0, 0.0), Content::Box);
        }
        *before = before.max(shown);
        // A square, unless a badge follows the icon.
        let (square, side) = (icon_only && badge.is_empty(), height - 2.0 * INSET);
        if square {
            style = style.w(side).p(0);
        }
        if fill {
            style = style.w(crate::style::Sizing::Grow(shown));
        }
        if shown < 1.0 {
            // Narrowed from its full width, which its content gives.
            if !fill {
                let full = if square {
                    side
                } else {
                    let icon = icon.as_ref().map_or(0.0, |_| font + 2.0);
                    let label = if icon_only {
                        0.0
                    } else {
                        ui.measure(text.clone(), font)
                    };
                    let mark = if badge.is_empty() {
                        0.0
                    } else {
                        ui.measure(badge.clone(), t.font_size_sm)
                    };
                    let parts = [icon, label, mark].iter().filter(|&&w| w > 0.0).count();
                    2.0 * px + icon + label + mark + gap * parts.saturating_sub(1) as f32
                };
                style = style.w(full * shown);
            }
            style = style.overflow_hidden();
        }
        // Until the card slides, before the first layout, the chosen segment draws it itself.
        if !slides && on > 0.0 {
            style = style.bg(t.surface.alpha(on)).shadow(4, 1, t.shadow.alpha(t.shadow.a * on));
        }
        let node = ui.open(style, Content::Box);
        if selected {
            segments.selected = Some(id);
        }
        if !disabled {
            ui.ctx.widgets.push((id, node));
            // One Tab stop: the chosen segment, else the first, of those that can take focus.
            let kept = segments.was_selected.filter(|id| segments.last.contains(id));
            let stop = kept.or(segments.last.first().copied());
            let first = stop.is_none() && segments.items.is_empty();
            ui.focus_item(id, node, focused || stop == Some(id) || first);
            segments.items.push(id);
        } else if !hidden {
            ui.focus_order(id, node);
        }
        let color = t.muted_foreground.mix(t.foreground, hover.max(on));
        if let Some(icon) = icon {
            ui.icon_slot(&icon, font + 2.0, color);
        }
        if !icon_only {
            ui.text_leaf_range(text.clone(), font, color, false);
        }
        if !badge.is_empty() {
            ui.text_leaf_range(badge.clone(), t.font_size_sm, t.muted_foreground, false);
        }
        ui.ctx.tree.close();
        if hidden {
            return response;
        }
        let access = ui.describe(id, node, accesskit::Role::RadioButton);
        (access.label, access.toggled) = (text, Some(selected));
        access.description = badge;
        access.disabled = disabled;
        response
    }
}
