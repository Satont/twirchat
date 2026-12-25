//! Toasts, queued by the framework and shown at an edge of the window for a while.

use std::fmt::Display;
use std::hash::Hash;
use std::ops::Range;
use std::time::Duration;

use super::collapsible::REVEAL;
use super::{IconName, IconSource, Tone, Ui};
use crate::action::{Action, ActionKey};
use crate::id::Id;
use crate::input::{Key, KeySet};
use crate::motion::MotionEffect;
use crate::platform::Instant;
use crate::style::{Edges, Style};
use cpui_render::Rect;

const DURATION: Duration = Duration::from_secs(4);
const DURATION_WITH_ACTION: Duration = Duration::from_secs(8);
/// Older toasts wait, with their timers running.
const VISIBLE: usize = 3;
/// Width of a toast in logical pixels at a text scale of 1, unless the window is narrow.
const WIDTH: f32 = 360.0;
/// Below this window width (logical pixels), toasts fill it.
const NARROW: f32 = 480.0;
const MARGIN: f32 = 16.0;
/// How far each older toast shows behind the one in front of it while the stack is closed.
const PEEK: f32 = 10.0;
/// How much narrower each older toast is on each side while the stack is closed.
const INSET: f32 = 12.0;
/// How far from outside its edge a toast comes in.
const ENTER: f32 = 24.0;
/// Size of the close button, and how far it reaches outside the toast's corner.
const CLOSE: f32 = 18.0;
const CLOSE_OUT: f32 = 6.0;

/// Where toasts show in the window, set with [`Ui::set_toast_position`].
///
/// # Examples
///
/// ```
/// # use cpui::ToastPosition;
/// # cpui::doctest::show(move |ui| {
/// ui.set_toast_position(ToastPosition::TopCenter);
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ToastPosition {
    /// At the top, on the left.
    TopLeft,
    /// At the top, in the middle.
    TopCenter,
    /// At the top, on the right.
    TopRight,
    /// At the bottom, on the left.
    BottomLeft,
    /// At the bottom, in the middle.
    BottomCenter,
    /// At the bottom, on the right.
    #[default]
    BottomRight,
}

impl ToastPosition {
    fn top(self) -> bool {
        use ToastPosition::*;
        matches!(self, TopLeft | TopCenter | TopRight)
    }
}

#[derive(Debug)]
pub(crate) struct Entry {
    id: Id,
    title: String,
    description: String,
    tone: Tone,
    icon: Option<IconSource>,
    action: Option<(String, ActionKey)>,
    /// `None` stays until closed.
    duration: Option<Duration>,
    /// `None` while paused or without a duration.
    deadline: Option<Instant>,
    /// Time remaining while paused.
    left: Duration,
    closing: bool,
    /// Removed once a closing toast reaches 0.
    opacity: f32,
    /// The action and close buttons, used to tell whether focus is in the toast.
    buttons: [Option<Id>; 2],
    /// Height of the content, once laid out.
    natural: f32,
    /// Where it was last asked to be: distance from the edge, height and inset on each side. A
    /// closing toast fades there.
    place: (f32, f32, f32),
    /// Among the newest three.
    shows: bool,
    /// Its content shows: it is the newest, or the stack is open.
    leads: bool,
}

/// How one toast is drawn this frame.
struct Card {
    /// In the overlay, inside the window's margin.
    rect: Rect,
    opacity: f32,
    /// Opacity of the content.
    content: f32,
}

fn toast_id(key: impl Hash) -> Id {
    Id::ROOT.with(("toast", key))
}

/// A toast being set up, created by [`Ui::toast`] and added to the window when dropped.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// if ui.button("Save").clicked() {
///     ui.toast("Saved").success();
/// }
/// # });
/// ```
pub struct Toast<'u, 'a> {
    ui: &'u mut Ui<'a>,
    title: Range<u32>,
    description: Option<Range<u32>>,
    tone: Tone,
    icon: Option<IconSource>,
    action: Option<(Range<u32>, ActionKey)>,
    key: Option<Id>,
    duration: Option<Option<Duration>>,
}

impl<'a> Ui<'a> {
    /// Shows a short message at an edge of the window for a few seconds: the bottom right, or
    /// where [`set_toast_position`](Ui::set_toast_position) puts it.
    ///
    /// Call once per event. Reusing the key (by default the text) of a visible toast updates and
    /// restarts it, so a toast declared every frame stays. The newest three show as a stack: the
    /// newest in front, with the edges of the two before it behind. The pointer on the stack, or
    /// focus in it, opens it to show each in full, and pauses the timers. Older ones wait and
    /// come back as those close. A toast shows its close button while the pointer is on it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Copy link").clicked() {
    ///     ui.copy_text("https://example.com");
    ///     ui.toast("Link copied");
    /// }
    /// # });
    /// ```
    pub fn toast(&mut self, text: impl Display) -> Toast<'_, 'a> {
        let title = self.push_text(text);
        Toast {
            ui: self,
            title,
            description: None,
            tone: Tone::Neutral,
            icon: None,
            action: None,
            key: None,
            duration: None,
        }
    }

    /// Sets where toasts show, for the ones showing and those to come. The bottom right by
    /// default.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::ToastPosition;
    /// # cpui::doctest::show(move |ui| {
    /// ui.set_toast_position(ToastPosition::TopRight);
    /// ui.toast("Saved");
    /// # });
    /// ```
    pub fn set_toast_position(&mut self, position: ToastPosition) {
        self.ctx.toast_position = position;
    }

    /// Keeps toasts clear of bars the app draws along the edges of the window: each of `insets`
    /// is how far one reaches in from its edge, such as the height of a title bar drawn with
    /// [`Options::decorations`](crate::Options::decorations) off. Toasts keep clear of the safe
    /// area and of an [integrated title bar](crate::Options::integrated_title_bar) on their own.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Edges, ToastPosition};
    /// # cpui::doctest::show(move |ui| {
    /// ui.row().w_fill().h(40).drag_window().children(|ui| {
    ///     ui.text("Notes");
    /// });
    /// ui.set_toast_position(ToastPosition::TopCenter);
    /// ui.set_toast_insets(Edges { top: 40.0, ..Edges::default() });
    /// # });
    /// ```
    pub fn set_toast_insets(&mut self, insets: Edges) {
        self.ctx.toast_insets = insets;
    }

    /// Closes the toast with the key `key`, which without [`Toast::key`] is its text.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut done = false;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Uploading…").key("upload").persistent();
    /// if done {
    ///     ui.close_toast("upload");
    /// }
    /// # });
    /// ```
    pub fn close_toast(&mut self, key: impl Hash) {
        let id = toast_id(key);
        if let Some(t) = self.ctx.toasts.iter_mut().find(|t| t.id == id) {
            t.closing = true;
        }
    }
}

impl Toast<'_, '_> {
    /// A second line in smaller muted text.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Upload failed").description("Check your connection.").danger();
    /// # });
    /// ```
    pub fn description(mut self, text: impl Display) -> Self {
        self.description = Some(self.ui.push_text(text));
        self
    }

    /// Sets the tone: the icon's color, and the icon itself unless one is set.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Tone;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Synced").tone(Tone::Success);
    /// # });
    /// ```
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    /// The accent color.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Update available").primary();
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
    /// ui.toast("Saved").success();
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
    /// ui.toast("Disk almost full").warning();
    /// # });
    /// ```
    pub fn warning(self) -> Self {
        self.tone(Tone::Warning)
    }

    /// The danger color. Screen readers announce the toast at once.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Could not save").danger();
    /// # });
    /// ```
    pub fn danger(self) -> Self {
        self.tone(Tone::Danger)
    }

    /// The icon before the text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Starred").icon(IconName::Star);
    /// # });
    /// ```
    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Adds a button, such as Undo, that triggers `action` and closes the toast.
    ///
    /// The default duration becomes 8 seconds. A disabled action disables the button.
    ///
    /// # Examples
    ///
    /// ```
    /// cpui::actions! {
    ///     enum Command {
    ///         Undo = "undo",
    ///     }
    /// }
    ///
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Delete").danger().clicked() {
    ///     ui.toast("Note deleted").action("Undo", Command::Undo);
    /// }
    /// if ui.action(Command::Undo) {
    ///     // Restore the note.
    /// }
    /// # });
    /// ```
    pub fn action<A: Action>(mut self, label: impl Display, action: A) -> Self {
        let label = self.ui.push_text(label);
        self.action = Some((label, ActionKey::of(action)));
        self
    }

    /// Identifies the toast by `key` instead of its text.
    ///
    /// # Examples
    ///
    /// ```
    /// # let percent = 40;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast(format_args!("Uploading… {percent}%")).key("upload");
    /// # });
    /// ```
    pub fn key(mut self, key: impl Hash) -> Self {
        self.key = Some(toast_id(key));
        self
    }

    /// How long the toast shows: 4 seconds by default, 8 with an action.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::time::Duration;
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Reconnected").duration(Duration::from_secs(2));
    /// # });
    /// ```
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = Some(Some(duration));
        self
    }

    /// Keeps the toast until its close button or [`Ui::close_toast`] closes it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.toast("Offline").description("Changes are saved on this device.").persistent();
    /// # });
    /// ```
    pub fn persistent(mut self) -> Self {
        self.duration = Some(None);
        self
    }
}

impl Drop for Toast<'_, '_> {
    fn drop(&mut self) {
        let ctx = &mut *self.ui.ctx;
        let now = ctx.now();
        let text = |range: &Range<u32>| &ctx.strings[range.start as usize..range.end as usize];
        let id = self.key.unwrap_or_else(|| toast_id(text(&self.title)));
        let duration = self.duration.unwrap_or(Some(if self.action.is_some() {
            DURATION_WITH_ACTION
        } else {
            DURATION
        }));
        let index = match ctx.toasts.iter().position(|t| t.id == id) {
            Some(i) => i,
            None => {
                ctx.toasts.push(Entry {
                    id,
                    title: String::new(),
                    description: String::new(),
                    tone: Tone::Neutral,
                    icon: None,
                    action: None,
                    duration: None,
                    deadline: None,
                    left: Duration::ZERO,
                    closing: false,
                    opacity: 0.0,
                    buttons: [None; 2],
                    natural: 0.0,
                    place: (0.0, 0.0, 0.0),
                    shows: true,
                    leads: true,
                });
                ctx.animate_slower_effect(id, 0, 0.0, 1.0, MotionEffect::Popup);
                ctx.toasts.len() - 1
            }
        };
        let (title, description) = (self.title.clone(), self.description.clone());
        let action = self.action.as_ref().map(|(label, key)| (label.clone(), *key));
        let strings = std::mem::take(&mut ctx.strings);
        let t = &mut ctx.toasts[index];
        t.title.clear();
        t.title.push_str(&strings[title.start as usize..title.end as usize]);
        t.description.clear();
        if let Some(d) = description {
            t.description.push_str(&strings[d.start as usize..d.end as usize]);
        }
        t.action = action.map(|(label, key)| {
            let mut text = t.action.take().map(|(s, _)| s).unwrap_or_default();
            text.clear();
            text.push_str(&strings[label.start as usize..label.end as usize]);
            (text, key)
        });
        ctx.strings = strings;
        (t.tone, t.icon, t.duration, t.closing) = (self.tone, self.icon.take(), duration, false);
        t.left = duration.unwrap_or_default();
        t.deadline = duration.map(|d| now + d);
    }
}

impl Ui<'_> {
    /// Advances the timers and declares the toasts. Runs after the application's UI.
    pub(crate) fn toasts(&mut self) {
        if self.ctx.toasts.is_empty() {
            return;
        }
        let now = self.ctx.now();
        let pointer = self.ctx.input.pointer;
        let focus = self.ctx.focus;
        let focused = |t: &Entry| focus.is_some() && t.buttons.contains(&focus);
        // The pointer on the stack, or focus in it, opens it and stops the timers. The stack is
        // the toasts and the gaps between them.
        let around =
            (self.ctx.toasts.iter())
                .filter_map(|t| self.ctx.full_rect_of(t.id))
                .reduce(|a, b| {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    Rect::new(
                        x,
                        y,
                        a.right().max(b.right()) - x,
                        a.bottom().max(b.bottom()) - y,
                    )
                });
        let on_stack = pointer.zip(around).is_some_and(|((x, y), r)| r.contains(x, y));
        let paused = on_stack || self.ctx.toasts.iter().any(focused);
        // Escape closes the toast holding focus.
        if self.ctx.input.keys.contains(&Key::Escape)
            && let Some(t) = self.ctx.toasts.iter_mut().find(|t| focused(t))
        {
            t.closing = true;
            self.ctx.input.keys.retain(|&k| k != Key::Escape);
        }
        // Older toasts past the limit, at the front of the queue.
        let hidden = self.ctx.toasts.len().saturating_sub(VISIBLE);
        let mut wake: Option<Instant> = None;
        for t in self.ctx.toasts.iter_mut() {
            if t.closing || t.duration.is_none() {
                continue;
            }
            if paused {
                if let Some(deadline) = t.deadline.take() {
                    t.left = deadline.saturating_duration_since(now);
                }
                continue;
            }
            let deadline = *t.deadline.get_or_insert(now + t.left);
            if deadline <= now {
                t.closing = true;
            } else {
                wake = Some(wake.map_or(deadline, |w| w.min(deadline)));
            }
        }
        if let Some(at) = wake {
            self.ctx.wake_at(at);
        }
        // Hidden toasts close without fading.
        let mut i = 0;
        self.ctx.toasts.retain(|t| {
            let keep = !(t.closing && i < hidden);
            i += 1;
            keep
        });
        self.build_toasts(paused);
    }

    /// Declares the toasts in a full-window, pointer-transparent overlay: the newest three, and
    /// those on their way in or out.
    ///
    /// Closed, the stack shows the newest toast with the edges of two older ones behind it;
    /// `open`, each one in full, the newest nearest the window's edge. Every toast eases to
    /// where it belongs, whatever changed: a new toast, one closing, or the stack opening.
    fn build_toasts(&mut self, open: bool) {
        let t = self.ctx.theme;
        let (safe, own) = (self.ctx.insets, self.ctx.toast_insets);
        let bar = self.ctx.title_bar_insets.height;
        let (window, height) = self.renderer.logical_size();
        let narrow = window < NARROW;
        let position = self.ctx.toast_position;
        // The safe area, a title bar and the app's own bars overlap at an edge: the deepest counts.
        let padding = Edges {
            left: safe.left.max(own.left) + MARGIN,
            top: safe.top.max(bar).max(own.top) + MARGIN,
            right: safe.right.max(own.right) + MARGIN,
            bottom: safe.bottom.max(own.bottom) + MARGIN,
        };
        let inner = (
            (window - padding.left - padding.right).max(0.0),
            (height - padding.top - padding.bottom).max(0.0),
        );
        let width = if narrow {
            inner.0
        } else {
            t.wider(WIDTH).min(inner.0)
        };
        use ToastPosition::*;
        let left = match position {
            TopLeft | BottomLeft => 0.0,
            TopCenter | BottomCenter => (inner.0 - width) / 2.0,
            TopRight | BottomRight => inner.0 - width,
        };
        let mut entries = std::mem::take(&mut self.ctx.toasts);
        // From the newest: how many are in front of each, and how tall those are together.
        // Closed, all are as tall as the newest one that has been measured.
        let front = entries.iter().rev().find(|e| !e.closing && e.natural > 0.0);
        let front = front.map_or(0.0, |e| e.natural);
        let (mut depth, mut before) = (0, 0.0);
        for entry in entries.iter_mut().rev() {
            if entry.closing {
                continue;
            }
            let behind = depth.min(VISIBLE - 1) as f32;
            entry.place = match open {
                true => (before, entry.natural, 0.0),
                false => (behind * PEEK, front, behind * INSET),
            };
            entry.shows = depth < VISIBLE;
            entry.leads = open || depth == 0;
            depth += 1;
            before += entry.natural + t.spacing;
        }
        let viewport = Style::stack().padding(padding);
        let place = crate::layout::Place::Fill;
        self.float_layer(place, viewport, false, |ui| {
            // Oldest first, so that newer ones lie over them.
            for entry in &mut entries {
                let show = !entry.closing && entry.shows;
                let target = if show { 1.0 } else { 0.0 };
                let shown =
                    ui.ctx.animate_slower_effect(entry.id, 0, target, REVEAL, MotionEffect::Popup);
                entry.opacity = shown;
                if shown <= 0.0 && !show {
                    continue;
                }
                let measured = entry.natural > 0.0;
                // Before it is measured it is not seen, and waits outside the edge to come in.
                let (offset, height, inset) = match measured {
                    true => entry.place,
                    false => (-ENTER, 0.0, entry.place.2),
                };
                let offset =
                    ui.ctx.animate_length_effect(entry.id, 1, offset, REVEAL, MotionEffect::Popup);
                let inset =
                    ui.ctx.animate_length_effect(entry.id, 3, inset, REVEAL, MotionEffect::Popup);
                let height = match measured {
                    true => ui.ctx.animate_length_effect(
                        entry.id,
                        2,
                        height,
                        REVEAL,
                        MotionEffect::Popup,
                    ),
                    false => 0.0,
                };
                let content = ui.ctx.animate_slower_effect(
                    entry.id,
                    4,
                    f32::from(entry.leads),
                    REVEAL,
                    MotionEffect::Popup,
                );
                let y = match position.top() {
                    true => offset,
                    false => inner.1 - offset - height,
                };
                let card = Card {
                    rect: Rect::new(left + inset, y, width - 2.0 * inset, height),
                    opacity: if measured { shown } else { 0.0 },
                    content,
                };
                ui.toast_card(entry, card);
            }
        });
        entries.retain(|e| !(e.closing && e.opacity <= 0.0));
        self.ctx.toasts = entries;
    }

    fn toast_card(&mut self, entry: &mut Entry, card: Card) {
        let t = self.ctx.theme;
        let Rect { x, y, w, h } = card.rect;
        // A box of the height the stack gives it; the content keeps its own, and shows only
        // while the toast leads or the stack is open.
        let style = Style::stack()
            .w(w)
            .h(h)
            .offset(x, y)
            .bg(t.surface)
            .border(1, t.border)
            .rounded(t.radius_lg)
            .shadow(16, 4, t.shadow)
            .opacity(card.opacity);
        let node = self.open(style, crate::element::Content::Box);
        self.ctx.widgets.push((entry.id, node));
        let inside = entry.id.with("content");
        if let Some(rect) = self.ctx.full_rect_of(inside) {
            entry.natural = rect.h;
        }
        let pointer = self.ctx.input.pointer;
        let over = self.ctx.full_rect_of(entry.id).zip(pointer);
        let over = over.is_some_and(|(r, (x, y))| r.contains(x, y));
        let focus = self.ctx.focus;
        let focused = focus.is_some() && entry.buttons.contains(&focus);
        let style = Style::row()
            .w(w)
            .items_center()
            .p(t.spacing * 1.5)
            .gap(t.spacing * 1.5)
            .opacity(card.content);
        let content = self.open(style, crate::element::Content::Box);
        self.ctx.widgets.push((inside, content));
        let within = (self.ctx.widgets.len(), self.ctx.focusables.len());
        let icon = entry.icon.clone().or(match entry.tone {
            Tone::Neutral => None,
            tone => Some(tone.icon().into()),
        });
        let title = self.push_text(&entry.title);
        let description =
            (!entry.description.is_empty()).then(|| self.push_text(&entry.description));
        let action = entry.action.as_ref().map(|(label, key)| (self.push_text(label), *key));
        let fg = entry.tone.colors(&t).1;
        entry.buttons = [None; 2];
        self.nested(entry.id, |ui| {
            if let Some(icon) = icon {
                ui.icon_slot(&icon, t.font_size + 2.0, fg);
            }
            ui.column().w_fill().gap(2).children(|ui| {
                ui.text_from(title.clone());
                if let Some(d) = description.clone() {
                    ui.text_from(d).text_sm().muted();
                }
            });
            if let Some((label, key)) = action {
                let enabled = ui.ctx.action_enabled(key);
                let button = ui.button_from(label).small().disabled(!enabled);
                let response = button.response();
                entry.buttons[0] = Some(response.id());
                if response.clicked() {
                    ui.ctx.trigger(key);
                    entry.closing = true;
                }
            }
        });
        self.ctx.tree.close();
        // The close button sits on the corner, and shows while the pointer or focus is on the
        // toast.
        let leads = card.content >= 0.5;
        let reveal = self.ctx.animate(entry.id, 5, f32::from(leads && (over || focused)));
        let corner = Style::default().offset(w - CLOSE + CLOSE_OUT, -CLOSE_OUT).opacity(reveal);
        self.open(corner, crate::element::Content::Box);
        // A small round button of its own: a regular one would be too heavy on a corner. An id of
        // its own keeps it apart from the action button, with or without an action.
        let id = entry.id.with("close");
        let response = self.respond(id);
        let (focused, ring) = self.take_focus(id, KeySet::ACTIVATE);
        let hover = self.ctx.animate(id, 0, f32::from(response.hovered));
        let style = Style::row()
            .size(CLOSE, CLOSE)
            .center()
            .rounded(CLOSE / 2.0)
            .bg(t.surface)
            .border(1, t.border.mix(t.border_strong, hover))
            .focus_ring(&t, ring);
        let button = self.open(style, crate::element::Content::Box);
        self.interactive(id, button);
        if leads && !entry.closing {
            self.ctx.reveal_on_focus.push((id, node));
        }
        let color = t.muted_foreground.mix(t.foreground, hover);
        self.icon_leaf(IconName::Close, 10.0, color);
        self.ctx.tree.close();
        let label = self.push_text(self.ctx.locale.close);
        self.describe(id, button, accesskit::Role::Button).label = label;
        entry.buttons[1] = Some(id);
        if response.clicked || self.activated(focused) {
            entry.closing = true;
        }
        self.ctx.tree.close();
        self.ctx.tree.close();
        if !leads {
            // Behind another toast: nothing in it can be pointed at or focused.
            self.ctx.widgets.truncate(within.0);
            self.ctx.focusables.truncate(within.1);
        }
        let role = accesskit::Role::Status;
        let access = self.describe(entry.id, node, role);
        access.label = title;
        if let Some(d) = description {
            access.description = d;
        }
        access.live = Some(if entry.tone == Tone::Danger {
            accesskit::Live::Assertive
        } else {
            accesskit::Live::Polite
        });
    }
}

#[cfg(test)]
mod tests;
