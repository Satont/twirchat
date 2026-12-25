//! Badges, alerts, spinners, keys and empty states.

use std::fmt::Display;
use std::ops::Range;

use cpui_render::Color;

use super::{Element, IconName, IconSource, Kind, Response, Ui, Widget};
use crate::element::Content;
use crate::id::Id;
use crate::input::KeySet;
use crate::style::{Align, Style};
use crate::theme::Theme;

const SPOKES: usize = 8;
const TURNS_PER_SECOND: f32 = 1.0;

/// The color of a [`Badge`] or [`Alert`].
///
/// # Examples
///
/// ```
/// # use cpui::Tone;
/// # let failed = true;
/// # cpui::doctest::show(move |ui| {
/// let tone = if failed { Tone::Danger } else { Tone::Success };
/// ui.badge(if failed { "Failed" } else { "Passed" }).tone(tone);
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    /// Neutral.
    #[default]
    Neutral,
    /// The accent color.
    Accent,
    /// Success.
    Success,
    /// A warning.
    Warning,
    /// An error or a destructive state.
    Danger,
}

impl Tone {
    /// (tinted background, text color). The text is darkened or lightened as needed to stay
    /// readable on the tint.
    pub(super) fn colors(self, t: &Theme) -> (Color, Color) {
        let (color, strength) = match self {
            Tone::Neutral => return (t.muted, t.foreground),
            Tone::Accent => (t.accent, 0.14),
            Tone::Success => (t.success, 0.14),
            Tone::Warning => (t.warning, 0.16),
            Tone::Danger => (t.danger, 0.14),
        };
        let tint = t.background.mix(color.alpha(1.0), strength).alpha(1.0);
        let text = crate::theme::readable(color, tint, t.foreground);
        (color.alpha(strength), text)
    }

    pub(super) fn icon(self) -> IconName {
        match self {
            Tone::Neutral | Tone::Accent => IconName::Info,
            Tone::Success => IconName::Success,
            Tone::Warning => IconName::Warning,
            Tone::Danger => IconName::Error,
        }
    }
}

macro_rules! tones {
    ($ty:ident, $example:literal) => {
        impl Element<'_, '_, $ty> {
            /// The color.
            ///
            /// # Examples
            ///
            /// ```
            /// # use cpui::Tone;
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".tone(Tone::Warning);")]
            /// # });
            /// ```
            pub fn tone(self, tone: Tone) -> Self {
                self.with(|w| w.tone = tone)
            }

            /// The accent color.
            ///
            /// # Examples
            ///
            /// ```
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".primary();")]
            /// # });
            /// ```
            pub fn primary(self) -> Self {
                self.tone(Tone::Accent)
            }

            /// The success color.
            ///
            /// # Examples
            ///
            /// ```
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".success();")]
            /// # });
            /// ```
            pub fn success(self) -> Self {
                self.tone(Tone::Success)
            }

            /// The warning color.
            ///
            /// # Examples
            ///
            /// ```
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".warning();")]
            /// # });
            /// ```
            pub fn warning(self) -> Self {
                self.tone(Tone::Warning)
            }

            /// The danger color.
            ///
            /// # Examples
            ///
            /// ```
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".danger();")]
            /// # });
            /// ```
            pub fn danger(self) -> Self {
                self.tone(Tone::Danger)
            }

            /// Shows the icon `icon` before the text.
            ///
            /// # Examples
            ///
            /// ```
            /// # use cpui::IconName;
            /// # cpui::doctest::show(move |ui| {
            #[doc = concat!($example, ".icon(IconName::Star);")]
            /// # });
            /// ```
            pub fn icon(self, icon: impl Into<IconSource>) -> Self {
                self.with(|w| w.icon = Some(icon.into()))
            }
        }
    };
}

/// A badge made by [`Ui::badge`], set up through [`Element`].
///
/// # Examples
///
/// ```
/// # use cpui::IconName;
/// # cpui::doctest::show(move |ui| {
/// ui.badge("Conflict").danger().icon(IconName::Warning);
/// # });
/// ```
#[derive(Debug, Clone)]
pub struct Badge {
    text: Range<u32>,
    tone: Tone,
    icon: Option<IconSource>,
    closable: bool,
}

impl<'a> Ui<'a> {
    /// Short text in a pill, neutral by default.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().gap(8).children(|ui| {
    ///     ui.text("Inbox");
    ///     ui.badge("12").primary();
    /// });
    /// # });
    /// ```
    pub fn badge(&mut self, text: impl Display) -> Element<'_, 'a, Badge> {
        let text = self.push_text(text);
        let badge = Badge {
            text,
            tone: Tone::Neutral,
            icon: None,
            closable: false,
        };
        Element::new(self, badge)
    }
}

tones!(Badge, "ui.badge(\"Beta\")");

impl Element<'_, '_, Badge> {
    /// Adds a button that closes the badge, as on the tags of an item or the filters of a
    /// search. The application owns whether it shows: stop showing it once
    /// [`closed`](Self::closed) reports the button pressed.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut tags = vec!["urgent", "design"];
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().gap(6).children(|ui| {
    ///     tags.retain(|tag| !ui.badge(tag).closable().closed());
    /// });
    /// # });
    /// ```
    pub fn closable(self) -> Self {
        self.with(|badge| badge.closable = true)
    }

    /// Shows the badge and returns whether its [close button](Self::closable) was pressed.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let closed = ui.badge("In stock").success().closable().closed();
    /// # });
    /// ```
    pub fn closed(self) -> bool {
        self.response().closed()
    }
}

impl Widget for Badge {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let id = ui.next_id(Kind::Badge);
        let mut response = ui.respond(id);
        let t = ui.ctx.theme;
        let (bg, fg) = self.tone.colors(&t);
        let style = Style::row().px(8).py(2).gap(4).bg(bg).rounded(9999);
        // The close button's circle is as far from the end as from the top and bottom.
        let style = if self.closable { style.pr(2) } else { style };
        let node = ui.open(style, Content::Box);
        ui.decoration(id, node);
        if let Some(icon) = self.icon {
            ui.icon_slot(&icon, t.font_size_sm + 1.0, fg);
        }
        ui.text_leaf_range(self.text.clone(), t.font_size_sm, fg, false);
        if self.closable {
            response.closed = ui.badge_close(id.with("close"), self.text.clone(), fg);
        }
        ui.ctx.tree.close();
        let access = ui.describe(id, node, accesskit::Role::Label);
        access.value = self.text;
        response
    }
}

impl Ui<'_> {
    /// The button `id` closing the badge showing `text` in the color `color`, a circle as tall as
    /// the text: a regular button would make the badge taller. Returns whether it was pressed.
    fn badge_close(&mut self, id: Id, text: Range<u32>, color: Color) -> bool {
        let response = self.respond(id);
        let (focused, ring) = self.take_focus(id, KeySet::ACTIVATE);
        let (t, disabled) = (self.ctx.theme, self.disabled);
        let hover = self.ctx.animate(id, 0, f32::from(response.hovered));
        let tint = if response.pressed { 0.2 } else { 0.12 * hover };
        let size = self.glyph_height(t.font_size_sm);
        let style = Style::row()
            .size(size, size)
            .center()
            .rounded(size / 2.0)
            .bg(color.alpha(tint))
            .dimmed(&t, disabled)
            .focus_ring(&t, ring);
        let button = self.open(style, Content::Box);
        self.interactive(id, button);
        self.icon_leaf(IconName::Close, t.font_size_sm - 2.0, color);
        self.ctx.tree.close();
        // Named alike on every badge, and told apart by the text of the one it closes.
        let label = self.push_text(self.ctx.locale().close);
        let access = self.describe(id, button, accesskit::Role::Button);
        (access.label, access.description, access.disabled) = (label, text, disabled);
        response.clicked || self.activated(focused)
    }
}

/// An alert made by [`Ui::alert`], set up through [`Element`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.alert("3 files could not be read.").warning();
/// # });
/// ```
#[derive(Debug, Clone)]
pub struct Alert {
    text: Range<u32>,
    title: Option<Range<u32>>,
    tone: Tone,
    icon: Option<IconSource>,
    closable: bool,
}

impl<'a> Ui<'a> {
    /// A full-width message in a tinted box. The icon follows the tone unless set.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.alert("Renamed 12 files.").success();
    /// ui.alert("Two names conflict.").danger().title("Cannot rename");
    /// # });
    /// ```
    pub fn alert(&mut self, text: impl Display) -> Element<'_, 'a, Alert> {
        let text = self.push_text(text);
        let alert = Alert {
            text,
            title: None,
            tone: Tone::Neutral,
            icon: None,
            closable: false,
        };
        Element::new(self, alert)
    }
}

tones!(Alert, "ui.alert(\"Saved\")");

impl Element<'_, '_, Alert> {
    /// A bold line above the text.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.alert("Check your connection and try again.").title("Upload failed").danger();
    /// # });
    /// ```
    pub fn title(mut self, title: impl Display) -> Self {
        let range = self.ui.push_text(title);
        self.spec().title = Some(range);
        self
    }

    /// Adds a button that closes the alert. The application owns whether it shows: stop showing
    /// it once [`closed`](Self::closed) reports the button pressed.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut finished = true;
    /// # cpui::doctest::show(move |ui| {
    /// if finished && ui.alert("The upload finished.").success().closable().closed() {
    ///     finished = false;
    /// }
    /// # });
    /// ```
    pub fn closable(self) -> Self {
        self.with(|alert| alert.closable = true)
    }

    /// Shows the alert and returns whether its [close button](Self::closable) was pressed.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let closed = ui.alert("The disk is almost full.").warning().closable().closed();
    /// # });
    /// ```
    pub fn closed(self) -> bool {
        self.response().closed()
    }
}

impl Widget for Alert {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let id = ui.next_id(Kind::Badge);
        let mut response = ui.respond(id);
        let t = ui.ctx.theme;
        let (bg, fg) = self.tone.colors(&t);
        let style = Style::row()
            .w_fill()
            .items_start()
            .px(12)
            .py(10)
            .gap(10)
            .bg(bg)
            .rounded(t.radius);
        let node = ui.open(style, Content::Box);
        ui.ctx.widgets.push((id, node));
        let icon = self.icon.unwrap_or(self.tone.icon().into());
        // Beside the first line of the text, in the middle of that line.
        let line = ui.glyph_height(t.font_size);
        ui.open(Style::row().h(line).items_center(), Content::Box);
        ui.icon_slot(&icon, t.font_size + 2.0, fg);
        ui.ctx.tree.close();
        // The column may be narrower than a word too long for the line, as in a path, and text
        // that fills it then breaks that word instead of pushing past the alert.
        let column = ui.ctx.tree.nodes.len();
        ui.nested(id, |ui| {
            ui.column().w_fill().gap(2).text_color(fg).children(|ui| {
                if let Some(title) = self.title.clone() {
                    ui.text_from(title).font_bold().w_fill();
                }
                ui.text_from(self.text.clone()).w_fill();
            });
        });
        ui.ctx.tree.nodes[column].yields = true;
        if self.closable {
            // On the first line, taking no more height than it, with its icon against the padding.
            let overhang = (t.control_height_sm - line) / 2.0;
            let slot = Style::row().my(-overhang).mr(-t.spacing / 2.0);
            ui.open(slot, Content::Box);
            let close = ui.ctx.locale().close;
            response.closed = ui.nested(id.with("close"), |ui| {
                let button = ui.button(close).icon(IconName::Close).icon_only();
                button.ghost().small().tooltip(close).clicked()
            });
            ui.ctx.tree.close();
        }
        ui.ctx.tree.close();
        let access = ui.describe(id, node, accesskit::Role::Alert);
        access.value = self.text;
        if let Some(title) = self.title {
            access.label = title;
        }
        response
    }
}

/// A spinner made by [`Ui::spinner`], set up through [`Element`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.spinner().tooltip("Scanning");
/// # });
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Spinner {
    size: f32,
}

impl<'a> Ui<'a> {
    /// A spinner for work of unknown length. It redraws continuously.
    ///
    /// # Examples
    ///
    /// ```
    /// # let loading = true;
    /// # cpui::doctest::show(move |ui| {
    /// if loading {
    ///     ui.row().gap(8).children(|ui| {
    ///         ui.spinner();
    ///         ui.text("Loading…");
    ///     });
    /// }
    /// # });
    /// ```
    pub fn spinner(&mut self) -> Element<'_, 'a, Spinner> {
        let size = self.ctx.theme.font_size + 2.0;
        Element::new(self, Spinner { size })
    }

    pub(super) fn spinner_leaf(&mut self, size: f32, color: Color) {
        let elapsed = (self.ctx.now()).saturating_duration_since(self.ctx.epoch).as_secs_f32();
        let head = (elapsed * TURNS_PER_SECOND * SPOKES as f32).floor() as usize % SPOKES;
        self.canvas(size, size).decoration().paint(|p| {
            let c = size / 2.0;
            for i in 0..SPOKES {
                let angle = i as f32 / SPOKES as f32 * std::f32::consts::TAU;
                let (sin, cos) = angle.sin_cos();
                let at = |r: f32| (c + r * cos, c + r * sin);
                let age = (head + SPOKES - i) % SPOKES;
                let alpha = 1.0 - age as f32 / SPOKES as f32 * 0.85;
                p.line(
                    at(size * 0.22),
                    at(size * 0.45),
                    size * 0.1,
                    color.alpha(alpha),
                );
            }
        });
        self.ctx.repaint = true;
    }
}

impl Element<'_, '_, Spinner> {
    /// The side length in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.spinner().size(32);
    /// # });
    /// ```
    pub fn size(self, size: impl crate::style::Length) -> Self {
        self.with(|s| s.size = size.px())
    }
}

impl Widget for Spinner {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let id = ui.peek_id(Kind::Canvas);
        let color = ui.text_color.unwrap_or(ui.ctx.theme.muted_foreground);
        let response = ui.respond(id);
        ui.spinner_leaf(self.size, color);
        if let Some(&(_, node)) = ui.ctx.widgets.last() {
            ui.describe(id, node, accesskit::Role::ProgressIndicator);
        }
        response
    }
}

/// A key cap made by [`Ui::kbd`], set up through [`Element`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// ui.kbd("Esc").tooltip("Closes the dialog");
/// # });
/// ```
#[derive(Debug, Clone)]
pub struct Kbd {
    text: Range<u32>,
}

impl<'a> Ui<'a> {
    /// A key or shortcut drawn as a key cap.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Shortcut;
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().gap(6).text_sm().muted().children(|ui| {
    ///     ui.text("Search with");
    ///     ui.kbd(Shortcut::command('k'));
    /// });
    /// # });
    /// ```
    pub fn kbd(&mut self, key: impl Display) -> Element<'_, 'a, Kbd> {
        let text = self.push_text(key);
        Element::new(self, Kbd { text })
    }
}

impl Widget for Kbd {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        let id = ui.next_id(Kind::Badge);
        let response = ui.respond(id);
        let t = ui.ctx.theme;
        // A soft cap as tall as a line of small text, and at least as wide: one key is square.
        let cap = t.font_size_sm + 8.0;
        let style = Style::row().h(cap).min_w(cap).px(5).center().bg(t.muted).rounded(t.radius_sm);
        let node = ui.open(style, Content::Box);
        ui.decoration(id, node);
        ui.nested(id, |ui| {
            // The interface's face: its key symbols sit on the line with the letters.
            let text = ui.text_from(self.text.clone()).text_sm().font_medium();
            text.text_color(t.muted_foreground);
        });
        ui.ctx.tree.close();
        let access = ui.describe(id, node, accesskit::Role::Label);
        access.value = self.text;
        response
    }
}

/// An empty state made by [`Ui::empty`], declared on drop or by [`children`](Empty::children).
///
/// # Examples
///
/// ```
/// # use cpui::IconName;
/// # cpui::doctest::show(move |ui| {
/// ui.empty("No results").icon(IconName::Search).description("Try another word.");
/// # });
/// ```
pub struct Empty<'u, 'a> {
    ui: &'u mut Ui<'a>,
    title: Range<u32>,
    description: Option<Range<u32>>,
    icon: Option<IconSource>,
    shown: bool,
}

impl<'a> Ui<'a> {
    /// A placeholder for missing content: icon, title, description and actions, centered in the
    /// rest of the container.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// ui.empty("No files yet")
    ///     .icon(IconName::Folder)
    ///     .description("Drop files on the window, or open a folder.")
    ///     .children(|ui| {
    ///         ui.button("Open folder").primary();
    ///     });
    /// # });
    /// ```
    pub fn empty(&mut self, title: impl Display) -> Empty<'_, 'a> {
        let title = self.push_text(title);
        Empty {
            ui: self,
            title,
            description: None,
            icon: None,
            shown: false,
        }
    }
}

impl<'a> Empty<'_, 'a> {
    /// A large muted icon above the title.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// ui.empty("Inbox zero").icon(IconName::Check);
    /// # });
    /// ```
    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Small centered, wrapping text below the title.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.empty("No notes").description("Notes you write appear here.");
    /// # });
    /// ```
    pub fn description(mut self, text: impl Display) -> Self {
        self.description = Some(self.ui.push_text(text));
        self
    }

    /// Declares the empty state, with the actions declared by `f` below the description.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.empty("No projects").children(|ui| {
    ///     ui.button("New project").primary();
    /// });
    /// # });
    /// ```
    pub fn children<R>(mut self, f: impl FnOnce(&mut Ui<'a>) -> R) -> R {
        self.build(f, true)
    }

    /// Without `actions`, no action area or its gap.
    fn build<R>(&mut self, f: impl FnOnce(&mut Ui<'a>) -> R, actions: bool) -> R {
        self.shown = true;
        let t = self.ui.ctx.theme;
        let (title, description, icon) = (
            self.title.clone(),
            self.description.clone(),
            self.icon.clone(),
        );
        let outer = Style::column().fill().center().p(t.spacing * 3.0);
        self.ui.container(outer).children(|ui| {
            let inner = Style::column().max_w(t.wider(400.0)).items_center();
            ui.container(inner).children(|ui| {
                // The icon sits in a tile, as a picture of what is missing.
                if let Some(icon) = icon {
                    let tile = Style::row().w(40).h(40).center().rounded(t.radius_lg).bg(t.muted);
                    ui.container(tile).children(|ui| {
                        ui.icon_slot(&icon, 22.0, t.foreground);
                    });
                    ui.container(Style::default().h(t.spacing * 2.0));
                }
                let title = ui.text_from(title).text_px(t.font_size_heading).font_medium();
                title.text_align(Align::Center);
                if let Some(text) = description {
                    ui.container(Style::default().h(t.spacing * 0.75));
                    ui.text_from(text).text_sm().muted().text_align(Align::Center);
                }
                if actions {
                    ui.container(Style::default().h(t.spacing * 3.0));
                    ui.row().gap(t.spacing).children(f)
                } else {
                    f(ui)
                }
            })
        })
    }
}

impl Drop for Empty<'_, '_> {
    fn drop(&mut self) {
        if !self.shown && !std::thread::panicking() {
            self.build(|_| {}, false);
        }
    }
}

#[cfg(test)]
mod tests;
