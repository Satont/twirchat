//! Single-line and multiline text inputs with selection, clipboard, caret placement and IME.

use std::fmt::Display;
use std::ops::Range;
use std::time::Duration;

use cpui_render::{Color, Font, Rect};

use super::scroll::{Scrollbar, thumb_id};
use super::{Element, IconName, IconSource, Kind, Response, Size, TextMenu, Ui, Widget};
use crate::context::{Caret, ImeTarget, across, scroll_px};
use crate::edit::{Cursor, Join};
use crate::element::Content;
use crate::id::Id;
use crate::input::CursorIcon;
use crate::input::{Key, KeySet};
use crate::platform::Instant;
use crate::style::{Sizing, Style};

/// Pause focused caret blinking (keeping it solid visible) after 10s of inactivity.
const CARET_BLINK_IDLE_TIMEOUT: Duration = Duration::from_secs(10);

mod editor;

use editor::{CARET, Editor, Layout, masked};

/// A text input, declared with [`Ui::text_input`].
///
/// # Examples
///
/// ```
/// # let mut notes = String::new();
/// # cpui::doctest::show(move |ui| {
/// ui.text_input(&mut notes).placeholder("Notes").multiline(4).w(320);
/// # });
/// ```
#[derive(Debug)]
pub struct TextInput<'v> {
    value: &'v mut String,
    placeholder: Range<u32>,
    width: Sizing,
    height: Option<Sizing>,
    rows: Option<u32>,
    max_rows: Option<u32>,
    mono: bool,
    no_wrap: bool,
    autofocus: bool,
    /// The editable part of a combobox, which draws the frame: described as the combobox.
    bare: bool,
    /// No frame or padding, which the application draws around the input.
    unframed: bool,
    password: bool,
    revealable: bool,
    read_only: bool,
    max_length: Option<usize>,
    icon: Option<IconSource>,
    icon_end: Option<IconSource>,
    clearable: bool,
    size: Size,
    /// The narrowest the text may be, in logical pixels; see [`Element::min_text_width`].
    min_text: f32,
    /// In `Context::input_highlights`.
    highlights: Range<u32>,
    scrollbar: Scrollbar,
}

/// A text input's caret and selection, read with [`Ui::text_selection`].
///
/// Positions count the bytes of the input's value, so they index the `String` the application
/// holds.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TextSelection {
    /// Where the caret is.
    pub caret: usize,
    /// The other end of the selection; the caret when nothing is selected.
    pub anchor: usize,
    /// The caret's rectangle in window logical pixels, one line high, as of the last layout: to
    /// place a menu of completions under it.
    pub caret_rect: Rect,
}

impl TextSelection {
    /// The selected bytes, from the start; empty at the caret when nothing is selected.
    pub fn range(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }
}

/// An edit the application asked a text input for.
pub(crate) enum TextRequest {
    Replace(Range<usize>, String),
    Select(Range<usize>),
}

impl<'a> Ui<'a> {
    /// Returns the caret and selection of the text input of `input`, as it left them this pass
    /// or the last; `None` for another widget or one not built yet.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut text = String::from("Hello :sm");
    /// # cpui::doctest::show(move |ui| {
    /// let input = ui.textarea(&mut text).response();
    /// if let Some(selection) = ui.text_selection(&input) {
    ///     // The text before the caret, for a completion to match.
    ///     let typed = &text[..selection.caret];
    /// }
    /// # });
    /// ```
    pub fn text_selection(&self, input: &Response) -> Option<TextSelection> {
        let caret = self.ctx.carets.get(&input.id)?;
        Some(TextSelection {
            caret: caret.cursor.caret,
            anchor: caret.cursor.anchor,
            caret_rect: caret.rect,
        })
    }

    /// Replaces the bytes `range` of the text input of `input` with `text`, and puts the caret
    /// after it, as typing does: for a completion replacing what was typed, or a toolbar wrapping
    /// the selection. Each replacement is an undo step of its own, and does not focus the input.
    ///
    /// It takes effect this frame, also on an input already built this pass; positions inside
    /// a character move to its start.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut text = String::from("Some words");
    /// # cpui::doctest::show(move |ui| {
    /// let input = ui.textarea(&mut text).response();
    /// let selection = ui.text_selection(&input);
    /// if ui.button("Bold").clicked()
    ///     && let Some(selection) = selection
    /// {
    ///     let range = selection.range();
    ///     let bold = format!("**{}**", &text[range.clone()]);
    ///     ui.replace_text(&input, range.clone(), &bold);
    ///     // Keep the words selected inside the stars.
    ///     ui.select_text(&input, range.start + 2..range.start + bold.len() - 2);
    /// }
    /// # });
    /// ```
    pub fn replace_text(&mut self, input: &Response, range: Range<usize>, text: &str) {
        self.request_text(input.id, TextRequest::Replace(range, text.to_owned()));
    }

    /// Selects the bytes `range` of the text input of `input`, with the caret at its end; an empty
    /// range puts the caret there. It does not focus the input.
    ///
    /// It takes effect this frame, also on an input already built this pass; positions inside
    /// a character move to its start.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut text = String::from("Hello");
    /// # cpui::doctest::show(move |ui| {
    /// let input = ui.text_input(&mut text).response();
    /// if ui.button("Select all").clicked() {
    ///     ui.select_text(&input, 0..text.len());
    /// }
    /// # });
    /// ```
    pub fn select_text(&mut self, input: &Response, range: Range<usize>) {
        self.request_text(input.id, TextRequest::Select(range));
    }

    fn request_text(&mut self, id: Id, request: TextRequest) {
        self.ctx.text_requests.push((id, request));
        // The input may be built already: build again to apply it this frame.
        self.ctx.settle = true;
    }

    /// A text area editing `value`: three rows of wrapping text, in which Enter starts a new
    /// line. The same as [`text_input`](Self::text_input) with
    /// [`multiline(3)`](Element::multiline); call `multiline` for another number of rows.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut notes = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.textarea(&mut notes).placeholder("Notes");
    /// ui.textarea(&mut notes).multiline(6);
    /// # });
    /// ```
    pub fn textarea<'u>(&'u mut self, value: &'u mut String) -> Element<'u, 'a, TextInput<'u>> {
        self.text_input(value).multiline(3)
    }

    /// A text input editing `value`.
    ///
    /// It fills the width by default and takes focus on click, then typing, IME input and editing
    /// keys. Enter in a single line sets [`submitted`](Element::submitted). Its edits can be undone
    /// while it is shown, until the application changes `value` itself. A right click opens its
    /// edit menu, with cut, copy, paste and select all, unless the app gives it a
    /// [context menu](Ui::context_menu) of its own.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut query = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.text_input(&mut query).placeholder("Search").submitted() {
    ///     // Start searching after Enter.
    /// }
    /// # });
    /// ```
    pub fn text_input<'u>(&'u mut self, value: &'u mut String) -> Element<'u, 'a, TextInput<'u>> {
        let input = TextInput {
            value,
            placeholder: 0..0,
            width: Sizing::FILL,
            height: None,
            rows: None,
            max_rows: None,
            mono: false,
            no_wrap: false,
            autofocus: false,
            bare: false,
            unframed: false,
            password: false,
            revealable: false,
            read_only: false,
            max_length: None,
            icon: None,
            icon_end: None,
            clearable: false,
            highlights: {
                let at = self.ctx.input_highlights.len() as u32;
                at..at
            },
            size: Size::Medium,
            min_text: 0.0,
            scrollbar: Scrollbar::Hover,
        };
        Element::new(self, input)
    }
}

impl Element<'_, '_, TextInput<'_>> {
    /// Text shown while empty.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut email = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut email).placeholder("name@example.com");
    /// # });
    /// ```
    pub fn placeholder(mut self, text: impl Display) -> Self {
        let range = self.ui.push_text(text);
        self.spec().placeholder = range;
        self
    }

    /// The width; a plain length is a fixed width.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut code = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut code).placeholder("Code").w(120);
    /// # });
    /// ```
    pub fn w(self, width: impl Into<Sizing>) -> Self {
        let width = width.into();
        self.with(|i| i.width = width)
    }

    /// Takes the remaining width (the default).
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w_fill().gap(8).children(|ui| {
    ///     ui.text("Name");
    ///     ui.text_input(&mut String::new()).w_fill();
    /// });
    /// # });
    /// ```
    pub fn w_fill(self) -> Self {
        self.w(Sizing::FILL)
    }

    /// The height of a [multiline](Self::multiline) input, instead of its rows; a plain length is
    /// a fixed height. [`max_rows`](Self::max_rows) no longer applies. A single-line input
    /// ignores it.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut notes = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.textarea(&mut notes).h(200);
    /// # });
    /// ```
    pub fn h(self, height: impl Into<Sizing>) -> Self {
        let height = height.into();
        self.with(|i| i.height = Some(height))
    }

    /// Makes a [multiline](Self::multiline) input take the remaining height, as an editor does in a
    /// window. The text scrolls when it is longer.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut body = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.column().fill().children(|ui| {
    ///     ui.textarea(&mut body).h_fill();
    ///     ui.text(format_args!("{} characters", body.chars().count())).text_sm().muted();
    /// });
    /// # });
    /// ```
    pub fn h_fill(self) -> Self {
        self.h(Sizing::FILL)
    }

    /// The theme's small control height and note font size.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut filter = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut filter).placeholder("Filter").small();
    /// # });
    /// ```
    pub fn small(self) -> Self {
        self.with(|i| i.size = Size::Small)
    }

    /// The theme's large control height.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut query = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut query).placeholder("Search everything").large();
    /// # });
    /// ```
    pub fn large(self) -> Self {
        self.with(|i| i.size = Size::Large)
    }

    /// The size of the widget this input belongs to.
    pub(crate) fn control_size(self, size: Size) -> Self {
        self.with(|i| i.size = size)
    }

    /// Room for text `width` wide, whatever room the input is given.
    pub(crate) fn min_text_width(self, width: f32) -> Self {
        self.with(|i| i.min_text = width)
    }

    /// Shows `rows` rows of wrapping text; Enter inserts a line break.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut body = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut body).placeholder("Message").multiline(5);
    /// # });
    /// ```
    pub fn multiline(self, rows: u32) -> Self {
        self.with(|i| i.rows = Some(rows.max(1)))
    }

    /// Lets a [multiline](Self::multiline) input grow with its text, up to `rows` rows, before it
    /// scrolls, as the box for a message does. A single-line input ignores it, and so does one
    /// with a [height](Self::h).
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut message = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.textarea(&mut message).multiline(1).max_rows(6).placeholder("Message");
    /// # });
    /// ```
    pub fn max_rows(self, rows: u32) -> Self {
        self.with(|i| i.max_rows = Some(rows))
    }

    /// Scrollbar visibility for multiline inputs.
    pub fn scrollbar(mut self, show: Scrollbar) -> Self {
        self.spec().scrollbar = show;
        self
    }

    /// Shows the text in the monospace font, as code, paths and logs are.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut path = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut path).mono().placeholder("/usr/local");
    /// # });
    /// ```
    pub fn mono(self) -> Self {
        self.with(|i| i.mono = true)
    }

    /// Keeps each line of a [multiline](Self::multiline) input whole and scrolls across to the
    /// ends of long ones, as an editor of code or logs does. A single-line input already does.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut source = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.textarea(&mut source).multiline(12).mono().no_wrap();
    /// # });
    /// ```
    pub fn no_wrap(self) -> Self {
        self.with(|i| i.no_wrap = true)
    }

    /// Takes the focus when first shown.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut name = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut name).autofocus();
    /// # });
    /// ```
    pub fn autofocus(self) -> Self {
        self.with(|i| i.autofocus = true)
    }

    /// The placeholder, as text already in the frame's strings.
    pub(super) fn placeholder_range(mut self, text: Range<u32>) -> Self {
        self.spec().placeholder = text;
        self
    }

    /// Drops the frame and the padding, for a widget that draws them around the input, and
    /// describes the input as a combobox.
    pub(super) fn bare(self) -> Self {
        self.with(|i| (i.bare, i.unframed) = (true, true))
    }

    /// Drops the frame, background and padding, for a box of the app's own that draws them
    /// around the input along with more, as a message composer's toolbar and status line. The
    /// input keeps its behavior and icons; give the box the focus ring with
    /// [`focus_within`](crate::Container::focus_within).
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut message = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// let t = ui.theme();
    /// let composer = ui.column().w(360).p(8).gap(8).bordered().rounded_md();
    /// composer.focus_within(|s| s.ring(3, t.ring)).children(|ui| {
    ///     ui.textarea(&mut message).placeholder("Message").multiline(3).w_fill().unframed();
    ///     ui.text(format_args!("{} characters", message.chars().count())).text_sm().muted();
    /// });
    /// # });
    /// ```
    pub fn unframed(self) -> Self {
        self.with(|i| i.unframed = true)
    }

    /// Draws every character as a dot.
    ///
    /// Copy and cut are blocked, assistive technology gets dots, and it is always single-line.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut secret = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut secret).placeholder("Password").password();
    /// # });
    /// ```
    pub fn password(self) -> Self {
        self.with(|i| i.password = true)
    }

    /// Adds a button to a [password](Self::password) input that shows what was typed, and
    /// hides it again. The input starts hidden. Ignored without `password`.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut secret = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut secret).password().revealable();
    /// # });
    /// ```
    pub fn revealable(self) -> Self {
        self.with(|i| i.revealable = true)
    }

    /// Makes the text read-only.
    ///
    /// The input still takes the focus, and its text can be selected and copied.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut token = String::from("a1b2-c3d4");
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut token).read_only();
    /// # });
    /// ```
    pub fn read_only(self) -> Self {
        self.with(|i| i.read_only = true)
    }

    /// Limits typing and pasting to `length` characters.
    ///
    /// Longer existing text is left as it is.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut code = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut code).placeholder("6-digit code").max_length(6);
    /// # });
    /// ```
    pub fn max_length(self, length: usize) -> Self {
        self.with(|i| i.max_length = Some(length))
    }

    /// An icon before the text. A multiline input ignores it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut query = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut query).placeholder("Search").icon(IconName::Search);
    /// # });
    /// ```
    pub fn icon(self, icon: impl Into<IconSource>) -> Self {
        self.with(|i| i.icon = Some(icon.into()))
    }

    /// An icon after the text. A multiline input ignores it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut path = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut path).icon_end(IconName::Folder);
    /// # });
    /// ```
    pub fn icon_end(self, icon: impl Into<IconSource>) -> Self {
        self.with(|i| i.icon_end = Some(icon.into()))
    }

    /// Shows a clear button at the end while there is text.
    ///
    /// Clearing reports [`changed`](Element::changed), keeping focus. Ignored if multiline.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut query = String::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.text_input(&mut query).placeholder("Filter").clearable();
    /// # });
    /// ```
    pub fn clearable(self) -> Self {
        self.with(|i| i.clearable = true)
    }

    /// Paints `color` behind the bytes `range` of the value, as the matches of a search; call it
    /// once for each range. It stays where the bytes are this frame, so give it again from the
    /// value as it changes. [`Ui::select_text`] scrolls one into view. A password shows none.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut notes = String::from("Pack the tent, then the tent poles.");
    /// # cpui::doctest::show(move |ui| {
    /// let found = ui.theme().warning.alpha(0.3);
    /// let matches: Vec<_> = notes.match_indices("tent").map(|(at, s)| at..at + s.len()).collect();
    /// let mut input = ui.textarea(&mut notes);
    /// for range in matches {
    ///     input = input.highlight(range, found);
    /// }
    /// # });
    /// ```
    pub fn highlight(self, range: Range<usize>, color: Color) -> Self {
        let highlights = &mut self.ui.ctx.input_highlights;
        highlights.push((range.start as u32..range.end as u32, color));
        let end = highlights.len() as u32;
        self.with(|i| i.highlights.end = end)
    }
}

impl Widget for TextInput<'_> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        let TextInput {
            value,
            placeholder,
            width,
            height: tall,
            rows,
            max_rows,
            mono,
            no_wrap,
            autofocus,
            bare,
            unframed,
            password,
            revealable,
            read_only,
            max_length,
            icon,
            icon_end,
            clearable,
            size: control,
            min_text,
            highlights,
            scrollbar,
        } = self;
        let rows = if password { None } else { rows };
        let id = ui.next_id(Kind::Input);
        let disabled = ui.disabled;
        if autofocus && !disabled && ui.ctx.full_rect_of(id).is_none() {
            ui.ctx.request_autofocus(id);
        }
        let mut response = ui.respond(id);
        let theme = ui.ctx.theme;
        let size = control.font(&theme);
        let face = if mono {
            Font::mono(size)
        } else {
            Font::ui(size)
        };
        let metrics = ui.renderer.font_system().metrics(face);
        let line = (metrics.ascent + metrics.descent).ceil();
        let pad = (
            control.padding(&theme) * 10.0 / 14.0,
            ((control.height(&theme) - line) / 2.0).max(2.0),
        );
        let pad = if unframed { (0.0, 0.0) } else { pad };
        let multiline = rows.is_some();
        // A height set by the app replaces the growing; a single line has none to set.
        let tall = tall.filter(|_| multiline);
        let max_rows = max_rows.filter(|_| tall.is_none());
        // Icons or a clear button move the border to the outer row and drop the side padding.
        let revealable = password && revealable;
        let grouped =
            !multiline && (icon.is_some() || icon_end.is_some() || clearable || revealable);
        let inset = if grouped { 0.0 } else { pad.0 };
        let (group, clear) = (id.with("group"), id.with("clear"));
        let clear_response = ui.respond(clear);
        let cleared = clearable && !read_only && clear_response.clicked;
        let focus_group = grouped && (cleared || ui.respond(group).clicked);
        let clear_hover = grouped && clear_response.hovered;
        // Shown as typed while its button is on; hidden again when the input goes away.
        let reveal = id.with("reveal");
        let frame = ui.ctx.frames;
        let mut revealed = revealable && ui.ctx.toggles.get(&reveal).is_some_and(|&(on, _)| on);
        let reveal_response = revealable.then(|| ui.respond(reveal));
        if reveal_response.is_some_and(|r| r.clicked) {
            revealed = !revealed;
        }
        if revealable {
            ui.ctx.toggles.insert(reveal, (revealed, frame));
        }
        let focus_group = focus_group || reveal_response.is_some_and(|r| r.clicked);
        let reveal_hover = reveal_response.is_some_and(|r| r.hovered);
        let transform = ui.ctx.widget_transform(id);
        let last = ui.ctx.local_rect_of(id).unwrap_or(response.last_rect);
        let view = (last.w - 2.0 * inset, last.h - 2.0 * pad.1);
        // Without a width, a multiline input cannot wrap, nor a focused one show its caret;
        // rebuild after layout.
        if (multiline || autofocus) && last.w <= 0.0 {
            ui.ctx.relayout = true;
        }

        // Its text scrolls as a scroll area does, down a multiline input, across another, and both
        // ways where lines are kept whole, following the caret when it moves.
        let sideways = (multiline && no_wrap).then(|| across(id));
        let corner = sideways.is_some() && ui.has_corner(id);
        let state = ui.scroll_state(id, corner);
        let x_state = sideways.map(|x| ui.scroll_state(x, corner));
        let offset = state.metrics().offset;
        let mut scroll = if multiline {
            (x_state.map_or(0.0, |x| x.metrics().offset), offset)
        } else {
            (offset, 0.0)
        };

        // The text and its caret, as the pointer, touch and keys change them this frame.
        let ctx = &mut *ui.ctx;
        let (kept, stored_goal) = ctx
            .carets
            .get(&id)
            .map_or((None, None), |caret| (Some(caret.cursor), caret.goal));
        let (wrapped, lines) = match multiline {
            true => ctx.wraps.remove(&id).map(|(w, l, _)| (w, l)).unwrap_or_default(),
            false => (Default::default(), std::mem::take(&mut ctx.scratch_lines)),
        };
        let cursor = match kept {
            Some(cursor) => cursor.clamp(value),
            None => Cursor::at(value.len()),
        };
        // A vertical run keeps its column only while the caret stays where that run left it.
        let goal = stored_goal.filter(|(at, _)| *at == cursor).map(|(_, x)| x);
        let before = cursor;
        // The text shown while an input method composes.
        let mut composed = std::mem::take(&mut ctx.composed);
        let mut editor = Editor {
            id,
            value,
            cursor,
            goal,
            lines,
            wrapped,
            layout: Layout {
                renderer: ui.renderer,
                size,
                advance: match multiline {
                    true => crate::wrap::line_advance(line, size),
                    false => line,
                },
                // Where a right-to-left line is placed within the text area.
                area_width: view.0,
                password: password && !revealed,
                mono,
            },
            // Before the width is known, only paragraphs break: a pixel would put every
            // character on a line of its own.
            wrap: multiline.then_some(if last.w > 0.0 && !no_wrap {
                view.0.max(1.0)
            } else {
                f32::INFINITY
            }),
            multiline,
            across: !multiline || no_wrap,
            read_only,
            max_length,
        };
        if let Some(history) = ctx.histories.get_mut(&id) {
            history.1 = ctx.frames;
        }
        let set_by_access = ctx.access_value.take_if(|(target, _)| *target == id);
        if let Some((_, text)) = set_by_access.filter(|_| !read_only) {
            response.changed |= editor.set(ctx, text);
        }
        if cleared && !editor.value.is_empty() {
            editor.replace(ctx, 0..editor.value.len(), "", Join::Never);
            response.changed = true;
        }
        // Edits the app asked for, in order, each replacement an undo step of its own.
        while let Some(at) = ctx.text_requests.iter().position(|(target, _)| *target == id) {
            // Inside the text, and on its characters' boundaries.
            let within = |range: Range<usize>| Cursor::span(range.start, range.end);
            match ctx.text_requests.remove(at).1 {
                TextRequest::Replace(range, text) => {
                    let range = within(range).clamp(editor.value).selection();
                    editor.replace(ctx, range, &text, Join::Never);
                    response.changed = true;
                }
                TextRequest::Select(range) => {
                    editor.cursor = within(range).clamp(editor.value);
                    editor.goal = None;
                }
            }
        }
        if focus_group && !disabled {
            (ctx.focus, ctx.focus_claimed) = (Some(id), true);
        }
        editor.relayout();
        let to_text = |p: (f32, f32)| {
            let (x, y) = transform.inverse_point(p);
            (x - last.x - inset + scroll.0, y - last.y - pad.1 + scroll.1)
        };
        if let Some(at) = ctx.input.pointer.map(to_text).filter(|_| !disabled) {
            // A click inside the same input while a composition is active abandons the preedit:
            // the OS IME keeps composing at the old caret while the rendered underline would jump
            // to the new click offset. Clear the preedit so both sides start fresh.
            if ctx.input.pressed && ctx.hot == Some(id) && !ctx.input.preedit.is_empty() {
                ctx.input.preedit.clear();
                ctx.input.preedit_cursor = None;
            }
            editor.pointer(ctx, id, at);
        }
        if let Some(at) = ctx.input.pointer.map(to_text).filter(|_| response.secondary_clicked) {
            editor.secondary(ctx, id, at);
        }
        if !disabled
            && !read_only
            && response.hovered
            && let (Some(text), Some(at)) = (
                ctx.input.dropped_text.clone(),
                ctx.input.pointer.map(to_text),
            )
        {
            response.changed |= editor.drop_text(ctx, id, at, &text);
        }
        if !disabled {
            ctx.editables.push(id);
        }
        if ctx.touch.long_press == Some(id)
            && let Some(at) = ctx.input.pointer.map(to_text)
        {
            editor.long_press(ctx, id, at);
        }
        let focused = ctx.focus == Some(id) && !disabled;
        if focused && ctx.touch.owner == Some(id) {
            editor.touch(ctx, to_text);
        }
        if let Some((_, command)) = ctx.edit_command.take_if(|(target, _)| *target == id) {
            editor.command(ctx, command, &mut response);
        }
        if focused {
            ctx.claim_keys(KeySet::EDITING);
        }
        if ctx.tabbed == Some(id) {
            ctx.tabbed = None;
            // Tabbed into, one line is replaced by what is typed next; many keep their caret, as
            // typing over all of them would lose them.
            if !multiline {
                editor.cursor = Cursor::all(editor.value);
                editor.goal = None;
            }
        }
        if focused {
            // No key runs while the OS IME has an active composition: the IME consumes them, and
            // the committed text, caret and selection stay where they are.
            if !ctx.input.preedit.is_empty() {
                ctx.input.widget_keys_mut().clear();
            }
            editor.keys(ctx, &mut response);
        }
        if ctx.secondary == Some(id) || ctx.text_menu.is_some_and(|m| m.target == id) {
            let commands = editor.commands();
            ctx.text_menu = Some(TextMenu::input(id, commands, ctx.theme));
        }

        let cursor = editor.cursor;
        let filled = !editor.value.is_empty();
        // Assistive technology reads what is committed, not the composition.
        let mut committed = None;
        let composition = (focused && !read_only && !ctx.input.preedit.is_empty()).then(|| {
            let from = ctx.strings.len() as u32;
            match editor.layout.password {
                true => masked(editor.value, |dots| ctx.strings.push_str(dots)),
                false => ctx.strings.push_str(editor.value),
            }
            committed = Some(from..ctx.strings.len() as u32);
            let marked = highlights.start as usize..highlights.end as usize;
            let input = (ctx.input.preedit.as_str(), ctx.input.preedit_cursor);
            editor.compose(&mut composed, input, &mut ctx.input_highlights[marked])
        });
        // The caret blinks while focus stays, and shows at once when it moves, the input is
        // pressed, its text changes or a composition starts or ends. After 10s without
        // keyboard, text, pointer, or focus activity, blinking pauses with the caret solid
        // visible so an idle focused input stops waking the event loop every 530ms.
        let blinking = focused && ctx.window_focused;
        // A composition shows the caret throughout: the input method sends the frames.
        let composing = composition.is_some();
        let was_composing = !ctx.followed.preedit.is_empty();
        let caret_idle;
        if blinking {
            let now = ctx.now();
            // A preedit that came or went shows the caret at once, on its first and last frames.
            let composed = composing != was_composing;
            let focus_gained = ctx
                .followed
                .blink_activity
                .is_none_or(|(prev_id, _)| prev_id != id);
            let user_activity = !ctx.input.widget_keys().is_empty()
                || !ctx.input.widget_text().is_empty()
                || response.pressed
                || focus_group;
            let again = focus_gained
                || composed
                || user_activity
                || response.changed
                || kept.is_some_and(|kept| kept != cursor);
            if again {
                ctx.followed.blink_activity = Some((id, now));
                ctx.restart_caret(id);
            } else {
                ctx.blink_caret(id);
            }
            let last_activity = ctx
                .followed
                .blink_activity
                .map_or(now, |(_, at)| at);
            caret_idle = now.saturating_duration_since(last_activity) >= CARET_BLINK_IDLE_TIMEOUT;
            if !composing && !caret_idle
                && let Some(at) = ctx.caret_next()
            {
                if let Some(idle_at) = last_activity.checked_add(CARET_BLINK_IDLE_TIMEOUT) {
                    if at < idle_at {
                        ctx.wake_at(at);
                    } else if !ctx.caret_shown() {
                        // Wake once at the idle threshold so a hidden caret turns solid visible.
                        ctx.wake_at(idle_at);
                    }
                } else {
                    ctx.wake_at(at);
                }
            }
        } else {
            if ctx
                .followed
                .blink_activity
                .is_some_and(|(prev_id, _)| prev_id == id)
            {
                ctx.followed.blink_activity = None;
            }
            ctx.end_caret(id);
            caret_idle = false;
        }
        let caret_shown = blinking && (composing || caret_idle || ctx.caret_shown());
        let caret_point = editor.caret_point();
        // A growing input is as tall as its text, up to its limit, and does not scroll until then.
        let advance = editor.layout.advance;
        let (rows, view, fits) = match (rows, max_rows) {
            (Some(least), Some(most)) => {
                let lines = editor.lines.len() as u32;
                let shown = lines.clamp(least, most.max(least));
                let height = line + advance * (shown - 1) as f32;
                (shown, (view.0, height), lines <= shown)
            }
            _ => (rows.unwrap_or(1), view, false),
        };
        // The caret comes into view when it moves, its keys are pressed, the text or a composition
        // changes, or the focus arrives by other than a press; otherwise the wheel and the
        // scrollbar can take the text elsewhere.
        let steered = focused && ctx.input.widget_keys().iter().any(|&key| moves_caret(key));
        let shown = composition.as_ref().map_or(("", 0), |composition| {
            (ctx.input.preedit.as_str(), composition.converting.end)
        });
        let pressing = ctx.input.pressed || ctx.input.down || ctx.input.released;
        let pressed = pressing || ctx.input.secondary;
        let followed = focused && last.w > 0.0 && ctx.followed.update(id, shown, pressed);
        let moved = response.changed || steered || followed || kept.is_some() && cursor != before;
        if moved {
            scroll = editor.scroll_to(caret_point, scroll, view, line);
        }
        if fits {
            scroll.1 = 0.0;
        }
        if moved || fits {
            let offset = if multiline { scroll.1 } else { scroll.0 };
            ctx.scroll.entry(id).or_default().offset = offset;
        }
        if let Some(x) = sideways.filter(|_| moved) {
            ctx.scroll.entry(x).or_default().offset = scroll.0;
        }
        let local_caret_rect = Rect::new(
            last.x + inset - scroll.0 + caret_point.0,
            last.y + pad.1 - scroll.1 + caret_point.1,
            CARET,
            line,
        );
        let goal = editor.goal.filter(|_| focused && ctx.focus == Some(id)).map(|x| (cursor, x));
        ctx.carets.insert(
            id,
            Caret {
                cursor,
                rect: transform.rect(local_caret_rect),
                goal,
                seen: ctx.frames,
            },
        );
        // Growing, it may take the caret out of view in the area around it, which follows.
        let keyed = !ctx.input.widget_keys().is_empty() && cursor != before;
        let composed_on = followed && composition.is_some();
        if multiline && max_rows.is_some() && (response.changed || keyed || composed_on) {
            ctx.reveal_caret = Some((id, local_caret_rect));
        }
        // Report the selection's ends for touch handles, omitting an end scrolled out of view. A
        // long press on no text leaves only a caret, until typing or a key press.
        let typed = !ctx.input.widget_text().is_empty() || !ctx.input.widget_keys().is_empty();
        let collapsed = !cursor.has_selection();
        let keep =
            !collapsed || (!typed && (ctx.touch.long_press == Some(id) || ctx.touch.collapsed));
        if focused && ctx.touch.owner == Some(id) && keep && composition.is_none() {
            let origin = (last.x + inset - scroll.0, last.y + pad.1 - scroll.1);
            let range = cursor.selection();
            let ends = [range.start, range.end].map(|pos| {
                // The caret's handle stays with the caret, on the side it is drawn against.
                let (x, y) = match pos == cursor.caret {
                    true => editor.caret_point(),
                    false => editor.point(pos),
                };
                let (x, y) = (origin.0 + x, origin.1 + y);
                let inside = x >= last.x - 1.0
                    && x <= last.right() + 1.0
                    && y >= last.y - 1.0
                    && y + line <= last.bottom() + 1.0;
                inside.then_some((
                    transform.x + x * transform.scale,
                    transform.y + y * transform.scale,
                    transform.y + (y + line) * transform.scale,
                ))
            });
            ctx.touch.write(ctx.theme, true, ends, collapsed);
        }

        // The frame: its border follows hover and focus, and icons sit in an outer row.
        if response.hovered || response.pressed {
            ui.ctx.cursor = CursorIcon::Text;
        }
        // Hovered over its scrollbars too, which lie on top of it.
        let mut bars = [Some(id), sideways].into_iter().flatten();
        let over_bar = !disabled && bars.any(|bar| ui.ctx.hot == Some(thumb_id(bar)));
        let hover = ui.ctx.animate(id, 0, f32::from(response.hovered || over_bar));
        let ring = ui.ctx.animate(id, 1, if focused { 1.0 } else { 0.0 });
        let invalid = ui.invalid;
        let height = line + advance * (rows - 1) as f32;
        // With the caret after the text.
        let min_width = match min_text > 0.0 {
            true => min_text + 2.0 * pad.0 + 2.0,
            false => 0.0,
        };
        let framed = |base: Style| {
            let base = base.w(width).min_w(min_width).px(pad.0);
            let base = base.h(tall.unwrap_or(Sizing::Fixed(height + 2.0 * pad.1)));
            let base = match unframed {
                true => base,
                false => (base.rounded(theme.radius).bg(theme.surface)).field_frame(
                    &theme,
                    (hover, ring, ring),
                    invalid,
                ),
            };
            base.dimmed(&theme, disabled)
        };
        let style = if bare {
            Style::default().w(width).h(height)
        } else if grouped {
            Style::default().w(Sizing::FILL).h(height + 2.0 * pad.1).py(pad.1)
        } else {
            framed(Style::default()).py(pad.1)
        };
        // Drawn by whole physical pixels, as scroll areas are: by fractions, characters of different
        // widths round apart from each other and their spacing shifts as the text scrolls.
        let scale = ui.effective_scale();
        let px = (scroll_px(scroll.0, scale), scroll_px(scroll.1, scale));
        let scroll = (px.0 as f32 / scale, px.1 as f32 / scale);
        // Before the lines go back to the context with the element.
        let extent = editor.extent();
        // Candidates open where the composition starts, not along with its caret.
        let start = composition.as_ref().map(|c| editor.point(c.range.start));
        let shown = (focused, caret_shown, composition.as_ref());
        let (element, text, placeholder_shown, caret) =
            editor.element(ui, (placeholder, highlights), shown, caret_point, scroll);
        let caret = start.map_or(caret, |(x, y)| {
            let (x, y) = ((x - scroll.0).max(0.0), (y - scroll.1).max(0.0));
            Rect::new(x, y, caret.w, caret.h)
        });
        ui.ctx.composed = composed;
        let muted = theme.muted_foreground;
        let glyph = size + 2.0;
        if grouped {
            let outer = ui.open(framed(Style::row().gap(theme.spacing * 0.75)), Content::Box);
            if !disabled {
                ui.ctx.widgets.push((group, outer));
            }
            if let Some(icon) = icon {
                ui.icon_slot(&icon, glyph, muted);
            }
        }
        let node = ui.open(style, element);
        let n = &mut ui.ctx.tree.nodes[node as usize];
        n.extent = extent;
        n.scroll = px;
        ui.ctx.scrollers.push((id, node, !multiline));
        if let Some(x) = sideways {
            ui.ctx.scrollers.push((x, node, true));
        }
        // Before its scrollbars, which lie over it and take their own presses.
        ui.interactive(id, node);
        if multiline {
            ui.scrollbar(id, state, corner, scrollbar);
        }
        if let (Some(x), Some(x_state)) = (sideways, x_state) {
            ui.scrollbar(x, x_state, corner, scrollbar);
        }
        ui.ctx.tree.close();
        // Only an editable input asks for the IME and soft keyboard; read-only text is still
        // selected and copied through keys and touch.
        if focused && !read_only {
            ui.ctx.ime = Some(ImeTarget { id, node, caret });
        }
        // Sets the first baseline so the text aligns with labels in a row.
        ui.ctx.tree.set_baseline(node, crate::paint::baseline_in(&metrics, line));
        if grouped {
            if clearable && !read_only && filled {
                let color = if clear_hover { theme.foreground } else { muted };
                let button = ui.icon_leaf(IconName::Close, glyph, color);
                if !disabled {
                    ui.ctx.widgets.push((clear, button));
                    if clear_hover {
                        ui.ctx.cursor = CursorIcon::Pointer;
                    }
                }
                let label = ui.push_text(ui.ctx.locale().clear);
                let access = ui.describe(clear, button, accesskit::Role::Button);
                (access.label, access.disabled) = (label, disabled);
            }
            if revealable {
                let color = if reveal_hover {
                    theme.foreground
                } else {
                    muted
                };
                let icon = if revealed {
                    IconName::EyeOff
                } else {
                    IconName::Eye
                };
                let button = ui.icon_leaf(icon, glyph, color);
                if !disabled {
                    ui.ctx.widgets.push((reveal, button));
                    if reveal_hover {
                        ui.ctx.cursor = CursorIcon::Pointer;
                    }
                }
                let locale = ui.ctx.locale();
                let label = if revealed {
                    locale.hide_password
                } else {
                    locale.show_password
                };
                let label = ui.push_text(label);
                let access = ui.describe(reveal, button, accesskit::Role::Button);
                (access.label, access.disabled) = (label, disabled);
                access.toggled = Some(revealed);
            }
            if let Some(icon) = icon_end {
                ui.icon_slot(&icon, glyph, muted);
            }
            ui.ctx.tree.close();
        }
        let role = if bare {
            accesskit::Role::ComboBox
        } else if password {
            accesskit::Role::PasswordInput
        } else if multiline {
            accesskit::Role::MultilineTextInput
        } else {
            accesskit::Role::TextInput
        };
        let access = ui.describe(id, node, role);
        if placeholder_shown {
            access.placeholder = text;
        } else {
            access.value = committed.unwrap_or(text);
        }
        (access.disabled, access.read_only) = (disabled, read_only);
        response
    }
}

/// The focused input whose caret was last brought into view, and the composition it showed.
#[derive(Default)]
pub(crate) struct Followed {
    pub(crate) input: Option<Id>,
    preedit: String,
    /// Where the caret was in the text while composing.
    at: usize,
    /// Focused input id and timestamp of last user/focus activity, for pausing caret blink.
    blink_activity: Option<(Id, Instant)>,
}

impl Followed {
    /// Records what `id` shows, and returns whether that calls for bringing its caret into view:
    /// the focus arrived other than by a press, or the composition changed.
    fn update(&mut self, id: Id, (preedit, at): (&str, usize), pressed: bool) -> bool {
        let arrived = self.input != Some(id) && !pressed;
        let composed = self.preedit != preedit || self.at != at;
        (self.input, self.at) = (Some(id), at);
        self.preedit.clear();
        self.preedit.push_str(preedit);
        arrived || composed
    }
}

/// Whether `key` moves the caret, which shows it even where the key leaves it in place.
fn moves_caret(key: Key) -> bool {
    matches!(
        key,
        Key::Left
            | Key::Right
            | Key::Up
            | Key::Down
            | Key::WordLeft
            | Key::WordRight
            | Key::Home
            | Key::End
    )
}
