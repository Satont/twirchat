//! Paragraphs of styled runs: bold, italic, inline code, links and tags in one paragraph.

use std::fmt::Display;
use std::ops::Range;

use accesskit::Role;
use cpui_render::{Color, Font, FontKind, FontWeight};

use super::text::InheritedFont;
use super::{Element, Kind, Response, Tone, Ui, Widget};
use crate::element::Content;
use crate::id::Id;
use crate::input::{CursorIcon, KeySet};
use crate::rich::{Look, Run, RunKind, RunWidths};
use crate::style::{Align, Length, Sizing, Style};
use crate::theme::Theme;
use crate::wrap::{LineBox, Measure};

/// A paragraph of runs in different styles, made by [`Ui::rich_text`] and set up through
/// [`Element`].
///
/// The runs wrap together as one text, select together and copy as plain text. Links and tags
/// report the key they were given when clicked, also with the middle button.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let opened = ui
///     .rich_text(|t| {
///         t.text("Read the ");
///         t.link("release notes", "notes");
///         t.text(" before you run ");
///         t.code("cargo update");
///         t.text(".");
///     })
///     .selectable()
///     .clicked_key();
/// if let Some(page) = opened {
///     // Open `page`.
/// #   let _ = page;
/// }
/// # });
/// ```
#[derive(Debug)]
pub struct RichText<K> {
    id: Id,
    text: Range<u32>,
    runs: Range<u32>,
    links: Range<u32>,
    /// The key of the link or tag clicked this frame, until taken by `clicked_key`.
    clicked: Option<K>,
    any_clicked: bool,
    /// The key of the link or tag middle-clicked this frame, until taken.
    middle_clicked: Option<K>,
    any_middle_clicked: bool,
    hovered: bool,
    size: f32,
    color: Color,
    line_height: Option<f32>,
    tabular_nums: bool,
    /// What the containers around give runs that set no font of their own.
    font: InheritedFont,
    align: Align,
    wrap: bool,
    line_clamp: Option<u32>,
    width: Sizing,
    selectable: bool,
}

/// Declares the runs of a paragraph, passed to the closure of [`Ui::rich_text`].
///
/// Runs follow one another with nothing between them: put spaces in their text.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.rich_text(|t| {
///     t.text("Assigned to ");
///     t.tag("@ada", 7);
///     t.text(", due ");
///     t.bold("Friday");
/// });
/// # });
/// ```
pub struct RichTextUi<'u, 'a, K> {
    ui: &'u mut Ui<'a>,
    id: Id,
    /// The paragraph's first link in `Context::links`.
    links: usize,
    clicked: Option<K>,
    any_clicked: bool,
    middle_clicked: Option<K>,
    any_middle_clicked: bool,
    hovered: bool,
}

impl<K> std::fmt::Debug for RichTextUi<'_, '_, K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RichTextUi").finish_non_exhaustive()
    }
}

/// A run of a paragraph, returned by the methods of [`RichTextUi`]; its settings chain and
/// combine.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.rich_text::<()>(|t| {
///     t.bold("Note:").italic();
///     t.text(" moved from ");
///     t.text("Monday").line_through().muted();
///     t.text(" to Tuesday.");
/// });
/// # });
/// ```
pub struct TextRun<'r> {
    run: &'r mut Run,
    muted: Color,
}

impl std::fmt::Debug for TextRun<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextRun").finish_non_exhaustive()
    }
}

impl<'a> Ui<'a> {
    /// A paragraph made of runs that each have their own style: bold, italic, inline code,
    /// colors, links and tags, declared in order by `build`. It wraps to its container's width
    /// in the inherited color and size, as [`text`](Ui::text) does.
    ///
    /// Links and tags take a key of any type `K`. They are reached with Tab and activated with
    /// Enter or Space, like buttons; [`clicked_key`](Element::clicked_key) returns the key of the
    /// one clicked, and [`middle_clicked_key`](Element::middle_clicked_key) that of one clicked
    /// with the middle button. A paragraph without them still names `K`, such as
    /// `rich_text::<()>`.
    ///
    /// All runs share the paragraph's size, so every line is as tall as the others.
    ///
    /// # Examples
    ///
    /// ```
    /// # #[derive(Clone, Copy, PartialEq)]
    /// # enum Target { Plan, User(u32) }
    /// # let mut shown = None;
    /// # cpui::doctest::show(move |ui| {
    /// let clicked = ui
    ///     .rich_text(|t| {
    ///         t.text("Assigned to ");
    ///         t.tag("@alice", Target::User(7));
    ///         t.text(". See ");
    ///         t.link("the plan", Target::Plan);
    ///         t.text(" and run ");
    ///         t.code("cargo test");
    ///         t.text(" ");
    ///         t.bold("now").italic();
    ///     })
    ///     .clicked_key();
    /// if clicked.is_some() {
    ///     shown = clicked;
    /// }
    /// # });
    /// ```
    pub fn rich_text<K>(
        &mut self,
        build: impl FnOnce(&mut RichTextUi<'_, 'a, K>),
    ) -> Element<'_, 'a, RichText<K>> {
        let id = self.next_id(Kind::Text);
        let theme = &self.ctx.theme;
        let size = self.text_size.unwrap_or(theme.font_size);
        let color = self.text_color.unwrap_or(theme.foreground);
        let wrap = !self.single_line;
        let (text, runs) = (self.ctx.strings.len() as u32, self.ctx.runs.len() as u32);
        let links = self.ctx.links.len();
        let mut t = RichTextUi {
            ui: self,
            id,
            links,
            clicked: None,
            any_clicked: false,
            middle_clicked: None,
            any_middle_clicked: false,
            hovered: false,
        };
        build(&mut t);
        let (clicked, any_clicked, hovered) = (t.clicked, t.any_clicked, t.hovered);
        let (middle_clicked, any_middle_clicked) = (t.middle_clicked, t.any_middle_clicked);
        let rich = RichText {
            id,
            text: text..self.ctx.strings.len() as u32,
            runs: runs..self.ctx.runs.len() as u32,
            links: links as u32..self.ctx.links.len() as u32,
            clicked,
            any_clicked,
            middle_clicked,
            any_middle_clicked,
            hovered,
            size,
            color,
            line_height: self.line_height,
            tabular_nums: self.tabular_nums,
            font: self.font,
            align: Align::Start,
            wrap,
            line_clamp: None,
            width: Sizing::Fit,
            selectable: false,
        };
        Element::new(self, rich)
    }
}

impl<K> RichTextUi<'_, '_, K> {
    fn push(&mut self, text: impl Display, kind: RunKind) -> &mut Run {
        let text = self.ui.push_text(text);
        let runs = &mut self.ui.ctx.runs;
        runs.push(Run::new((text.start, text.end), kind));
        let last = runs.len() - 1;
        &mut runs[last]
    }

    fn run(&mut self, text: impl Display, kind: RunKind) -> TextRun<'_> {
        let muted = self.ui.ctx.theme.muted_foreground;
        let run = self.push(text, kind);
        TextRun { run, muted }
    }

    /// A link or tag: it takes focus, and reports `key` when clicked or middle-clicked.
    fn interactive(&mut self, text: impl Display, key: K, kind: RunKind) -> TextRun<'_> {
        let ui = &mut *self.ui;
        let index = ui.ctx.links.len() - self.links;
        let id = self.id.with((Kind::Button as u8, index as u32));
        let response = ui.respond(id);
        // Focus is taken, and keys claimed, once the paragraph is placed and knows whether it is
        // disabled; a paragraph disabled then reports no click.
        let focused = response.focused;
        if response.clicked || ui.activated(focused) {
            self.any_clicked = true;
            self.clicked.get_or_insert(key);
        } else if response.middle_clicked {
            self.any_middle_clicked = true;
            self.middle_clicked.get_or_insert(key);
        }
        self.hovered |= response.hovered;
        let hover = ui.ctx.animate(id, 0, if response.hovered { 1.0 } else { 0.0 });
        let run = ui.ctx.runs.len() as u32;
        ui.ctx.links.push((id, run));
        let muted = ui.ctx.theme.muted_foreground;
        let run = self.push(text, kind);
        (run.hover, run.pressed) = (hover, response.pressed);
        TextRun { run, muted }
    }

    /// Text in the paragraph's style.
    ///
    /// It may hold `\n`, which starts a new line.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text(format_args!("{} new messages\n", 3));
    ///     t.text("Last one 2 minutes ago").muted();
    /// });
    /// # });
    /// ```
    pub fn text(&mut self, text: impl Display) -> TextRun<'_> {
        self.run(text, RunKind::Text)
    }

    /// Bold text ([`FontWeight::BOLD`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.bold("Warning:");
    ///     t.text(" this cannot be undone.");
    /// });
    /// # });
    /// ```
    pub fn bold(&mut self, text: impl Display) -> TextRun<'_> {
        self.text(text).font_bold()
    }

    /// Italic text.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Saved as ");
    ///     t.italic("draft");
    /// });
    /// # });
    /// ```
    pub fn italic(&mut self, text: impl Display) -> TextRun<'_> {
        self.text(text).italic()
    }

    /// Inline code: monospaced, on the [`muted`](crate::Theme::muted) background with a little
    /// room on each side.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Run ");
    ///     t.code("cargo test");
    ///     t.text(" before you push.");
    /// });
    /// # });
    /// ```
    pub fn code(&mut self, text: impl Display) -> TextRun<'_> {
        self.run(text, RunKind::Code)
    }

    /// A link in the [`accent`](crate::Theme::accent) color, underlined under the pointer,
    /// reporting `key` when clicked.
    ///
    /// It may wrap across lines. A screen reader sees it as a link named by its text.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let clicked = ui
    ///     .rich_text(|t| {
    ///         t.text("By signing up you accept the ");
    ///         t.link("terms", "/terms");
    ///         t.text(" and the ");
    ///         t.link("privacy policy", "/privacy");
    ///         t.text(".");
    ///     })
    ///     .clicked_key();
    /// if let Some(path) = clicked {
    ///     // Open `path`.
    /// #   let _ = path;
    /// }
    /// # });
    /// ```
    pub fn link(&mut self, text: impl Display, key: K) -> TextRun<'_> {
        self.interactive(text, key, RunKind::Link)
    }

    /// A tag, such as a mention or a topic: a pill in the look of a neutral
    /// [badge](Ui::badge), kept on one line, reporting `key` when clicked.
    ///
    /// A screen reader sees it as a link named by its text.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text(|t| {
    ///     t.tag("#design", 1);
    ///     t.text(" ");
    ///     t.tag("#review", 2);
    /// });
    /// # });
    /// ```
    pub fn tag(&mut self, text: impl Display, key: K) -> TextRun<'_> {
        self.interactive(text, key, RunKind::Tag)
    }
}

impl TextRun<'_> {
    /// The weight of the strokes, as for [text](Ui::text).
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::FontWeight;
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Total ");
    ///     t.text("$120").font_weight(FontWeight::SEMIBOLD);
    /// });
    /// # });
    /// ```
    pub fn font_weight(self, weight: FontWeight) -> Self {
        self.run.weight = Some(weight);
        self
    }

    /// Weight 700 ([`FontWeight::BOLD`]).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text(|t| {
    ///     t.link("Docs", ()).font_bold();
    /// });
    /// # });
    /// ```
    pub fn font_bold(self) -> Self {
        self.font_weight(FontWeight::BOLD)
    }

    /// Italic.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.bold("Bold and italic").italic();
    /// });
    /// # });
    /// ```
    pub fn italic(self) -> Self {
        self.run.italic = Some(true);
        self
    }

    /// Upright, in place of the italic a container around the paragraph gives.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().italic().children(|ui| {
    ///     ui.rich_text::<()>(|t| {
    ///         t.text("Quoted from ");
    ///         t.bold("the handbook").not_italic();
    ///     });
    /// });
    /// # });
    /// ```
    pub fn not_italic(self) -> Self {
        self.run.italic = Some(false);
        self
    }

    /// Monospaced font, without the background of [`code`](RichTextUi::code).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Commit ");
    ///     t.text("3f2a9c1").mono().muted();
    /// });
    /// # });
    /// ```
    pub fn mono(self) -> Self {
        self.run.mono = true;
        self
    }

    /// The text color, in place of the paragraph's or the kind's own.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let danger = ui.theme().danger;
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Status: ");
    ///     t.bold("failed").text_color(danger);
    /// });
    /// # });
    /// ```
    pub fn text_color(self, color: Color) -> Self {
        self.run.color = Some(color);
        self
    }

    /// The secondary text color ([`Theme::muted_foreground`](crate::Theme::muted_foreground)).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Ada Lovelace ");
    ///     t.text("· 2 min ago").muted();
    /// });
    /// # });
    /// ```
    pub fn muted(self) -> Self {
        let muted = self.muted;
        self.text_color(muted)
    }

    /// A line under the text. Links show one under the pointer without it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Read the ");
    ///     t.text("whole").underline();
    ///     t.text(" message.");
    /// });
    /// # });
    /// ```
    pub fn underline(self) -> Self {
        self.run.underline = true;
        self
    }

    /// A line through the text, as for deleted text.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Meet on ");
    ///     t.text("Monday").line_through();
    ///     t.text(" Tuesday.");
    /// });
    /// # });
    /// ```
    pub fn line_through(self) -> Self {
        self.run.line_through = true;
        self
    }

    /// A background behind the text, such as a highlight; code and tags have their own.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let found = ui.theme().warning.alpha(0.3);
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Matches for ");
    ///     t.text("render").bg(found);
    ///     t.text(" in 3 files.");
    /// });
    /// # });
    /// ```
    pub fn bg(self, color: Color) -> Self {
        self.run.background = Some(color);
        self
    }

    /// Whether digits have one width, so that numbers line up in columns and keep their place as
    /// they change, as in a timer or a table. Fonts without tabular figures keep their digits.
    /// `false` keeps the font's own digits, also where the paragraph gives them one width.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Elapsed ");
    ///     t.text("01:59").tabular_nums(true);
    /// });
    /// # });
    /// ```
    pub fn tabular_nums(self, tabular: bool) -> Self {
        self.run.tabular_nums = Some(tabular);
        self
    }
}

impl<K> Element<'_, '_, RichText<K>> {
    /// The font size of every run, in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.bold("Large");
    ///     t.text(" text");
    /// })
    /// .text_size(20);
    /// # });
    /// ```
    pub fn text_size(self, size: impl Length) -> Self {
        let size = self.ui.ctx.theme.text_size(size);
        self.with(|r| r.size = size)
    }

    /// The theme's small font size.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("PNG and JPG, up to ");
    ///     t.bold("5 MB");
    /// })
    /// .text_sm()
    /// .muted();
    /// # });
    /// ```
    pub fn text_sm(self) -> Self {
        let small = self.ui.ctx.theme.font_size_sm;
        self.with(|r| r.size = small)
    }

    /// The height of each line in logical pixels, with the glyphs centered in it. One line is
    /// this tall, and wrapped text this many times its number of lines.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Run ");
    ///     t.code("cargo test");
    ///     t.text(" before sending the change.");
    /// })
    /// .line_height(22);
    /// # });
    /// ```
    pub fn line_height(self, height: impl Length) -> Self {
        // Grows with the text, so that lines do not overlap.
        let height = height.px() * self.ui.ctx.theme.text_scale;
        self.with(|r| r.line_height = Some(height))
    }

    /// Whether the digits of runs without a setting of their own have one width, so that numbers
    /// line up in columns and keep their place as they change. Fonts without tabular figures
    /// keep their digits.
    /// `false` keeps the font's own digits, also where a container around it gives them one
    /// width.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.bold("3 ");
    ///     t.text("of 12 uploaded");
    /// })
    /// .tabular_nums(true);
    /// # });
    /// ```
    pub fn tabular_nums(self, tabular: bool) -> Self {
        self.with(|r| r.tabular_nums = tabular)
    }

    /// The color of runs without their own.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let danger = ui.theme().danger;
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Could not reach ");
    ///     t.code("api.example.com");
    /// })
    /// .text_color(danger);
    /// # });
    /// ```
    pub fn text_color(self, color: Color) -> Self {
        self.with(|r| r.color = color)
    }

    /// The secondary text color ([`Theme::muted_foreground`](crate::Theme::muted_foreground)) for
    /// runs without their own.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Edited by ");
    ///     t.bold("Ada");
    /// })
    /// .muted();
    /// # });
    /// ```
    pub fn muted(self) -> Self {
        let muted = self.ui.ctx.theme.muted_foreground;
        self.text_color(muted)
    }

    /// The horizontal alignment of each line: start (default), center or end.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Align;
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(240).children(|ui| {
    ///     ui.rich_text::<()>(|t| {
    ///         t.bold("Centered");
    ///         t.text(" line by line, even when it wraps");
    ///     })
    ///     .w_fill()
    ///     .text_align(Align::Center);
    /// });
    /// # });
    /// ```
    pub fn text_align(self, align: Align) -> Self {
        self.with(|r| r.align = align)
    }

    /// Lets the user select across the runs and copy them as plain text.
    ///
    /// Dragging selects, a double click selects a word and a triple click everything, as in
    /// selectable [text](Ui::text). A press on a link or tag clicks it instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Order ");
    ///     t.code("20261118-0042");
    /// })
    /// .selectable();
    /// # });
    /// ```
    pub fn selectable(self) -> Self {
        self.with(|r| r.selectable = true)
    }

    /// One line, shortened with an ellipsis when it does not fit.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w(160).children(|ui| {
    ///     ui.rich_text::<()>(|t| {
    ///         t.bold("Ada: ");
    ///         t.text("the build is green again, merging now");
    ///     })
    ///     .truncate();
    /// });
    /// # });
    /// ```
    pub fn truncate(self) -> Self {
        self.with(|r| r.wrap = false)
    }

    /// Wraps to at most `lines` lines, the last ending with an ellipsis when the paragraph goes on.
    /// For one line that may shrink to its ellipsis, use [`truncate`](Self::truncate).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().w(200).children(|ui| {
    ///     ui.rich_text::<()>(|t| {
    ///         t.bold("Ada: ");
    ///         t.text("the build is green again, the flaky test is fixed, and I am merging now");
    ///     })
    ///     .line_clamp(2);
    /// });
    /// # });
    /// ```
    pub fn line_clamp(self, lines: u32) -> Self {
        self.with(|r| (r.wrap, r.line_clamp) = (true, Some(lines.max(1))))
    }

    /// The width; a plain length is a fixed width.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.rich_text::<()>(|t| {
    ///     t.text("Wraps at ");
    ///     t.bold("200");
    ///     t.text(" logical pixels, whatever its container's width.");
    /// })
    /// .w(200);
    /// # });
    /// ```
    pub fn w(self, width: impl Into<Sizing>) -> Self {
        let width = width.into();
        self.with(|r| r.width = width)
    }

    /// Takes the remaining width.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w_fill().gap(8).children(|ui| {
    ///     ui.rich_text::<()>(|t| {
    ///         t.bold("main");
    ///         t.text(" is 3 commits ahead");
    ///     })
    ///     .w_fill();
    ///     ui.button("Pull");
    /// });
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.w(Sizing::FILL)
    }

    /// Places the paragraph and returns the key of the link or tag clicked this frame, or
    /// activated with Enter or Space.
    ///
    /// [`clicked`](Element::clicked) tells only whether one was.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut page = 0;
    /// # cpui::doctest::show(move |ui| {
    /// let clicked = ui
    ///     .rich_text(|t| {
    ///         t.text("Pages: ");
    ///         t.link("1", 1);
    ///         t.text(", ");
    ///         t.link("2", 2);
    ///     })
    ///     .clicked_key();
    /// if let Some(clicked) = clicked {
    ///     page = clicked;
    /// }
    /// # });
    /// ```
    pub fn clicked_key(mut self) -> Option<K> {
        let key = self.spec().clicked.take();
        let response = self.response();
        key.filter(|_| response.clicked)
    }

    /// Places the paragraph and returns the key of the link or tag clicked with the middle
    /// button this frame, such as one to open in a new tab. A middle click does not take focus.
    /// A trackpad has no middle button: as browsers do, also open in a new tab on a click while
    /// [`Input::command`](crate::Input::command) is held, with [`Self::key_with_response`].
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let opened = ui
    ///     .rich_text(|t| {
    ///         t.text("See ");
    ///         t.link("the plan", "plan.md");
    ///     })
    ///     .middle_clicked_key();
    /// if let Some(path) = opened {
    ///     // Open `path` in a new tab.
    /// #   let _ = path;
    /// }
    /// # });
    /// ```
    pub fn middle_clicked_key(mut self) -> Option<K> {
        let key = self.spec().middle_clicked.take();
        let response = self.response();
        key.filter(|_| response.middle_clicked)
    }

    /// Places the paragraph and returns the key of the link or tag clicked, activated or
    /// middle-clicked this frame, with the paragraph's response. Its
    /// [`clicked`](Response::clicked) tells a click or activation, which comes first, from a
    /// [middle click](Response::middle_clicked).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let (key, response) = ui
    ///     .rich_text(|t| {
    ///         t.text("See ");
    ///         t.link("the plan", "plan.md");
    ///     })
    ///     .key_with_response();
    /// if let Some(path) = key {
    ///     if response.clicked() {
    ///         // Open `path` here.
    ///     } else {
    ///         // Open `path` in a new tab.
    ///     }
    /// #   let _ = path;
    /// }
    /// # });
    /// ```
    pub fn key_with_response(mut self) -> (Option<K>, Response) {
        let spec = self.spec();
        let (clicked, middle) = (spec.clicked.take(), spec.middle_clicked.take());
        let response = self.response();
        let middle = middle.filter(|_| response.middle_clicked);
        (clicked.filter(|_| response.clicked).or(middle), response)
    }
}

impl<K> Widget for RichText<K> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let disabled = ui.disabled;
        let mut response = ui.respond(self.id);
        // Links take focus and claim Space and Enter only when the paragraph is enabled.
        for i in self.links.start as usize..self.links.end as usize {
            let (id, run) = ui.ctx.links[i];
            let (start, end) = ui.ctx.runs[run as usize].text;
            if start < end {
                let (_, ring) = ui.take_focus(id, KeySet::ACTIVATE);
                ui.ctx.runs[run as usize].ring = ring;
            }
        }
        let ctx = &mut *ui.ctx;
        let theme = ctx.theme;
        let runs = self.runs.start as usize..self.runs.end as usize;
        for run in &mut ctx.runs[runs.clone()] {
            if disabled {
                (run.hover, run.pressed, run.ring) = (0.0, false, 0.0);
            }
            run.look = look(run, &theme, self.size, self.color, self.font);
            run.look.font.tabular_nums = run.tabular_nums.unwrap_or(self.tabular_nums);
        }
        let fonts = ui.renderer.font_system();
        let face = Font::ui(self.size);
        let s = &ctx.strings[self.text.start as usize..self.text.end as usize];
        let mut widths = RunWidths {
            fonts,
            runs: &ctx.runs[runs],
            base: self.text.start,
            font: face,
        };
        let m = fonts.metrics(face);
        let metrics = LineBox::new(&m, self.size, self.line_height);
        // Minimum width: the widest unbreakable part when wrapping, the ellipsis when truncating.
        let (content, min) = if self.wrap {
            let (w, min) = crate::wrap::measure(s, widths);
            (w.ceil(), min.ceil())
        } else {
            let w = widths.width(s, 0..s.len());
            (w.ceil(), fonts.measure(face, crate::wrap::ELLIPSIS))
        };
        let style = Style::default().w(self.width);
        let node = ctx.tree.wrap_leaf(style, (content, metrics.line), min);
        ctx.tree.set_baseline(node, crate::paint::baseline_in(&m, metrics.line));
        ctx.elements.push(Content::Rich {
            text: self.text.clone(),
            font: face,
            color: self.color,
            wrap: self.wrap,
            line_clamp: self.line_clamp,
            runs: self.runs.clone(),
            links: self.links.clone(),
            lines: 0..0,
            pieces: 0..0,
            metrics,
            ellipsis: None,
            align: self.align,
            selection: 0..0,
        });
        if self.selectable {
            ctx.widgets.push((self.id, node));
            ctx.selectables.push((self.id, node));
            if ctx.hot == Some(self.id) || ctx.active == Some(self.id) {
                ctx.cursor = CursorIcon::Text;
            }
        }
        // A link without text has nothing to point at or name.
        let links = (self.links.start as usize..self.links.end as usize).filter(|&i| {
            let (start, end) = ctx.runs[ctx.links[i].1 as usize].text;
            start < end
        });
        if !disabled {
            for i in links.clone() {
                let (id, _) = ctx.links[i];
                ctx.widgets.push((id, node));
                ctx.focusables.push((id, node));
            }
            if self.hovered {
                ctx.cursor = CursorIcon::Pointer;
            }
        }
        ui.describe(self.id, node, Role::Label).value = self.text;
        for i in self.links.start as usize..self.links.end as usize {
            let (id, run) = ui.ctx.links[i];
            let (start, end) = ui.ctx.runs[run as usize].text;
            if start == end {
                continue;
            }
            let access = ui.describe(id, node, Role::Link);
            (access.label, access.own_rect, access.disabled) = (start..end, true, disabled);
        }
        response.clicked = self.any_clicked && !disabled;
        response.middle_clicked = self.any_middle_clicked && !disabled;
        response.hovered |= self.hovered && !disabled;
        response
    }
}

/// Room on each side of inline code, in logical pixels.
const CODE_PAD: f32 = 4.0;
/// Room on each side of a tag's text.
const TAG_PAD: f32 = 6.0;

/// Returns how `run` is drawn in a paragraph of `size` in `color` whose containers give `inherited`,
/// from its settings, its kind and the theme.
fn look(run: &Run, t: &Theme, size: f32, color: Color, inherited: InheritedFont) -> Look {
    let kind = match run.mono || run.kind == RunKind::Code {
        true => FontKind::Mono,
        false => inherited.kind.unwrap_or(FontKind::Ui),
    };
    let weight = run.weight.or(inherited.weight).unwrap_or_default();
    let mut font = Font::new(kind, size).weight(weight);
    font.italic = run.italic.or(inherited.italic).unwrap_or(false);
    let hover = run.hover;
    let (ink, background, pad, radius) = match run.kind {
        RunKind::Text => (color, None, 0.0, t.radius_sm),
        RunKind::Code => (color, Some(t.muted), CODE_PAD, t.radius_sm),
        // As a link button.
        RunKind::Link => (t.accent.mix(t.accent_hover, hover), None, 0.0, t.radius_sm),
        RunKind::Tag => {
            // A neutral badge, darker under the pointer and more when held.
            let (bg, fg) = Tone::Neutral.colors(t);
            let shade = if run.pressed { 0.1 } else { 0.06 * hover };
            (fg, Some(bg.mix(fg, shade)), TAG_PAD, f32::MAX)
        }
    };
    let underline = match run.kind {
        RunKind::Link => hover,
        _ => 0.0,
    };
    Look {
        font,
        color: run.color.unwrap_or(ink),
        background: run.background.or(background),
        pad,
        radius,
        underline: if run.underline { 1.0 } else { underline },
        line_through: run.line_through,
    }
}

#[cfg(test)]
mod tests;
