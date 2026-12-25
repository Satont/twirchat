use std::fmt::Display;

use accesskit::Role;
use cpui_render::{Color, Font, FontKind, FontWeight};

use super::{Element, Kind, Response, TextSpec, Ui, Widget};
use crate::id::Id;
use crate::input::CursorIcon;
use crate::style::{Align, Length, Sizing};

/// The font settings a container gives the text inside, which a text sets over.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct InheritedFont {
    pub(crate) weight: Option<FontWeight>,
    pub(crate) italic: Option<bool>,
    pub(crate) kind: Option<FontKind>,
}

impl InheritedFont {
    /// What `self` sets, and what `outer` sets where it does not.
    pub(crate) fn over(self, outer: InheritedFont) -> InheritedFont {
        InheritedFont {
            weight: self.weight.or(outer.weight),
            italic: self.italic.or(outer.italic),
            kind: self.kind.or(outer.kind),
        }
    }
}

/// A piece of text, declared with [`Ui::text`], [`Ui::heading`] or [`Ui::title`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let danger = ui.theme().danger;
/// ui.text("Insufficient balance").font_bold().text_color(danger);
/// ui.text("Order 20261118").mono().selectable();
/// ui.text("Shortened when it does not fit on one line").truncate().muted();
/// # });
/// ```
#[derive(Debug)]
pub struct Text {
    id: Id,
    spec: TextSpec,
    heading: bool,
    selectable: bool,
    track_rect: bool,
    interactive: bool,
}

impl<'a> Ui<'a> {
    /// A piece of text, wrapping to its container's width in the inherited color and size.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Regular text");
    /// ui.text("Secondary note").muted().text_sm();
    /// ui.text(format_args!("{} items", 12));
    /// # });
    /// ```
    pub fn text(&mut self, text: impl Display) -> Element<'_, 'a, Text> {
        let line_height = self.line_height;
        self.widget_text(text).with(|t| t.spec.line_height = line_height)
    }

    /// Text in a widget's own style: without the line height of the containers around it.
    pub(crate) fn widget_text(&mut self, text: impl Display) -> Element<'_, 'a, Text> {
        let text = self.push_text(text);
        self.text_from(text)
    }

    pub(crate) fn text_from(&mut self, text: std::ops::Range<u32>) -> Element<'_, 'a, Text> {
        let id = self.next_id(Kind::Text);
        let theme = &self.ctx.theme;
        let mut font = Font::ui(self.text_size.unwrap_or(theme.font_size));
        font.tabular_nums = self.tabular_nums;
        let inherited = self.font;
        font.weight = inherited.weight.unwrap_or(font.weight);
        font.italic = inherited.italic.unwrap_or(false);
        font.kind = inherited.kind.unwrap_or(font.kind);
        let spec = TextSpec {
            text,
            font,
            color: self.text_color.unwrap_or(theme.foreground),
            wrap: !self.single_line,
            line_clamp: None,
            shrink: true,
            line_height: None,
            align: Align::Start,
            width: Sizing::Fit,
        };
        let text = Text {
            id,
            spec,
            heading: false,
            selectable: false,
            track_rect: false,
            interactive: false,
        };
        Element::new(self, text)
    }

    /// A bold heading in the theme's heading size.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.heading("Account");
    /// ui.text("Manage sign-in methods and passwords.");
    /// # });
    /// ```
    pub fn heading(&mut self, text: impl Display) -> Element<'_, 'a, Text> {
        let text = self.push_text(text);
        self.heading_from(text)
    }

    pub(crate) fn heading_from(&mut self, text: std::ops::Range<u32>) -> Element<'_, 'a, Text> {
        let size = self.ctx.theme.font_size_heading;
        self.bold_heading(text, size)
    }

    fn bold_heading(&mut self, text: std::ops::Range<u32>, size: f32) -> Element<'_, 'a, Text> {
        let color = self.ctx.theme.foreground;
        self.text_from(text)
            .text_px(size)
            .text_color(color)
            .font(FontKind::Ui)
            .not_italic()
            .font_bold()
            .with(|t| t.heading = true)
    }

    /// A bold title in the theme's title size.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.title("Settings");
    /// # });
    /// ```
    pub fn title(&mut self, text: impl Display) -> Element<'_, 'a, Text> {
        let text = self.push_text(text);
        let size = self.ctx.theme.font_size_title;
        self.bold_heading(text, size)
    }
}

impl Element<'_, '_, Text> {
    /// The font size in logical pixels, at a text scale of 1: it grows with the window's text
    /// size as the theme's sizes do ([`Theme::text_size`](crate::Theme::text_size)).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Large text").text_size(20);
    /// # });
    /// ```
    pub fn text_size(self, size: impl Length) -> Self {
        let size = self.ui.ctx.theme.text_size(size);
        self.text_px(size)
    }

    /// The font size, already at the window's text size, such as a theme's.
    pub(crate) fn text_px(self, size: f32) -> Self {
        self.with(|t| t.spec.font.size = size)
    }

    /// The theme's small font size.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("PNG and JPG only").text_sm().muted();
    /// # });
    /// ```
    pub fn text_sm(self) -> Self {
        let small = self.ui.ctx.theme.font_size_sm;
        self.text_px(small)
    }

    /// The height of each line in logical pixels, with the glyphs centered in it. One line is
    /// this tall, and wrapped text this many times its number of lines.
    ///
    /// Without it, a line is as tall as the font and wrapped lines leave room between them.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("A paragraph whose lines are 20 pixels apart.").line_height(20);
    /// # });
    /// ```
    pub fn line_height(self, height: impl Length) -> Self {
        // Grows with the text, so that lines do not overlap.
        let height = height.px() * self.ui.ctx.theme.text_scale;
        self.with(|t| t.spec.line_height = Some(height))
    }

    /// Sets extra spacing between text units in logical pixels at a text scale of 1.
    /// Positive values open up the text. Negative values tighten it, limited to half the narrower
    /// unit's advance at each gap. Spacing follows the window's text scale. It is not added at
    /// either end of a line, and connected letters stay joined.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.heading("PROJECT STATUS").letter_spacing(1);
    /// # });
    /// ```
    pub fn letter_spacing(self, spacing: impl Length) -> Self {
        let spacing = spacing.px() * self.ui.ctx.theme.text_scale;
        self.with(|text| text.spec.font = text.spec.font.letter_spacing(spacing))
    }

    /// The text color.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let danger = ui.theme().danger;
    /// ui.text("Incorrect password").text_color(danger);
    /// # });
    /// ```
    pub fn text_color(self, color: Color) -> Self {
        self.with(|t| t.spec.color = color)
    }

    /// The secondary text color ([`Theme::muted_foreground`](crate::Theme::muted_foreground)).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Last synced 5 minutes ago").muted();
    /// # });
    /// ```
    pub fn muted(self) -> Self {
        let muted = self.ui.ctx.theme.muted_foreground;
        self.text_color(muted)
    }

    /// The weight of the strokes, from the font's own weights; a font without a heavier one gets
    /// wider strokes.
    ///
    /// Weights are distances from the regular weight of the app's fonts, which is
    /// [`FontWeight::NORMAL`] unless [`Options::fonts`](crate::Options::fonts) sets another.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::FontWeight;
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Total").font_weight(FontWeight::MEDIUM);
    /// ui.text("Total").font_weight(FontWeight(650));
    /// # });
    /// ```
    pub fn font_weight(self, weight: FontWeight) -> Self {
        self.with(|t| t.spec.font.weight = weight)
    }

    /// Weight 100 ([`FontWeight::THIN`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Hairline").font_thin();
    /// # });
    /// ```
    pub fn font_thin(self) -> Self {
        self.font_weight(FontWeight::THIN)
    }

    /// Weight 200 ([`FontWeight::EXTRA_LIGHT`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Extra light").font_extralight();
    /// # });
    /// ```
    pub fn font_extralight(self) -> Self {
        self.font_weight(FontWeight::EXTRA_LIGHT)
    }

    /// Weight 300 ([`FontWeight::LIGHT`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Light").font_light();
    /// # });
    /// ```
    pub fn font_light(self) -> Self {
        self.font_weight(FontWeight::LIGHT)
    }

    /// Weight 400 ([`FontWeight::NORMAL`]). Text is regular unless told otherwise; this undoes a
    /// heavier weight.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Regular").font_normal();
    /// # });
    /// ```
    pub fn font_normal(self) -> Self {
        self.font_weight(FontWeight::NORMAL)
    }

    /// Weight 500 ([`FontWeight::MEDIUM`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Medium").font_medium();
    /// # });
    /// ```
    pub fn font_medium(self) -> Self {
        self.font_weight(FontWeight::MEDIUM)
    }

    /// Weight 600 ([`FontWeight::SEMIBOLD`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Semibold").font_semibold();
    /// # });
    /// ```
    pub fn font_semibold(self) -> Self {
        self.font_weight(FontWeight::SEMIBOLD)
    }

    /// Weight 700 ([`FontWeight::BOLD`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Bold").font_bold();
    /// # });
    /// ```
    pub fn font_bold(self) -> Self {
        self.font_weight(FontWeight::BOLD)
    }

    /// Weight 800 ([`FontWeight::EXTRA_BOLD`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Extra bold").font_extrabold();
    /// # });
    /// ```
    pub fn font_extrabold(self) -> Self {
        self.font_weight(FontWeight::EXTRA_BOLD)
    }

    /// Weight 900 ([`FontWeight::BLACK`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Black").font_black();
    /// # });
    /// ```
    pub fn font_black(self) -> Self {
        self.font_weight(FontWeight::BLACK)
    }

    /// Italic.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Italic").italic();
    /// # });
    /// ```
    pub fn italic(self) -> Self {
        self.with(|t| t.spec.font.italic = true)
    }

    /// Upright, in place of the italic a container around gives.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().italic().children(|ui| {
    ///     ui.text("A quotation");
    ///     ui.text("Its source").not_italic();
    /// });
    /// # });
    /// ```
    pub fn not_italic(self) -> Self {
        self.with(|t| t.spec.font.italic = false)
    }

    /// Monospaced font; short for `.font(FontKind::Mono)`.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("let x = 42;").mono();
    /// # });
    /// ```
    pub fn mono(self) -> Self {
        self.font(FontKind::Mono)
    }

    /// The font to draw with: a built-in kind, or a stack registered with
    /// [`Options::fonts`](crate::Options::fonts).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::FontKind;
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("∑ aᵢ ≤ ∫ f(x) dx").font(FontKind::Math);
    /// # });
    /// ```
    pub fn font(self, font: FontKind) -> Self {
        self.with(|t| t.spec.font.kind = font)
    }

    /// Whether digits have one width, so that numbers line up in columns and keep their place as
    /// they change, as in a timer or a table. Fonts without tabular figures keep their digits.
    /// `false` keeps the font's own digits, also where a container around it gives them one
    /// width.
    ///
    /// # Examples
    ///
    /// ```
    /// # let seconds = 125;
    /// # cpui::doctest::show(move |ui| {
    /// ui.text(format_args!("{}:{:02}", seconds / 60, seconds % 60)).tabular_nums(true);
    /// # });
    /// ```
    pub fn tabular_nums(self, tabular: bool) -> Self {
        self.with(|t| t.spec.font.tabular_nums = tabular)
    }

    /// The horizontal alignment of each line: start (default), center or end.
    ///
    /// It matters only when the widget is wider than its text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Align;
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(240).children(|ui| {
    ///     ui.text("A long paragraph, centered line by line").text_align(Align::Center);
    /// });
    /// # });
    /// ```
    pub fn text_align(self, align: Align) -> Self {
        self.with(|t| t.spec.align = align)
    }

    /// Lets the user select and copy the text.
    ///
    /// Dragging selects, a double click selects a word and a triple click everything. A right click
    /// opens a menu with copy and select all, unless the app gives the text a
    /// [context menu](Ui::context_menu) of its own.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Order 20261118-0042").selectable();
    /// # });
    /// ```
    pub fn selectable(self) -> Self {
        self.with(|t| t.selectable = true)
    }

    /// One line, shortened with an ellipsis when it does not fit.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w(120).children(|ui| {
    ///     ui.text("Ends with an ellipsis when it does not fit").truncate();
    /// });
    /// # });
    /// ```
    pub fn truncate(self) -> Self {
        self.with(|t| t.spec.wrap = false)
    }

    /// Wraps to at most `lines` lines, the last ending with an ellipsis when the text goes on. The
    /// text still narrows only to its longest word; for one line that may shrink to its ellipsis,
    /// use [`truncate`](Self::truncate).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(200).children(|ui| {
    ///     let body = "The build finished in 4 minutes. Two tests were skipped, and the report \
    ///         is ready to download from the artifacts page.";
    ///     ui.text(body).line_clamp(2);
    /// });
    /// # });
    /// ```
    pub fn line_clamp(self, lines: u32) -> Self {
        self.with(|t| (t.spec.wrap, t.spec.line_clamp) = (true, Some(lines.max(1))))
    }

    /// The width; a plain length is a fixed width.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.text("Name").w(80);
    /// # });
    /// ```
    pub fn w(self, width: impl Into<Sizing>) -> Self {
        let width = width.into();
        self.with(|t| t.spec.width = width)
    }

    /// Takes the remaining width.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w_fill().gap(8).children(|ui| {
    ///     ui.text("/Users/me/Documents/Projects").truncate().w_fill();
    ///     ui.button("Open");
    /// });
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.w(Sizing::FILL)
    }

    /// Records this text node's laid-out bounds for [`Response::rect`] on the next frame
    /// without wrapping in a container or intercepting pointer events.
    pub fn track_rect(self) -> Self {
        self.with(|t| t.track_rect = true)
    }

    /// Registers this text node directly as a pointer widget so [`Response::hovered`],
    /// [`Response::clicked`], and [`Response::rect`] work without an extra wrapper container.
    pub fn interactive(self) -> Self {
        self.with(|t| t.interactive = true)
    }

    pub(super) fn node(self) -> u32 {
        let node = self.ui.ctx.tree.nodes.len() as u32;
        self.response();
        node
    }
}

impl Widget for Text {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let text = self.spec.text.clone();
        let response = ui.respond(self.id);
        let node = ui.text_node(self.spec);
        if self.selectable {
            let ctx = &mut *ui.ctx;
            ctx.widgets.push((self.id, node));
            ctx.selectables.push((self.id, node));
            if ctx.secondary == Some(self.id) {
                ctx.text_menu = Some(super::TextMenu::label(self.id, ctx.theme));
            }
            if ctx.hot == Some(self.id) || ctx.active == Some(self.id) {
                ctx.cursor = CursorIcon::Text;
            }
        } else if self.interactive {
            ui.widget(self.id, node, false);
        } else if self.track_rect {
            ui.ctx.tooltip_labels.push((self.id, node));
        }
        let role = if self.heading {
            Role::Heading
        } else {
            Role::Label
        };
        let access = ui.describe(self.id, node, role);
        if self.heading {
            access.label = text;
        } else {
            access.value = text;
        }
        response
    }
}
