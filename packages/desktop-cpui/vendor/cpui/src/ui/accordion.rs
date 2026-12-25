//! Accordions: sections under one another, one open at a time unless told otherwise.

use std::fmt::Display;
use std::ops::Range;

use super::collapsible::{ARROW, REVEAL};
use super::{Kind, Ui};
use crate::element::Content;
use crate::id::Id;
use crate::input::{Key, KeySet};
use crate::style::{Edges, ITEM_PADDING, Style};

/// An accordion being declared; created by [`Ui::accordion`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.accordion().children(|a| {
///     a.item("Is it free?").children(|ui| {
///         ui.text("Yes, under the Apache 2.0 license.");
///     });
///     a.item("Which platforms?").children(|ui| {
///         ui.text("macOS, Windows and Linux.");
///     });
/// });
/// # });
/// ```
#[must_use = "an accordion is declared by `children`"]
pub struct Accordion<'u, 'a> {
    ui: &'u mut Ui<'a>,
    multiple: bool,
    value: Option<&'u mut Option<usize>>,
    default_open: Option<usize>,
}

impl<'a> Ui<'a> {
    /// A list of sections, each a title that shows or hides its content when clicked, or with
    /// Space or Enter while focused. Opening one closes the one that was open; clicking the open
    /// one closes it. All start closed, and the framework keeps which is open.
    ///
    /// Up and Down move between the titles, Home and End go to the first and the last. For one
    /// section on its own, use [`Ui::collapsible`].
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.accordion().children(|a| {
    ///     a.item("Shipping").children(|ui| {
    ///         ui.text("Three to five working days.");
    ///     });
    ///     a.item("Returns").children(|ui| {
    ///         ui.text("Within 30 days.");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn accordion(&mut self) -> Accordion<'_, 'a> {
        Accordion {
            ui: self,
            multiple: false,
            value: None,
            default_open: None,
        }
    }
}

impl<'u, 'a> Accordion<'u, 'a> {
    /// Lets several sections be open at once: each opens and closes on its own.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.accordion().multiple().children(|a| {
    ///     a.item("Appearance").children(|ui| {
    ///         ui.text("Follows the system.");
    ///     });
    ///     a.item("Language").children(|ui| {
    ///         ui.text("English");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn multiple(mut self) -> Self {
        self.multiple = true;
        self
    }

    /// Keeps which section is open in `value`, as its position from 0, or `None` for none: the
    /// application can read it and set it. Without this the framework keeps it. It has no effect
    /// when several sections may be open.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut open = Some(1);
    /// # cpui::doctest::show(move |ui| {
    /// ui.accordion().value(&mut open).children(|a| {
    ///     a.item("Account").children(|ui| {
    ///         ui.text("Signed in");
    ///     });
    ///     a.item("Billing").children(|ui| {
    ///         ui.text("No invoices yet");
    ///     });
    /// });
    /// if ui.button("Close all").clicked() {
    ///     open = None;
    /// }
    /// # });
    /// ```
    pub fn value(mut self, value: &'u mut Option<usize>) -> Self {
        self.value = Some(value);
        self
    }

    /// The section that is open the first time the accordion appears, as its position from 0.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.accordion().default_open(0).children(|a| {
    ///     a.item("Overview").children(|ui| {
    ///         ui.text("Shown at first");
    ///     });
    ///     a.item("Details").children(|ui| {
    ///         ui.text("Closed at first");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn default_open(mut self, index: usize) -> Self {
        self.default_open = Some(index);
        self
    }

    /// Places the accordion; `f` declares its sections with [`AccordionUi::item`]. Returns the
    /// result of `f`.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let count = ui.accordion().children(|a| {
    ///     a.item("First").children(|ui| {
    ///         ui.text("One");
    ///     });
    ///     a.item("Second").children(|ui| {
    ///         ui.text("Two");
    ///     });
    ///     2
    /// });
    /// ui.text(format_args!("{count} sections"));
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut AccordionUi<'_, 'a>) -> R) -> R {
        let Accordion {
            ui,
            multiple,
            value,
            default_open,
        } = self;
        let group = ui.next_id(Kind::Accordion);
        let kept = ui.local((group, "open"), || default_open);
        let before = match &value {
            Some(value) => **value,
            None => kept,
        };
        let node = ui.open(Style::column().w_fill(), Content::Box);
        let (result, open, count, focused) = ui.nested(group, |ui| {
            let mut sections = AccordionUi {
                ui,
                multiple,
                default_open,
                open: before,
                count: 0,
                focused: None,
            };
            let result = f(&mut sections);
            (result, sections.open, sections.count, sections.focused)
        });
        ui.ctx.tree.close();
        ui.describe(group, node, accesskit::Role::Group);
        if open != before {
            match value {
                Some(value) => *value = open,
                None => ui.local_mut((group, "open"), || default_open, |kept| *kept = open),
            }
        }
        // Arrows move between the titles, stopping at the ends.
        if let Some(at) = focused {
            let mut to = at;
            for &key in ui.ctx.input.widget_keys() {
                to = match key {
                    Key::Up => to.saturating_sub(1),
                    Key::Down => (to + 1).min(count - 1),
                    Key::Home => 0,
                    Key::End => count - 1,
                    _ => to,
                };
            }
            if to != at {
                let ctx = &mut *ui.ctx;
                ctx.focus = Some(header_id(group, to));
                (ctx.focus_visible, ctx.reveal_focus) = (true, true);
            }
        }
        result
    }
}

/// The id of the title of section `index` of the accordion `group`.
fn header_id(group: Id, index: usize) -> Id {
    group.with((Kind::Collapse as u8, index as u32))
}

/// Declares the sections of an accordion; passed to the closure of [`Accordion::children`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.accordion().children(|a| {
///     for (question, answer) in [("Why?", "Because."), ("How?", "Like this.")] {
///         a.item(question).children(|ui| {
///             ui.text(answer);
///         });
///     }
/// });
/// # });
/// ```
pub struct AccordionUi<'t, 'a> {
    ui: &'t mut Ui<'a>,
    multiple: bool,
    default_open: Option<usize>,
    /// The open section, unless several may be open.
    open: Option<usize>,
    /// Sections declared so far.
    count: usize,
    /// The section whose title has the keyboard focus.
    focused: Option<usize>,
}

impl<'a> AccordionUi<'_, 'a> {
    /// A section titled `title`, closed unless it is the open one.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.accordion().children(|a| {
    ///     a.item("Notes").children(|ui| {
    ///         ui.text("Nothing yet");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn item<'s>(&'s mut self, title: impl Display) -> AccordionItem<'s, 'a> {
        let title = self.ui.push_text(title);
        let ui: &'s mut Ui<'a> = &mut *self.ui;
        AccordionItem {
            ui,
            title,
            multiple: self.multiple,
            default_open: self.default_open,
            open: &mut self.open,
            count: &mut self.count,
            focused: &mut self.focused,
        }
    }
}

/// A section of an accordion being declared; created by [`AccordionUi::item`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.accordion().children(|a| {
///     let shown = a.item("Logs").children(|ui| {
///         ui.text("No errors");
///     });
///     let _ = shown.is_some();
/// });
/// # });
/// ```
#[must_use = "a section is declared by `children`"]
pub struct AccordionItem<'s, 'a> {
    ui: &'s mut Ui<'a>,
    title: Range<u32>,
    multiple: bool,
    default_open: Option<usize>,
    open: &'s mut Option<usize>,
    count: &'s mut usize,
    focused: &'s mut Option<usize>,
}

impl<'a> AccordionItem<'_, 'a> {
    /// Places the section; `f` declares its content while open. Returns the result of `f`, or
    /// `None` while closed. The height follows the theme's motion when the section opens or
    /// closes, and `f` still runs until the closing transition has finished.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.accordion().default_open(0).children(|a| {
    ///     let lines = a.item("Summary").children(|ui| {
    ///         ui.text("All good");
    ///         1
    ///     });
    ///     assert!(lines.is_none() || lines == Some(1));
    /// });
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        let ui = self.ui;
        let index = *self.count;
        *self.count += 1;
        let id = ui.next_id(Kind::Collapse);
        let frame = ui.ctx.frames;
        let mut open = match self.multiple {
            true => {
                let starts = self.default_open == Some(index);
                let entry = ui.ctx.toggles.entry(id).or_insert((starts, frame));
                entry.1 = frame;
                entry.0
            }
            false => *self.open == Some(index),
        };
        let response = ui.respond(id);
        let keys = KeySet::ACTIVATE.union(KeySet::of(&[Key::Up, Key::Down, Key::Home, Key::End]));
        let (focused, ring) = ui.take_focus(id, keys);
        if focused {
            *self.focused = Some(index);
        }
        if response.clicked || ui.activated(focused) {
            open = !open;
            match self.multiple {
                true => {
                    ui.ctx.toggles.insert(id, (open, frame));
                }
                false => *self.open = open.then_some(index),
            }
        }
        let theme = ui.ctx.theme;
        let turn = ui.ctx.animate_slower(id, 0, if open { 1.0 } else { 0.0 }, REVEAL);
        let hover = (ui.ctx).animate(id, 1, if response.hovered { 1.0 } else { 0.0 });
        // A line between sections, none above the first.
        if index > 0 {
            ui.separator();
        }
        let disabled = ui.disabled;
        // The title floats between the lines, so that its hover fill is rounded on all sides.
        ui.open(Style::column().w_fill().py(4), Content::Box);
        let style = Style::item(&theme, hover);
        let style = style.focus_ring(&theme, ring).dimmed(&theme, disabled);
        let node = ui.open(style, Content::Box);
        ui.interactive(id, node);
        ui.nested(id, |ui| {
            ui.text_from(self.title.clone()).font_medium().truncate().w_fill();
            // Points down while closed and up while open.
            ui.chevron(
                ARROW,
                std::f32::consts::FRAC_PI_2 + turn * std::f32::consts::PI,
            );
            ui.part_of_parent();
        });
        ui.ctx.tree.close();
        ui.ctx.tree.close();
        let access = ui.describe(id, node, accesskit::Role::Button);
        (access.label, access.expanded) = (self.title, Some(open));
        let body = Style::column().w_fill().gap(theme.spacing).padding(Edges {
            // In line with the title.
            left: ITEM_PADDING,
            right: ITEM_PADDING,
            top: 0.0,
            bottom: 10.0,
        });
        ui.revealed(id.with("body"), (open, turn), body, f)
    }
}
