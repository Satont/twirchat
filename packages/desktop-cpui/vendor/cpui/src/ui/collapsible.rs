//! Collapsible sections.

use std::fmt::Display;
use std::ops::Range;

use super::{Kind, Response, Ui};
use crate::element::Content;
use crate::id::Id;
use crate::input::KeySet;
use crate::style::Style;

/// Opening and closing sections and dialogs take this many times the theme's motion: they move
/// farther than a hover fades.
pub(super) const REVEAL: f32 = 5.0 / 3.0;

/// Width of the arrow in a section title, in logical pixels.
pub(super) const ARROW: f32 = 10.0;
/// Space between a section's arrow and its title, in logical pixels.
const ARROW_GAP: f32 = 6.0;

/// A collapsible section being declared; created by [`Ui::collapsible`].
///
/// # Examples
///
/// ```
/// # let mut verbose = false;
/// # cpui::doctest::show(move |ui| {
/// ui.collapsible("Advanced").children(|ui| {
///     ui.checkbox(&mut verbose, "Verbose logging");
/// });
/// # });
/// ```
#[must_use = "a collapsible section is declared by `children`"]
pub struct Collapsible<'u, 'a> {
    ui: &'u mut Ui<'a>,
    title: Range<u32>,
    default_open: bool,
    open: Option<&'u mut bool>,
}

impl<'a> Ui<'a> {
    /// A section whose title expands and collapses its content when clicked, or with Space or
    /// Enter while focused. It starts collapsed, and the framework keeps whether it is expanded.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.collapsible("Details").children(|ui| {
    ///     ui.text("Created on 18 November 2026");
    /// });
    /// # });
    /// ```
    pub fn collapsible(&mut self, title: impl Display) -> Collapsible<'_, 'a> {
        let title = self.push_text(title);
        Collapsible {
            ui: self,
            title,
            default_open: false,
            open: None,
        }
    }
}

impl<'u, 'a> Collapsible<'u, 'a> {
    /// Keeps whether the section is expanded in `open` instead: the user's clicks change it, and
    /// so can the app, as to show a field with an error.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut advanced = false;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Show the port").clicked() {
    ///     advanced = true;
    /// }
    /// ui.collapsible("Advanced").open(&mut advanced).children(|ui| {
    ///     ui.text("Port 8080");
    /// });
    /// # });
    /// ```
    pub fn open(mut self, open: &'u mut bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Whether the section starts expanded the first time it appears.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.collapsible("General").default_open(true).children(|ui| {
    ///     ui.text("Shown at first");
    /// });
    /// # });
    /// ```
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// Places the section; `f` declares its content while expanded. Returns the result of `f`,
    /// or `None` while collapsed. The height follows the theme's motion when the section opens or
    /// closes, and `f` still runs until the closing transition has finished.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let shown = ui.collapsible("Logs").children(|ui| {
    ///     ui.text("No errors");
    /// });
    /// ui.text(if shown.is_some() { "Expanded" } else { "Collapsed" });
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        let ui = self.ui;
        let id = ui.next_id(Kind::Collapse);
        let frame = ui.ctx.frames;
        let bound = self.open;
        let mut open = match &bound {
            Some(open) => **open,
            None => {
                let entry = ui.ctx.toggles.entry(id).or_insert((self.default_open, frame));
                entry.1 = frame;
                entry.0
            }
        };
        let response = ui.respond(id);
        let (focused, ring) = ui.take_focus(id, KeySet::ACTIVATE);
        if response.clicked || ui.activated(focused) {
            open = !open;
            if bound.is_none() {
                ui.ctx.toggles.insert(id, (open, frame));
            }
        }
        if let Some(bound) = bound {
            *bound = open;
        }
        let theme = ui.ctx.theme;
        let turn = ui.ctx.animate_slower(id, 0, if open { 1.0 } else { 0.0 }, REVEAL);
        let hover = (ui.ctx).animate(id, 1, if response.hovered { 1.0 } else { 0.0 });
        let disabled = ui.disabled;
        let style = Style::item(&theme, hover).gap(ARROW_GAP);
        let style = style.focus_ring(&theme, ring).dimmed(&theme, disabled);
        // While moving, title and content share a container whose gap eases between zero and the
        // parent's, so nothing jumps at the end.
        let moving = (open || turn > 0.0) && turn < 1.0;
        if moving {
            let parent = ui.ctx.tree.current() as usize;
            let gap = ui.ctx.tree.nodes[parent].style.main_gap();
            ui.open(Style::column().w_fill().gap(gap * turn), Content::Box);
        }
        let node = ui.open(style, Content::Box);
        ui.interactive(id, node);
        ui.nested(id, |ui| {
            ui.disclosure_arrow(ARROW, turn);
            ui.part_of_parent();
            ui.text_leaf_range(self.title.clone(), theme.font_size, theme.foreground, false);
        });
        ui.ctx.tree.close();
        let access = ui.describe(id, node, accesskit::Role::Button);
        (access.label, access.expanded) = (self.title, Some(open));
        let body = Style::column().w_fill().gap(theme.spacing).padding(crate::style::Edges {
            // Under the title, past the arrow.
            left: crate::style::ITEM_PADDING + ARROW + ARROW_GAP,
            ..Default::default()
        });
        let result = ui.revealed(id.with("body"), (open, turn), body, f);
        if moving {
            ui.ctx.tree.close();
        }
        result
    }
}

impl<'a> Ui<'a> {
    /// Declares content that opens and closes with a transition: `f` in a `body` container whose
    /// height follows `turn`, the progress from closed (0) to open (1). Returns the result of
    /// `f`, or `None` once closed.
    ///
    /// Pass a turn animated over [`REVEAL`] times the theme's motion.
    ///
    /// The content is built until the closing height reaches zero, and clipped while moving to
    /// last frame's height times the progress.
    pub(super) fn revealed<R>(
        &mut self,
        id: Id,
        (open, turn): (bool, f32),
        body: Style,
        f: impl FnOnce(&mut Ui<'a>) -> R,
    ) -> Option<R> {
        if !open && turn <= 0.0 {
            return None;
        }
        let moving = self.begin_reveal(id, turn, body);
        let result = self.nested(id, f);
        self.end_reveal(moving);
        Some(result)
    }

    /// Opens the `body` of [`Self::revealed`] for content declared by the caller until
    /// [`Self::end_reveal`], which takes the returned value.
    pub(super) fn begin_reveal(&mut self, id: Id, turn: f32, body: Style) -> bool {
        let moving = turn < 1.0;
        if moving {
            let full = self.ctx.local_rect_of(id).map_or(0.0, |r| r.h);
            let clip = Style::column().w_fill().h(full * turn).overflow_hidden();
            self.open(clip, Content::Box);
        }
        let node = self.open(body, Content::Box);
        self.ctx.widgets.push((id, node));
        moving
    }

    pub(super) fn end_reveal(&mut self, moving: bool) {
        self.ctx.tree.close();
        if moving {
            self.ctx.tree.close();
        }
    }

    /// Makes the widget just declared a part of the one around it: the pointer over it is over
    /// that one, as over an arrow in a title.
    pub(super) fn part_of_parent(&mut self) {
        self.ctx.widgets.pop();
    }

    /// The disclosure arrow: points right at `turn` 0 and down at 1.
    pub(super) fn disclosure_arrow(&mut self, size: f32, turn: f32) -> Response {
        self.chevron(size, turn * std::f32::consts::FRAC_PI_2)
    }

    /// An arrowhead `size` wide, pointing right at `angle` 0 and turning clockwise with it, in
    /// radians.
    pub(super) fn chevron(&mut self, size: f32, angle: f32) -> Response {
        self.canvas(size, size).paint(|p| {
            let (sin, cos) = angle.sin_cos();
            let c = size / 2.0;
            let at = |x: f32, y: f32| (c + x * cos - y * sin, c + x * sin + y * cos);
            let color = p.theme().muted_foreground;
            p.line(at(-2.0, -4.0), at(2.0, 0.0), 1.5, color);
            p.line(at(2.0, 0.0), at(-2.0, 4.0), 1.5, color);
        })
    }
}
