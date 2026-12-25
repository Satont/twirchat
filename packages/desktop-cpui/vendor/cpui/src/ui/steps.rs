//! Steps: the stages of a task done one after another, such as the pages of a wizard.

use std::fmt::{self, Debug, Display, Formatter};
use std::ops::Range;

use super::{Element, IconName, IconSource, Kind, Response, Ui, Widget};
use crate::element::Content;
use crate::style::Style;

/// The space between a step's marker and the line to the next step.
const LINE_GAP: f32 = 4.0;

/// Steps, declared with [`Ui::steps`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.steps(1).children(|steps| {
///     steps.item("Account");
///     steps.item("Profile");
///     steps.item("Review");
/// });
/// # });
/// ```
#[must_use = "steps are declared by `children`"]
pub struct Steps<'u, 'a> {
    ui: &'u mut Ui<'a>,
    current: usize,
    vertical: bool,
}

/// Declares the steps of [`Steps`], passed to the closure of [`Steps::children`].
pub struct StepsUi<'u, 'a> {
    ui: &'u mut Ui<'a>,
    current: usize,
    vertical: bool,
    /// How many steps are declared so far.
    count: usize,
    /// The first node of the last step declared.
    last: Option<usize>,
}

/// One step, declared with [`StepsUi::item`] and set up through [`Element`].
#[derive(Debug)]
pub struct StepItem {
    title: Range<u32>,
    description: Option<Range<u32>>,
    icon: Option<IconSource>,
    failed: bool,
    state: State,
    /// Its place among the steps, from 0.
    index: usize,
    vertical: bool,
}

/// Where a step stands against the current one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Done,
    Current,
    Upcoming,
}

impl Debug for Steps<'_, '_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("Steps")
            .field("current", &self.current)
            .field("vertical", &self.vertical)
            .finish_non_exhaustive()
    }
}

impl Debug for StepsUi<'_, '_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.debug_struct("StepsUi")
            .field("current", &self.current)
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}

impl<'a> Ui<'a> {
    /// The stages of a task done one after another, such as the pages of a wizard or the states
    /// of an order, in a row joined by lines. `current` is the index of the step being done, from
    /// 0: those before it show a check mark, and those after it are muted. Past the last step,
    /// every step is done.
    ///
    /// Screen readers read the steps as a list named "Steps" (translated by the
    /// [locale](crate::Locale)), the current one as the current step, and those done or failed
    /// by their name followed by "done" or "failed".
    ///
    /// Steps in a row take the width they need and are cut off where the row is too narrow for
    /// them: use [`vertical`](Steps::vertical) there.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut page = 0;
    /// # cpui::doctest::show(move |ui| {
    /// ui.steps(page).children(|steps| {
    ///     steps.item("Account");
    ///     steps.item("Profile").description("Name and photo");
    ///     steps.item("Review");
    /// });
    /// if ui.button("Next").disabled(page == 3).clicked() {
    ///     page += 1;
    /// }
    /// # });
    /// ```
    pub fn steps(&mut self, current: usize) -> Steps<'_, 'a> {
        Steps {
            ui: self,
            current,
            vertical: false,
        }
    }
}

impl<'a> Steps<'_, 'a> {
    /// Lays the steps out in a column, each with its description beside it, as for a history
    /// or a narrow sidebar.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.steps(2).vertical().children(|steps| {
    ///     steps.item("Ordered").description("12 May, 09:14");
    ///     steps.item("Shipped").description("13 May, 17:40");
    ///     steps.item("Delivered");
    /// });
    /// # });
    /// ```
    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }

    /// Declares the steps with `f`, returning what it returns.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.steps(0).children(|steps| {
    ///     for name in ["Choose", "Pay", "Confirm"] {
    ///         steps.item(name);
    ///     }
    /// });
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut StepsUi<'_, 'a>) -> R) -> R {
        let Steps {
            ui,
            current,
            vertical,
        } = self;
        let t = ui.ctx.theme;
        let label = ui.push_text(ui.ctx.locale.steps);
        let id = ui.next_id(Kind::Container);
        let style = if vertical {
            Style::column().w_fill()
        } else {
            Style::row().w_fill().items_start().gap(t.spacing)
        };
        let node = ui.open(style, Content::Box);
        let (result, count, last) = ui.nested(id, |ui| {
            let mut steps = StepsUi {
                ui,
                current,
                vertical,
                count: 0,
                last: None,
            };
            let result = f(&mut steps);
            (result, steps.count, steps.last)
        });
        ui.ctx.tree.close();
        // In a column, each step draws the line down to the next: the last has none to draw to.
        if let (true, Some(first)) = (vertical, last) {
            let elements = &ui.ctx.elements[first..];
            if let Some(line) = elements.iter().position(|e| matches!(e, Content::Rule)) {
                ui.ctx.tree.nodes[first + line].style.background = None;
            }
        }
        let access = ui.describe(id, node, accesskit::Role::List);
        (access.label, access.size_of_set) = (label, Some(count));
        result
    }
}

impl<'a> StepsUi<'_, 'a> {
    /// A step named `text`, shown with its number, or a check mark once done.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.steps(1).children(|steps| {
    ///     steps.item("Upload");
    ///     steps.item("Process");
    /// });
    /// # });
    /// ```
    pub fn item(&mut self, text: impl Display) -> Element<'_, 'a, StepItem> {
        let index = self.count;
        self.count += 1;
        let state = match index.cmp(&self.current) {
            std::cmp::Ordering::Less => State::Done,
            std::cmp::Ordering::Equal => State::Current,
            std::cmp::Ordering::Greater => State::Upcoming,
        };
        let t = self.ui.ctx.theme;
        if index > 0 && !self.vertical {
            // The line from the step before, as far down as the middle of the markers.
            let line = if state == State::Upcoming {
                t.border
            } else {
                t.accent
            };
            let size = t.control_height_sm;
            let slot = Style::row().w_fill().min_w(t.spacing * 2.0).h(size).items_center();
            self.ui.open(slot, Content::Box);
            self.ui.leaf(
                Style::default().w_fill().h(1).bg(line),
                (0.0, 0.0),
                Content::Rule,
            );
            self.ui.ctx.tree.close();
        }
        let title = self.ui.push_text(text);
        self.last = Some(self.ui.ctx.tree.nodes.len());
        let step = StepItem {
            title,
            description: None,
            icon: None,
            failed: false,
            state,
            index,
            vertical: self.vertical,
        };
        Element::new(&mut *self.ui, step)
    }
}

impl Element<'_, '_, StepItem> {
    /// Muted text under the step's name, such as what it asks for or when it was done.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.steps(0).children(|steps| {
    ///     steps.item("Verify").description("We sent a code to your email");
    ///     steps.item("Done");
    /// });
    /// # });
    /// ```
    pub fn description(mut self, text: impl Display) -> Self {
        let range = self.ui.push_text(text);
        self.spec().description = Some(range);
        self
    }

    /// An icon in place of the step's number, or of its check mark once done.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// ui.steps(1).children(|steps| {
    ///     steps.item("Sign in").icon(IconName::User);
    ///     steps.item("Pay").icon(IconName::CreditCard);
    /// });
    /// # });
    /// ```
    pub fn icon(self, icon: impl Into<IconSource>) -> Self {
        self.with(|step| step.icon = Some(icon.into()))
    }

    /// Marks the step as failed, in the danger color with a cross, as when a payment is declined
    /// on the current step.
    ///
    /// # Examples
    ///
    /// ```
    /// # let declined = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.steps(1).children(|steps| {
    ///     steps.item("Cart");
    ///     steps.item("Payment").failed(declined);
    ///     steps.item("Confirmation");
    /// });
    /// # });
    /// ```
    pub fn failed(self, failed: bool) -> Self {
        self.with(|step| step.failed = failed)
    }
}

impl Widget for StepItem {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let StepItem {
            title,
            description,
            icon,
            failed,
            state,
            index,
            vertical,
        } = self;
        let t = ui.ctx.theme;
        let id = ui.next_id(Kind::Row);
        let response = ui.respond(id);
        let size = t.control_height_sm;
        // What the marker is filled with, what is drawn on it, and the color of the name.
        let (fill, on_fill, name_color) = match (failed, state) {
            (true, _) => (Some(t.danger), t.danger_foreground, t.danger),
            (false, State::Upcoming) => (None, t.muted_foreground, t.muted_foreground),
            (false, _) => (Some(t.accent), t.accent_foreground, t.foreground),
        };
        let style = Style::row().items_start().gap(t.spacing);
        let style = if vertical { style.w_fill() } else { style };
        let node = ui.open(style, Content::Box);
        ui.decoration(id, node);
        if vertical {
            // The line down to the next step, from under the marker to the bottom of the step,
            // whose text keeps the steps apart.
            let line = if state == State::Done {
                t.accent
            } else {
                t.border
            };
            let rule = Style::default()
                .absolute()
                .left((size / 2.0).floor())
                .top(size + LINE_GAP)
                .bottom(LINE_GAP)
                .w(1)
                .bg(line);
            ui.leaf(rule, (0.0, 0.0), Content::Rule);
        }
        ui.nested(id, |ui| {
            // The circle: filled once reached, holding the icon, or else a check mark once done,
            // a cross once failed, or the number.
            let marker = Style::row().size(size, size).center().rounded(size / 2.0);
            let marker = match fill {
                Some(fill) => marker.bg(fill),
                None => marker.border(1, t.border),
            };
            ui.open(marker, Content::Box);
            let glyph = t.font_size_sm + 2.0;
            match (icon.as_ref(), failed, state) {
                (Some(icon), ..) => {
                    ui.icon_slot(icon, glyph, on_fill);
                }
                (None, true, _) => {
                    ui.icon_leaf(IconName::Close, glyph, on_fill);
                }
                (None, false, State::Done) => {
                    ui.icon_leaf(IconName::Check, glyph, on_fill);
                }
                (None, false, _) => {
                    ui.text_leaf(index + 1, t.font_size_sm, on_fill, true);
                }
            }
            ui.ctx.tree.close();
            let text = Style::column();
            let text = if vertical {
                text.w_fill().pb(t.spacing * 2.0)
            } else {
                text
            };
            ui.open(text, Content::Box);
            // The name level with the middle of the marker, so that names line up across a row
            // whether or not a step has a description.
            ui.open(Style::row().h(size).items_center(), Content::Box);
            (ui.text_from(title.clone()).text_color(name_color))
                .when(state == State::Current, |name| name.font_medium());
            ui.ctx.tree.close();
            if let Some(description) = description.clone() {
                (ui.text_from(description).text_sm().muted()).when(vertical, |text| text.w_fill());
            }
            ui.ctx.tree.close();
        });
        ui.ctx.tree.close();
        let pattern = match (failed, state) {
            (true, _) => Some(ui.ctx.locale.step_failed),
            (false, State::Done) => Some(ui.ctx.locale.step_done),
            _ => None,
        };
        let name = match pattern {
            Some(pattern) => ui.push_step_name(pattern, title),
            None => title,
        };
        let access = ui.describe(id, node, accesskit::Role::ListItem);
        (access.label, access.position_in_set) = (name, Some(index));
        access.speaks = true;
        if let Some(description) = description {
            access.description = description;
        }
        if state == State::Current {
            access.current = Some(accesskit::AriaCurrent::Step);
        }
        response
    }
}

impl Ui<'_> {
    /// A step's name for assistive technology: `pattern` with its `title` at `{step}`.
    fn push_step_name(&mut self, pattern: &str, title: Range<u32>) -> Range<u32> {
        let strings = &mut self.ctx.strings;
        let start = strings.len();
        let (before, after) = pattern.split_once("{step}").unwrap_or(("", pattern));
        strings.push_str(before);
        // The title is in `strings` already: copy it one character at a time, without allocating.
        let mut at = title.start as usize;
        while let Some(ch) = strings[..title.end as usize][at..].chars().next() {
            strings.push(ch);
            at += ch.len_utf8();
        }
        strings.push_str(after);
        start as u32..strings.len() as u32
    }
}
