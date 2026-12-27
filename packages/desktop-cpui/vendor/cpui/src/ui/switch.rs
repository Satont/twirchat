use std::fmt::Display;
use std::ops::Range;

use super::{Element, Kind, Response, Ui, Widget};
use crate::element::Content;
use crate::input::KeySet;
use crate::style::{Length, Style};

const TRACK_WIDTH: f32 = 36.0;
const LABEL_GAP: f32 = 8.0;

/// A switch, declared with [`Ui::switch`].
///
/// # Examples
///
/// ```
/// # let mut sync = true;
/// # cpui::doctest::show(move |ui| {
/// ui.switch(&mut sync, "Sync").tooltip("Keep this device in sync");
/// # });
/// ```
#[derive(Debug)]
pub struct Switch<'v> {
    on: &'v mut bool,
    text: Range<u32>,
    min_width: f32,
    min_height: f32,
}

impl<'a> Ui<'a> {
    /// A switch that toggles `on` when clicked, or with Space while focused.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut autosave = true;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.switch(&mut autosave, "Autosave").changed() {
    ///     // Store the new setting.
    /// }
    /// # });
    /// ```
    pub fn switch<'u>(
        &'u mut self,
        on: &'u mut bool,
        text: impl Display,
    ) -> Element<'u, 'a, Switch<'u>> {
        let text = self.push_text(text);
        let switch = Switch {
            on,
            text,
            min_width: 0.0,
            min_height: 0.0,
        };
        Element::new(self, switch)
    }
}

impl Element<'_, '_, Switch<'_>> {
    /// Sets the minimum layout and pointer-target width in logical pixels, including any label.
    /// Enlarging a switch without a label centers the track horizontally without resizing it.
    /// A non-positive or non-finite width removes the minimum.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut sync = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.switch(&mut sync, "").min_w(72).min_h(40).aria_label("Sync");
    /// # });
    /// ```
    pub fn min_w(self, width: impl Length) -> Self {
        self.with(|switch| switch.min_width = target_min(width))
    }

    /// Sets the minimum layout and pointer-target height in logical pixels. The track and any
    /// label stay vertically centered without growing. A non-positive or non-finite height
    /// removes the minimum.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut autosave = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.switch(&mut autosave, "Autosave").min_h(40);
    /// # });
    /// ```
    pub fn min_h(self, height: impl Length) -> Self {
        self.with(|switch| switch.min_height = target_min(height))
    }
}

fn target_min(size: impl Length) -> f32 {
    let size = size.px();
    if size.is_finite() { size.max(0.0) } else { 0.0 }
}

impl Widget for Switch<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let id = ui.next_id(Kind::Switch);
        let disabled = ui.disabled;
        let mut response = ui.respond(id);
        let (focused, ring) = ui.take_focus(id, KeySet::ACTIVATE);
        if response.clicked || ui.activated(focused) {
            *self.on = !*self.on;
            response.changed = true;
        }
        let theme = ui.ctx.theme;
        let on = ui.ctx.animate(id, 0, if *self.on { 1.0 } else { 0.0 });
        // Kept only while they move or are on, unlike `animate`.
        let hover = ui.ctx.fade(id, 1, response.hovered && !disabled, 1.0);
        let press = ui.ctx.fade(id, 2, response.pressed && !disabled, 1.0);
        let mut style = Style::row()
            .gap(LABEL_GAP)
            .min_w(self.min_width)
            .min_h(self.min_height)
            .dimmed(&theme, disabled);
        if self.text.is_empty() {
            // An empty label needs no trailing gap and stays centered in a wider hit target.
            style = style.gap(0);
            if self.min_width > TRACK_WIDTH {
                style = style.justify_center();
            }
        }
        let node = ui.open(style, Content::Box);
        if !disabled {
            ui.ctx.widgets.push((id, node));
        }
        let track = ui.leaf(
            // The ring goes around the track, not the label.
            Style::default().w(TRACK_WIDTH).h(20).rounded(10).focus_ring(&theme, ring),
            (0.0, 0.0),
            Content::Switch {
                on,
                hover,
                press,
                thumb: if on >= 1.0 {
                    theme.accent_foreground
                } else {
                    theme.switch_thumb_off.mix(theme.accent_foreground, on)
                },
            },
        );
        if !self.text.is_empty() {
            ui.text_leaf_range(self.text.clone(), theme.font_size, theme.foreground, false);
        }
        ui.ctx.tree.close();
        // Revealing a larger target must show the track and its ring, not just its padding.
        let focus = if self.min_width > 0.0 || self.min_height > 0.0 {
            track
        } else {
            node
        };
        ui.focus_order(id, focus);
        let access = ui.describe(id, node, accesskit::Role::Switch);
        (access.label, access.toggled) = (self.text, Some(*self.on));
        access.disabled = disabled;
        response
    }
}
