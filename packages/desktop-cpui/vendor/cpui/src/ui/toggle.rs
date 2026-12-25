//! Toggle: a button that stays pressed.

use std::fmt::Display;
use std::ops::Range;

use super::{Element, IconSource, Kind, Response, Size, Ui, Widget};
use crate::element::Content;
use crate::input::KeySet;
use crate::style::Style;

/// A toggle, declared with [`Ui::toggle`] and set up through [`Element`].
///
/// # Examples
///
/// ```
/// # use cpui::IconName;
/// # let mut starred = false;
/// # cpui::doctest::show(move |ui| {
/// ui.toggle(&mut starred, "Starred").icon(IconName::Star).outline();
/// # });
/// ```
#[derive(Debug)]
pub struct Toggle<'v> {
    pressed: &'v mut bool,
    text: Range<u32>,
    outline: bool,
    size: Size,
    icon: Option<IconSource>,
    icon_only: bool,
}

impl<'a> Ui<'a> {
    /// A button that stays pressed: a click, Space or Enter flips `pressed`. For an option that
    /// applies at once and reads as a state of what is shown, such as bold text or a pinned
    /// panel; a [`switch`](Ui::switch) suits a setting, and [`tabs`](Ui::tabs) a choice of one.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut bold = false;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.toggle(&mut bold, "Bold").changed() {
    ///     // Apply the style to the selection.
    /// }
    /// # });
    /// ```
    pub fn toggle<'u>(
        &'u mut self,
        pressed: &'u mut bool,
        text: impl Display,
    ) -> Element<'u, 'a, Toggle<'u>> {
        let text = self.push_text(text);
        let toggle = Toggle {
            pressed,
            text,
            outline: false,
            size: Size::Medium,
            icon: None,
            icon_only: false,
        };
        Element::new(self, toggle)
    }
}

impl Element<'_, '_, Toggle<'_>> {
    /// A border around it, for a toggle that stands alone.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut pinned = false;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle(&mut pinned, "Pinned").outline();
    /// # });
    /// ```
    pub fn outline(self) -> Self {
        self.with(|t| t.outline = true)
    }

    /// The small size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut wrap = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle(&mut wrap, "Wrap lines").small();
    /// # });
    /// ```
    pub fn small(self) -> Self {
        self.with(|t| t.size = Size::Small)
    }

    /// The large size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut wrap = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle(&mut wrap, "Wrap lines").large();
    /// # });
    /// ```
    pub fn large(self) -> Self {
        self.with(|t| t.size = Size::Large)
    }

    /// The icon before the text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut locked = false;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle(&mut locked, "Locked").icon(IconName::Lock);
    /// # });
    /// ```
    pub fn icon(self, icon: impl Into<IconSource>) -> Self {
        self.with(|t| t.icon = Some(icon.into()))
    }

    /// Shows only the icon, in a square. The text still names the toggle to screen readers; add
    /// a [tooltip](Element::tooltip) for everyone else.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut starred = false;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toggle(&mut starred, "Star").icon(IconName::Star).icon_only().tooltip("Star");
    /// # });
    /// ```
    pub fn icon_only(self) -> Self {
        self.with(|t| t.icon_only = true)
    }
}

impl Widget for Toggle<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let face = Face {
            text: self.text,
            icon: self.icon,
            icon_only: self.icon_only,
            outline: self.outline,
            size: self.size,
            inside: false,
            tab_stop: true,
        };
        face.show(ui, |clicked| {
            *self.pressed ^= clicked;
            *self.pressed
        })
    }
}

/// How a toggle looks, alone or in a [group](Ui::toggle_group).
pub(super) struct Face {
    pub(super) text: Range<u32>,
    pub(super) icon: Option<IconSource>,
    pub(super) icon_only: bool,
    pub(super) outline: bool,
    pub(super) size: Size,
    /// Inside a group's border: it fills the height the group leaves, with smaller corners and
    /// no border of its own.
    pub(super) inside: bool,
    /// Takes a place in the Tab order; a group keeps one for all its toggles.
    pub(super) tab_stop: bool,
}

impl Face {
    /// Declares the toggle. `press` is told whether it was clicked or activated by a key, and
    /// returns whether it is pressed now. The response reports that as its change.
    pub(super) fn show(self, ui: &mut Ui<'_>, press: impl FnOnce(bool) -> bool) -> Response {
        let id = ui.next_id(Kind::Button);
        let disabled = ui.disabled;
        let mut response = ui.respond(id);
        let (focused, ring) = ui.take_focus(id, KeySet::ACTIVATE);
        response.changed = response.clicked || ui.activated(focused);
        let pressed = press(response.changed);
        let t = ui.ctx.theme;
        let on = ui.ctx.animate(id, 0, f32::from(pressed));
        let hover = ui.ctx.animate(id, 1, f32::from(response.hovered));
        // Clear at rest, a light fill under the pointer, and the secondary fill while pressed.
        let rest = t.muted.alpha(hover);
        let background = rest.mix(t.secondary, on);
        let color = t.muted_foreground.mix(t.foreground, hover.max(on));
        let (height, font) = (self.size.height(&t), self.size.font(&t));
        let icon_only = self.icon_only && self.icon.is_some();
        debug_assert!(
            !icon_only || ui.tooltip_pending,
            "an icon-only toggle needs a tooltip"
        );
        let mut style = Style::row()
            .px(self.size.padding(&t) * 10.0 / 14.0)
            .gap(t.spacing * 0.75)
            .bg(background)
            .center();
        style = match self.inside {
            true => style.h_fill().rounded(t.radius_sm),
            false => style.h(height).rounded(t.radius),
        };
        if icon_only {
            // A square, of the group's inner height inside one.
            let side = if self.inside {
                height - 2.0 * INSET
            } else {
                height
            };
            style = style.w(side).p(0);
        }
        if self.outline && !self.inside {
            style = style.border(1, t.border_strong);
        }
        style = style.focus_ring(&t, ring).dimmed(&t, disabled);
        let node = ui.open(style, Content::Box);
        if !disabled {
            ui.ctx.widgets.push((id, node));
        }
        ui.focus_item(id, node, self.tab_stop);
        if let Some(icon) = self.icon {
            ui.icon_slot(&icon, font + 2.0, color);
        }
        if !icon_only {
            ui.text_leaf_range(self.text.clone(), font, color, false);
        }
        ui.ctx.tree.close();
        let access = ui.describe(id, node, accesskit::Role::Button);
        (access.label, access.toggled) = (self.text, Some(pressed));
        access.disabled = disabled;
        response
    }
}

/// Space between a group's border and its toggles, in logical pixels.
pub(super) const INSET: f32 = 3.0;
