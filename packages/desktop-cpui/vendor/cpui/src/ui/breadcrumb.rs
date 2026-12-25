//! Breadcrumb: the path to the current page, whose parts lead back up it.

use std::fmt::{self, Debug, Display, Formatter};
use std::ops::Range;

use cpui_render::Color;

use super::{Element, IconName, IconSource, Kind, Response, Size, Ui, Widget};
use crate::element::Content;
use crate::input::KeySet;
use crate::style::Style;
use crate::theme::Theme;

/// The space either side of a part's text, as a link button has.
const PAD: f32 = 2.0;

/// A breadcrumb, declared with [`Ui::breadcrumb`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.breadcrumb().children(|path| {
///     path.item("Home");
///     path.item("Settings");
///     path.current("Appearance");
/// });
/// # });
/// ```
#[must_use = "a breadcrumb is declared by `children`"]
pub struct Breadcrumb<'u, 'a> {
    ui: &'u mut Ui<'a>,
}

/// Declares the parts of a [`Breadcrumb`], passed to the closure of [`Breadcrumb::children`].
pub struct BreadcrumbUi<'u, 'a> {
    ui: &'u mut Ui<'a>,
    started: bool,
}

/// One part of a breadcrumb, declared with [`BreadcrumbUi::item`] or [`BreadcrumbUi::current`]
/// and set up through [`Element`].
#[derive(Debug)]
pub struct BreadcrumbItem {
    text: Range<u32>,
    icon: Option<IconSource>,
    current: bool,
    /// Whether a part comes before it, which a divider then separates.
    divided: bool,
}

impl Debug for Breadcrumb<'_, '_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("Breadcrumb").finish_non_exhaustive()
    }
}

impl Debug for BreadcrumbUi<'_, '_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("BreadcrumbUi").finish_non_exhaustive()
    }
}

impl<'a> Ui<'a> {
    /// The path to the page shown, as a row of parts divided by chevrons: each [`item`] is a
    /// link back up the path and the [`current`] one, last, is the page itself. Screen readers
    /// read it as a navigation landmark named "Breadcrumb" (translated by the
    /// [locale](crate::Locale)), and the current part as the current page.
    ///
    /// A path too long for its place wraps onto another line.
    ///
    /// [`item`]: BreadcrumbUi::item
    /// [`current`]: BreadcrumbUi::current
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut folder = vec!["Home", "Projects", "CPUI"];
    /// # cpui::doctest::show(move |ui| {
    /// ui.breadcrumb().children(|path| {
    ///     let last = folder.len() - 1;
    ///     let mut up = None;
    ///     for (i, name) in folder.iter().enumerate() {
    ///         if i == last {
    ///             path.current(name);
    ///         } else if path.item(name).clicked() {
    ///             up = Some(i);
    ///         }
    ///     }
    ///     if let Some(i) = up {
    ///         folder.truncate(i + 1);
    ///     }
    /// });
    /// # });
    /// ```
    pub fn breadcrumb(&mut self) -> Breadcrumb<'_, 'a> {
        Breadcrumb { ui: self }
    }
}

impl<'a> Breadcrumb<'_, 'a> {
    /// Declares the parts with `f`, returning what it returns.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let home = ui.breadcrumb().children(|path| {
    ///     let home = path.item("Home").clicked();
    ///     path.current("Inbox");
    ///     home
    /// });
    /// if home {
    ///     // Go to the home page.
    /// }
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut BreadcrumbUi<'_, 'a>) -> R) -> R {
        let ui = self.ui;
        let t = ui.ctx.theme;
        let name = ui.ctx.locale.breadcrumb;
        let label = ui.push_text(name);
        let id = ui.next_id(Kind::Container);
        let style = Style::row().flex_wrap().items_center().gap(t.spacing * 0.5);
        let node = ui.open(style, Content::Box);
        let result = ui.nested(id, |ui| f(&mut BreadcrumbUi { ui, started: false }));
        ui.ctx.tree.close();
        ui.describe(id, node, accesskit::Role::Navigation).label = label;
        result
    }
}

impl<'a> BreadcrumbUi<'_, 'a> {
    /// A part that leads back up the path: a link, muted until the pointer is over it, that
    /// reports [`clicked`](Element::clicked) for a click, or Space or Enter while focused.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.breadcrumb().children(|path| {
    ///     if path.item("Home").clicked() {
    ///         // Go to the home page.
    ///     }
    ///     path.current("Inbox");
    /// });
    /// # });
    /// ```
    pub fn item(&mut self, text: impl Display) -> Element<'_, 'a, BreadcrumbItem> {
        self.part(text, false)
    }

    /// The page the path leads to: plain text, not a link, that screen readers read as the
    /// current page. It comes last.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.breadcrumb().children(|path| {
    ///     path.item("Home");
    ///     path.current("Inbox");
    /// });
    /// # });
    /// ```
    pub fn current(&mut self, text: impl Display) -> Element<'_, 'a, BreadcrumbItem> {
        self.part(text, true)
    }

    fn part(&mut self, text: impl Display, current: bool) -> Element<'_, 'a, BreadcrumbItem> {
        let text = self.ui.push_text(text);
        let divided = std::mem::replace(&mut self.started, true);
        let part = BreadcrumbItem {
            text,
            icon: None,
            current,
            divided,
        };
        Element::new(&mut *self.ui, part)
    }
}

impl Element<'_, '_, BreadcrumbItem> {
    /// An icon before the text, such as a house for the first part.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// ui.breadcrumb().children(|path| {
    ///     path.item("Home").icon(IconName::Home);
    ///     path.current("Inbox");
    /// });
    /// # });
    /// ```
    pub fn icon(self, icon: impl Into<IconSource>) -> Self {
        self.with(|i| i.icon = Some(icon.into()))
    }
}

impl Widget for BreadcrumbItem {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let BreadcrumbItem {
            text,
            icon,
            current,
            divided,
        } = self;
        let t = ui.ctx.theme;
        // As tall as a small control, so that a link is as easy to hit as a small button.
        let height = Size::Small.height(&t);
        if divided {
            ui.icon_leaf(IconName::ChevronRight, t.font_size_sm, t.muted_foreground);
        }
        let id = ui.next_id(Kind::Button);
        let disabled = ui.disabled;
        let mut response = ui.respond(id);
        if current {
            let node = ui.open(part(&t, height), Content::Box);
            ui.icon_and_text(icon.as_ref(), text.clone(), t.foreground);
            ui.ctx.tree.close();
            let access = ui.describe(id, node, accesskit::Role::Label);
            access.label = text;
            access.current = Some(accesskit::AriaCurrent::Page);
            return response;
        }
        let (focused, ring) = ui.take_focus(id, KeySet::ACTIVATE);
        if ui.activated(focused) {
            response.activate();
        }
        let hover = ui.ctx.animate(id, 0, if response.hovered { 1.0 } else { 0.0 });
        let color = t.muted_foreground.mix(t.foreground, hover);
        let style = part(&t, height).rounded(t.radius_sm).focus_ring(&t, ring).dimmed(&t, disabled);
        let node = ui.open(style, Content::Box);
        ui.interactive(id, node);
        ui.icon_and_text(icon.as_ref(), text.clone(), color);
        ui.ctx.tree.close();
        let access = ui.describe(id, node, accesskit::Role::Link);
        (access.label, access.disabled) = (text, disabled);
        response
    }
}

/// The box of a part: a row as tall as a small control, with the icon and the text apart.
fn part(t: &Theme, height: f32) -> Style {
    Style::row().h(height).px(PAD).gap(t.spacing * 0.75)
}

impl Ui<'_> {
    /// The icon, if any, and the text of a part, in `color`.
    fn icon_and_text(&mut self, icon: Option<&IconSource>, text: Range<u32>, color: Color) {
        let size = self.ctx.theme.font_size_sm;
        if let Some(icon) = icon {
            self.icon_slot(icon, size + 2.0, color);
        }
        self.text_leaf_range(text, size, color, false);
    }
}
