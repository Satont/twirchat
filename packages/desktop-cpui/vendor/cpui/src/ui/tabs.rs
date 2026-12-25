use std::fmt::Display;
use std::ops::Range;

use super::collapsible::REVEAL;
use super::{Element, IconName, Kind, Response, Ui, Widget};
use crate::context::scroll_px;
use crate::element::Content;
use crate::id::Id;
use crate::input::{Key, KeySet, Shortcut};
use crate::style::Style;
use crate::theme::Theme;

/// A tab bar, declared with [`Ui::tabs`].
///
/// # Examples
///
/// ```
/// # let mut page = 0;
/// # cpui::doctest::show(move |ui| {
/// ui.tabs(&mut page, &[(0, "General"), (1, "Advanced")]).disabled(true);
/// # });
/// ```
#[derive(Debug)]
pub struct Tabs<'v, V, T> {
    value: &'v mut V,
    tabs: &'v [(V, T)],
    line: bool,
    off: (u32, u32),
    closed: Option<&'v mut Option<V>>,
}

impl<'a> Ui<'a> {
    /// A tab bar choosing one of `tabs`.
    ///
    /// The tab matching `value` is selected; clicking another sets `value`. While focused, Left and
    /// Right switch tabs, and Home and End go to the first and the last. Declare the page content
    /// after it.
    ///
    /// # Examples
    ///
    /// ```
    /// #[derive(PartialEq, Clone, Copy)]
    /// enum Page {
    ///     General,
    ///     Privacy,
    /// }
    /// # let mut page = Page::General;
    /// # cpui::doctest::show(move |ui| {
    /// ui.tabs(&mut page, &[(Page::General, "General"), (Page::Privacy, "Privacy")]);
    /// match page {
    ///     Page::General => ui.text("General settings"),
    ///     Page::Privacy => ui.text("Privacy settings"),
    /// };
    /// # });
    /// ```
    pub fn tabs<'u, V: PartialEq + Clone, T: Display>(
        &'u mut self,
        value: &'u mut V,
        tabs: &'u [(V, T)],
    ) -> Element<'u, 'a, Tabs<'u, V, T>> {
        let tabs = Tabs {
            value,
            tabs,
            line: false,
            off: (0, 0),
            closed: None,
        };
        Element::new(self, tabs)
    }
}

impl<'v, V: PartialEq + Clone, T: Display> Element<'_, '_, Tabs<'v, V, T>> {
    /// Gives each tab a button that closes it, as the tabs of open files have. A click there, a
    /// middle click on the tab, or Delete while the tab bar has the keyboard (Backspace too on
    /// Apple platforms) writes the tab's value to `closed`. It stays until the app removes it,
    /// which it may do later, as after asking to save. Once the selected tab is gone, the one
    /// in its place is selected, in the next pass: look the value up without assuming it is
    /// there. A [disabled](Self::disabled_tabs) tab has no button.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut file = 1;
    /// # cpui::doctest::show(move |ui| {
    /// let mut open = vec![(1, "notes.txt"), (2, "todo.txt")];
    /// let mut closed = None;
    /// ui.tabs(&mut file, &open).closable(&mut closed);
    /// if let Some(closed) = closed {
    ///     open.retain(|&(id, _)| id != closed);
    /// }
    /// # });
    /// ```
    pub fn closable(self, closed: &'v mut Option<V>) -> Self {
        self.with(|t| t.closed = Some(closed))
    }

    /// Disables the tabs of these values: they are dimmed, cannot be pressed, and the arrow
    /// keys pass over them. The app may still show one of them.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut page = 0;
    /// # let signed_out = true;
    /// # cpui::doctest::show(move |ui| {
    /// let tabs = [(0, "General"), (1, "Sync")];
    /// let locked: &[i32] = if signed_out { &[1] } else { &[] };
    /// ui.tabs(&mut page, &tabs).disabled_tabs(locked);
    /// # });
    /// ```
    pub fn disabled_tabs(mut self, values: &[V]) -> Self {
        let mut tabs: &[(V, T)] = &[];
        self = self.with(|t| tabs = t.tabs);
        let off = self.ui.note_off(tabs, values);
        self.with(|t| t.off = off)
    }

    /// The line variant, suited to page headers: no background, a line under the selected tab.
    ///
    /// The default is a raised card.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut page = 0;
    /// # cpui::doctest::show(move |ui| {
    /// ui.tabs(&mut page, &[(0, "Overview"), (1, "Activity"), (2, "Settings")]).line();
    /// # });
    /// ```
    pub fn line(self) -> Self {
        self.with(|t| t.line = true)
    }
}

impl<V: PartialEq + Clone, T: Display> Widget for Tabs<'_, V, T> {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.ctx.composite = true;
        let Tabs {
            value,
            tabs,
            line,
            off,
            closed,
        } = self;
        let id = ui.next_id(Kind::Tabs);
        let disabled = ui.disabled;
        let mut response = ui.respond(id);
        let mut keys = KeySet::of(&[Key::Left, Key::Right, Key::Home, Key::End]);
        let closes = closed.is_some();
        if closes {
            keys = keys.union(KeySet::of(CLOSE_KEYS));
        }
        let (focused, ring) = ui.take_focus(id, keys);
        let t = ui.ctx.theme;
        let mut current = tabs.iter().position(|(v, _)| v == value);
        // The selected tab of a closable bar is gone: the one in its place takes over.
        if closes
            && current.is_none()
            && let Some(at) = ui.local((id, "at"), || None::<usize>)
        {
            let on = |&n: &usize| !ui.is_off(off, n);
            let at = at.min(tabs.len());
            current = (at..tabs.len()).find(on).or_else(|| (0..at).rfind(on));
            response.changed |= current.is_some();
        }
        if focused && !tabs.is_empty() {
            let changed;
            let ends = Some((Key::Home, Key::End));
            let keys = (Key::Left, Key::Right);
            (current, changed) = ui.arrow_choice(keys, ends, current, tabs.len(), off);
            response.changed |= changed;
        }
        let mut closing = None;
        if focused && closes && ui.ctx.input.widget_keys().iter().any(|k| CLOSE_KEYS.contains(k)) {
            closing = current;
        }
        // The tabs lie over one mark, which slides to the selected tab.
        let pad = if line { 0.0 } else { 3.0 };
        let style = Style::stack().h(t.control_height);
        let style = if line {
            style.rounded(t.radius_sm)
        } else {
            style.bg(t.muted).rounded(t.radius)
        };
        let style = style.focus_ring(&t, ring).dimmed(&t, disabled);
        let strip = id.with("strip");
        let selected =
            current.map(|i| ui.nested(id.with(("key", i)), |ui| ui.peek_id(Kind::Button)));
        ui.show_tab(strip, id, selected, pad);
        let state = ui.scroll_state(strip, false);
        let node = ui.open(style, Content::Box);
        ui.interactive(id, node);
        // The tabs scroll across inside the bar where they do not fit, and are clipped only
        // then, so that the selected one's shadow is otherwise whole. A column, so that clipping
        // it does not keep the tabs from sizing it.
        let view = Style::column().w_fill().h_fill().p(pad).items_start();
        let view = Style {
            clip: state.overflows(),
            ..view.rounded(if line { t.radius_sm } else { t.radius })
        };
        let view = ui.open(view, Content::Box);
        let scale = ui.effective_scale();
        ui.ctx.tree.nodes[view as usize].scroll = (scroll_px(state.offset, scale), 0);
        ui.ctx.scrollers.push((strip, view, true));
        ui.pan(view);
        let mut chosen = None;
        ui.nested(id, |ui| {
            let inset = if line { t.spacing * 1.5 } else { 0.0 };
            // The mark and the tabs, which scroll together.
            let row = ui.open(Style::stack().h_fill(), Content::Box);
            ui.widget(strip, row, true);
            // A disabled tab draws its own mark, dimmed with it.
            let on = !disabled && current.is_some_and(|i| !ui.is_off(off, i));
            let at = (selected.filter(|_| on)).and_then(|item| slide(ui, strip, item, 0.0, inset));
            let slides = at.is_some();
            if let Some((x, w, h)) = at {
                let mark = Style::default().w(w);
                let mark = if line {
                    let mark = mark.h(LINE).offset(x, h - LINE);
                    mark.bg(t.foreground).rounded(LINE / 2.0)
                } else {
                    card(&t).w(w).h(h).offset(x, 0)
                };
                let element = if line { Content::Rule } else { Content::Box };
                ui.leaf(mark, (0.0, 0.0), element);
            }
            ui.open(Style::row().h_fill().gap(4).items_stretch(), Content::Box);
            for (i, (_, label)) in tabs.iter().enumerate() {
                let text = ui.push_text(label);
                let look = (Some(i) == current, line, slides);
                let (outer, locked) = (ui.disabled, ui.is_off(off, i));
                ui.disabled |= locked;
                // Dimmed on its own only where the whole list is not.
                let closable = closes && !locked;
                let (tab, close) =
                    ui.key(i, |ui| tab(ui, text, look, (locked && !outer, closable)));
                if tab.clicked {
                    chosen = Some(i);
                }
                if closable && (close || tab.middle_clicked) {
                    closing = Some(i);
                }
                ui.disabled = outer;
            }
            ui.ctx.tree.close();
            ui.ctx.tree.close();
        });
        ui.ctx.tree.close();
        ui.ctx.tree.close();
        if let Some(i) = chosen {
            response.changed |= Some(i) != current;
            current = Some(i);
        }
        if let (Some(i), Some(closed)) = (closing.filter(|&i| !ui.is_off(off, i)), closed) {
            *closed = Some(tabs[i].0.clone());
            // The tabs may be declared again without it.
            ui.ctx.relayout = true;
        }
        if closes && current.is_some() {
            ui.local_mut((id, "at"), || None, |at| *at = current);
        }
        if response.changed
            && let Some(i) = current
        {
            *value = tabs[i].0.clone();
        }
        ui.describe(id, node, accesskit::Role::TabList);
        response
    }
}

const LINE: f32 = 2.0;
/// The button closing a tab, and the space between the tab's name and it.
const CLOSE: f32 = 18.0;
const CLOSE_GAP: f32 = 3.0;
/// The keys closing the selected tab: the key that deletes is Backspace on Apple keyboards.
const CLOSE_KEYS: &[Key] = if cfg!(any(target_os = "macos", target_os = "ios")) {
    &[Key::Delete, Key::Backspace]
} else {
    &[Key::Delete]
};

impl Ui<'_> {
    /// Scrolls the tab bar `list` to show the tab `selected` once the selection moves, or the
    /// tab's place or width or the bar's width change. Scrolled elsewhere by the user since, it
    /// stays.
    fn show_tab(&mut self, strip: Id, list: Id, selected: Option<Id>, pad: f32) {
        let Some(tab) = selected else {
            return;
        };
        let (Some(bar), Some(rect), Some(row)) = (
            self.ctx.local_rect_of(list),
            self.ctx.local_rect_of(tab),
            self.ctx.local_rect_of(strip),
        ) else {
            // Not laid out yet: the next pass shows it.
            self.ctx.relayout = true;
            return;
        };
        // The tab's place within the scrolled row, which scrolling does not change.
        let seen = (tab, [rect.x - row.x, rect.w, bar.w]);
        let same = |a: &[f32; 3], b: &[f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
        let shown = self.local_mut(
            (list, "shown"),
            || None,
            |shown: &mut Option<(Id, [f32; 3])>| {
                let known = shown.is_some_and(|(id, at)| id == seen.0 && same(&at, &seen.1));
                if !known {
                    *shown = Some(seen);
                }
                known
            },
        );
        if shown {
            return;
        }
        let (left, right) = (bar.x + pad, bar.right() - pad);
        let by = (rect.right() - right).max(0.0).min(rect.x - left);
        if let Some(state) = self.ctx.scroll.get_mut(&strip) {
            state.offset = (state.offset + by).max(0.0);
        }
    }
}

/// Where the mark under `item`, the selected item of `list`, goes: its offset from the inside of
/// the list's `pad`, narrowed by `inset` on each side, its width and its height, as laid out last
/// pass, sliding there. `None` before both were laid out.
pub(super) fn slide(
    ui: &mut Ui<'_>,
    list: Id,
    item: Id,
    pad: f32,
    inset: f32,
) -> Option<(f32, f32, f32)> {
    let (outer, rect) = (ui.ctx.local_rect_of(list)?, ui.ctx.local_rect_of(item)?);
    if rect.w <= 0.0 {
        return None;
    }
    let x = ui.ctx.animate_length(list, 2, rect.x - outer.x - pad + inset, REVEAL);
    let w = ui.ctx.animate_length(list, 3, rect.w - 2.0 * inset, REVEAL);
    Some((x, w, rect.h))
}

/// The raised card that marks the selected item on a muted track.
pub(super) fn card(t: &Theme) -> Style {
    Style::default().bg(t.surface).rounded(t.radius_sm).shadow(4, 1, t.shadow)
}

/// One tab. Its own fill or line shows only until the list's mark `slides`: in the first frame,
/// before the tabs are laid out.
/// A tab, dimmed on its own with `dim`, and a button to close it with `closable`. Returns its
/// response and whether the button was clicked.
fn tab(
    ui: &mut Ui<'_>,
    text: Range<u32>,
    (active, line, slides): (bool, bool, bool),
    (dim, closable): (bool, bool),
) -> (Response, bool) {
    let id = ui.next_id(Kind::Button);
    let disabled = ui.disabled;
    let response = ui.respond(id);
    let t = ui.ctx.theme;
    let on = ui.ctx.animate(id, 0, if active { 1.0 } else { 0.0 });
    let hover = ui.ctx.animate(id, 1, if response.hovered { 1.0 } else { 0.0 });
    let mut style = Style::row().px(t.spacing * 1.5).center().gap(CLOSE_GAP);
    if line {
        // Equal padding above the line keeps the text centered.
        style = Style::column().px(t.spacing * 1.5).pt(LINE).items_center();
    } else if !slides {
        style = style.rounded(t.radius_sm).bg(t.surface.alpha(on));
        if on > 0.0 {
            style = style.shadow(4, 1, t.shadow.alpha(t.shadow.a * on));
        }
    }
    let style = if closable { style.pr(5) } else { style };
    let node = ui.open(style.dimmed(&t, dim), Content::Box);
    // A disabled tab keeps its place for the bar to show it, and takes no pointer.
    ui.widget(id, node, disabled);
    let mut pressed = false;
    let color = t.muted_foreground.mix(t.foreground, hover).mix(t.foreground, on);
    let mut label = |ui: &mut Ui<'_>| {
        ui.text_leaf_range(text.clone(), t.font_size, color, false);
        if closable {
            pressed = close_button(ui, id.with("close"));
        }
    };
    if line {
        ui.open(Style::row().h_fill().center().gap(CLOSE_GAP), Content::Box);
        label(ui);
        ui.ctx.tree.close();
        let shown = if slides { 0.0 } else { on };
        let mark = Style::default()
            .w_fill()
            .h(LINE)
            .bg(t.foreground.alpha(shown))
            .rounded(LINE / 2.0);
        ui.leaf(mark, (0.0, 0.0), Content::Rule);
    } else {
        label(ui);
    }
    ui.ctx.tree.close();
    let access = ui.describe(id, node, accesskit::Role::Tab);
    (access.label, access.selected, access.disabled) = (text, Some(active), disabled);
    access.shortcut = closable.then(|| Shortcut::new(Key::Delete));
    (response, pressed)
}

/// The button closing a tab, a part of it: assistive technology hears of closing as the tab's
/// Delete key. Returns whether it was clicked, with either button.
fn close_button(ui: &mut Ui<'_>, id: Id) -> bool {
    let response = ui.respond(id);
    let t = ui.ctx.theme;
    let hover = ui.ctx.animate(id, 0, f32::from(response.hovered));
    let style = Style::row().w(CLOSE).h(CLOSE).center().rounded(t.radius_sm);
    let node = ui.open(style.bg(t.foreground.alpha(0.08 * hover)), Content::Box);
    if !ui.disabled {
        ui.ctx.widgets.push((id, node));
        if response.hovered {
            ui.ctx.cursor = crate::CursorIcon::Pointer;
        }
    }
    let color = t.muted_foreground.mix(t.foreground, hover);
    ui.icon_leaf(IconName::Close, t.font_size - 2.0, color);
    ui.ctx.tree.close();
    response.clicked || response.middle_clicked
}
