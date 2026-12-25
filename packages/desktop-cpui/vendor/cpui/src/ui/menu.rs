//! The menu row shared by context menus, menu bar menus, popovers and select lists.

use std::fmt::Display;
use std::ops::Range;
use std::time::Duration;

use super::collapsible::ARROW;
use super::indicator;
use super::{Element, IconSource, Kind, OverlayPlace, Response, Ui, Widget};
use crate::action::{Action, ActionKey};
use crate::element::Content;
use crate::id::Id;
use crate::input::{Key, KeySet, Shortcut};
use crate::layout::{FLOAT_GAP, Place, Side};
use crate::style::{Align, Style};
use cpui_render::Rect;

/// A menu item, declared with [`Ui::menu_item`] and set up through [`Element`].
///
/// # Examples
///
/// ```
/// # use cpui::{IconName, Shortcut};
/// # cpui::doctest::show(move |ui| {
/// let target = ui.button("report.txt").ghost().response();
/// ui.context_menu(&target).children(|ui| {
///     ui.menu_item("Copy").icon(IconName::Copy).shortcut(Shortcut::command('c'));
///     ui.menu_separator();
///     ui.menu_item("Delete").icon(IconName::Trash).danger();
/// });
/// # });
/// ```
#[derive(Debug, Clone, Default)]
pub struct MenuItem {
    row: MenuRow,
}

/// The submenus of a menu panel, kept between frames.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct MenuState {
    /// The row whose submenu is open, and its panel.
    open: Option<Id>,
    panel: Option<Id>,
    /// The row under the pointer that has already opened or closed a submenu.
    acted: Option<Id>,
    /// The last pointer point on the open row: the apex of the triangle whose near edge is the
    /// open panel's edge facing the row, through which the pointer may travel to that panel.
    anchor: Option<(f32, f32)>,
    /// The row the moving highlight is on.
    active: Option<Id>,
    /// The pointer position last pass, to tell its movement from keyboard focus.
    pointer: Option<(f32, f32)>,
}

/// The menu panel being declared.
#[derive(Debug, Clone, Copy)]
pub(super) struct MenuScope {
    state: MenuState,
    /// The row under the pointer this pass.
    hovered: Option<Id>,
    /// The row with keyboard focus this pass.
    focused: Option<Id>,
    /// Whether a submenu in this panel took Left or Right this pass.
    left_consumed: bool,
    right_consumed: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct MenuOutcome {
    pub(super) chosen: bool,
    pub(super) left_consumed: bool,
    pub(super) right_consumed: bool,
}

/// A submenu in a menu, declared with [`Ui::submenu`].
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// let file = ui.button("report.txt").ghost().response();
/// ui.context_menu(&file).children(|ui| {
///     ui.menu_item("Open");
///     ui.submenu("Export").children(|ui| {
///         ui.menu_item("PDF");
///         ui.menu_item("PNG");
///     });
/// });
/// # });
/// ```
#[must_use = "a submenu is declared by `children`"]
pub struct Submenu<'u, 'a> {
    ui: &'u mut Ui<'a>,
    row: MenuRow,
    disabled: bool,
}

#[derive(Debug, Clone, Default)]
pub(super) struct MenuRow {
    pub(super) text: Range<u32>,
    /// Whether a select option is current; `None` for menu items.
    pub(super) checked: Option<bool>,
    /// Whether an item that is switched on and off is on; `None` for the others.
    pub(super) toggled: Option<bool>,
    /// A second, quieter line under the text.
    pub(super) description: Option<Range<u32>>,
    pub(super) icon: Option<IconSource>,
    pub(super) shortcut: Option<Shortcut>,
    pub(super) danger: bool,
    pub(super) action: Option<ActionKey>,
    /// Whether this row opens a submenu, and whether it is currently open.
    pub(super) submenu: Option<bool>,
}

/// The least width of a menu, in logical pixels.
pub(super) const MENU_MIN_WIDTH: f32 = 192.0;
/// Space kept between an item's text and its shortcut or arrow, beyond the row's gap.
const SHORTCUT_GAP: f32 = 16.0;
/// Size of the check at the end of a chosen row.
const CHECK: (f32, f32) = (10.0, 8.0);
/// How long the pointer rests on another row before it takes over from an open submenu.
const SWITCH_DELAY: Duration = Duration::from_millis(300);
/// How long the pointer may travel through the triangle toward an open submenu's panel before
/// another row takes over anyway.
const TRAVEL_LIMIT: Duration = Duration::from_millis(600);

/// The check at the end of a chosen or switched-on row, in the accent color, a part of the row.
pub(super) fn check_mark(ui: &mut Ui<'_>) {
    let (w, h) = CHECK;
    ui.canvas(w, h).paint(|p| {
        let c = p.theme().accent;
        p.line((1.0, 4.0), (4.0, 7.0), 1.5, c);
        p.line((4.0, 7.0), (9.0, 1.0), 1.5, c);
    });
    ui.part_of_parent();
}

/// Whether the pointer at `to`, having moved from `from`, is inside the triangle between the
/// point `anchor` on the open row and the near edge of `panel`, and moving toward the panel.
fn heading_to_panel(anchor: (f32, f32), panel: Rect, from: (f32, f32), to: (f32, f32)) -> bool {
    if panel.w <= 0.0 || panel.h <= 0.0 {
        return false;
    }
    // The side the panel was laid out on decides which edge faces the row.
    let right = panel.x + panel.w / 2.0 > anchor.0;
    let toward = if right { to.0 - from.0 } else { from.0 - to.0 };
    if toward <= 0.0 {
        return false;
    }
    let near = if right { panel.x } else { panel.right() };
    let (top, bottom) = ((near, panel.y), (near, panel.bottom()));
    let cross = |a: (f32, f32), b: (f32, f32), p: (f32, f32)| {
        (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
    };
    let (d1, d2, d3) = (
        cross(anchor, top, to),
        cross(top, bottom, to),
        cross(bottom, anchor, to),
    );
    (d1 >= 0.0 && d2 >= 0.0 && d3 >= 0.0) || (d1 <= 0.0 && d2 <= 0.0 && d3 <= 0.0)
}

/// The rectangle of `item` relative to `container`, as laid out last pass.
fn content_rect(ui: &Ui<'_>, container: Id, item: Id) -> Option<Rect> {
    let outer = ui.ctx.full_rect_of(container)?;
    let inner = ui.ctx.full_rect_of(item)?;
    Some(Rect::new(
        inner.x - outer.x,
        inner.y - outer.y,
        inner.w,
        inner.h,
    ))
}

impl<'a> Ui<'a> {
    /// A menu item for [`Ui::context_menu`] and [`Ui::popover`]. The up and down arrows move
    /// between items and Enter chooses one. Choosing an item closes the menu.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let item = ui.button("report.txt").ghost().response();
    /// ui.context_menu(&item).children(|ui| {
    ///     if ui.menu_item("Open").clicked() {
    ///         // Open the file.
    ///     }
    /// });
    /// # });
    /// ```
    pub fn menu_item(&mut self, text: impl Display) -> Element<'_, 'a, MenuItem> {
        let text = self.push_text(text);
        let row = MenuRow {
            text,
            ..MenuRow::default()
        };
        Element::new(self, MenuItem { row })
    }

    /// A submenu inside a [menu bar menu](Ui::menu), [context menu](Ui::context_menu),
    /// [dropdown menu](Ui::dropdown_menu), [popover](Ui::popover) or another submenu.
    ///
    /// Hovering, clicking, or pressing Right, Enter or Space while focused opens it beside the
    /// row. Left or Escape closes only the deepest open submenu and returns focus to its row;
    /// choosing an item inside it closes the whole menu chain.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// ui.menu_bar().children(|ui| {
    ///     ui.menu("File").children(|ui| {
    ///         ui.submenu("Open Recent").children(|ui| {
    ///             ui.menu_item("main.rs");
    ///             ui.menu_item("lib.rs");
    ///         });
    ///     });
    /// });
    /// # });
    /// ```
    pub fn submenu(&mut self, text: impl Display) -> Submenu<'_, 'a> {
        let text = self.push_text(text);
        Submenu {
            ui: self,
            row: MenuRow {
                text,
                submenu: Some(false),
                ..MenuRow::default()
            },
            disabled: false,
        }
    }

    /// A line between groups of menu items.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let item = ui.button("photo.png").ghost().response();
    /// ui.context_menu(&item).children(|ui| {
    ///     ui.menu_item("Open");
    ///     ui.menu_separator();
    ///     ui.menu_item("Delete").danger();
    /// });
    /// # });
    /// ```
    pub fn menu_separator(&mut self) {
        self.open(Style::column().w_fill().py(4), Content::Box);
        self.separator();
        self.ctx.tree.close();
    }

    /// A small heading over a group of menu items.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let item = ui.button("photo.png").ghost().response();
    /// ui.context_menu(&item).children(|ui| {
    ///     ui.menu_label("Share");
    ///     ui.menu_item("Copy link");
    /// });
    /// # });
    /// ```
    pub fn menu_label(&mut self, text: impl Display) {
        let style = Style::row().w_fill().px(crate::style::ITEM_PADDING).pt(6).pb(4);
        self.open(style, Content::Box);
        self.widget_text(text).text_sm().muted().font_medium().truncate();
        self.ctx.tree.close();
    }

    /// A menu panel at `place`, with `style` adjusting the default. Returns `f`'s result and
    /// whether an item was chosen or Left/Right was handled by a submenu. That choice does not
    /// count for an outer popover or menu unless the caller propagates it.
    pub(super) fn menu_panel<R>(
        &mut self,
        place: impl Into<OverlayPlace>,
        style: impl FnOnce(Style) -> Style,
        role: accesskit::Role,
        f: impl FnOnce(&mut Ui<'a>) -> R,
    ) -> (R, MenuOutcome) {
        let radius = self.ctx.theme.radius;
        let style = style(self.panel_style(4.0).gap(0).rounded(radius));
        let mut slot = None;
        let mut f = Some(f);
        let outcome = self.menu_panel_inner(place.into(), style, role, &mut |ui| {
            if let Some(f) = f.take() {
                slot = Some(f(ui));
            }
        });
        (slot.expect("menu panel body always runs"), outcome)
    }

    fn menu_panel_inner(
        &mut self,
        place: OverlayPlace,
        style: Style,
        role: accesskit::Role,
        f: &mut dyn FnMut(&mut Ui<'a>),
    ) -> MenuOutcome {
        let outer = std::mem::take(&mut self.chosen);
        let panel_id = self.peek_id(Kind::Overlay);
        // Whether an item has an icon is known once the items are declared: the others then keep
        // room for one, so that every text starts at the same place.
        let key = (panel_id, "icons");
        let reserve = self.local(key, || false);
        let icons = std::mem::replace(&mut self.menu_icons, (reserve, false));
        let (((), id, node), scope) =
            self.menu_scope(panel_id, |ui| ui.menu_body(panel_id, place, style, f));
        let (_, seen) = std::mem::replace(&mut self.menu_icons, icons);
        if seen != reserve {
            self.local_mut(key, || false, |kept| *kept = seen);
            self.ctx.relayout = true;
        }
        self.describe(id, node, role);
        MenuOutcome {
            chosen: std::mem::replace(&mut self.chosen, outer),
            left_consumed: scope.left_consumed,
            right_consumed: scope.right_consumed,
        }
    }

    /// A menu panel's body: its rows in a column with the moving highlight behind them.
    pub(super) fn menu_body<R>(
        &mut self,
        scope: Id,
        place: impl Into<OverlayPlace>,
        style: Style,
        f: impl FnOnce(&mut Ui<'a>) -> R,
    ) -> (R, Id, u32) {
        let gap = style.gap;
        let rows = scope.with("menu rows");
        self.panel_layer(place, style, FLOAT_GAP, |ui| {
            let node = ui.open(Style::column().w_fill().gap(gap), Content::Box);
            ui.widget(rows, node, true);
            let active = ui.menu.as_ref().and_then(|scope| scope.state.active);
            let rect = active.and_then(|row| content_rect(ui, rows, row));
            indicator::show(ui, scope, active.zip(rect));
            let result = f(ui);
            ui.ctx.tree.close();
            result
        })
    }

    /// Runs `f` with the submenus of the panel `panel`, kept between frames, and returns what
    /// they did this pass.
    pub(super) fn menu_scope<R>(
        &mut self,
        panel: Id,
        f: impl FnOnce(&mut Ui<'a>) -> R,
    ) -> (R, MenuScope) {
        let key = (panel, "menu");
        let before = self.local(key, MenuState::default);
        let scope = MenuScope {
            state: before,
            hovered: None,
            focused: None,
            left_consumed: false,
            right_consumed: false,
        };
        let outer = self.menu.replace(scope);
        let result = f(self);
        let mut scope = std::mem::replace(&mut self.menu, outer).unwrap_or(scope);
        // A row acts once each time the pointer comes onto it.
        scope.state.acted = scope.state.acted.filter(|&row| scope.hovered == Some(row));
        // Leaving the panel, the pointer no longer travels from the open row toward its submenu.
        let inside = match (self.ctx.input.pointer, self.ctx.full_rect_of(panel)) {
            (Some((x, y)), Some(rect)) => rect.contains(x, y),
            _ => false,
        };
        if !inside {
            scope.state.anchor = None;
        }
        let pointer = self.ctx.input.pointer;
        let moved = pointer != before.pointer;
        // The pointer takes over when it moves onto a row; otherwise keyboard focus does.
        let active = match moved {
            true => scope.hovered.or(scope.focused),
            false => scope.focused.or(scope.hovered),
        }
        .or(scope.state.open);
        scope.state.active = active;
        scope.state.pointer = pointer;
        if scope.state.open != before.open || scope.state.active != before.active {
            self.ctx.settle = true;
        }
        if scope.state != before {
            self.local_mut(key, MenuState::default, |kept| *kept = scope.state);
        }
        if let Some(outer) = &mut self.menu {
            outer.left_consumed |= scope.left_consumed;
            outer.right_consumed |= scope.right_consumed;
        }
        (result, scope)
    }

    /// Whether the pointer on the row `id` of a menu acts now, opening its submenu or closing the
    /// open one: once each time it comes onto the row, and at once while no submenu is open.
    /// While another is open, a move onto the row switches at once unless it is heading for the
    /// open panel through the triangle from the open row, where it is deferred up to
    /// [`TRAVEL_LIMIT`]; a pointer resting on the row takes over after [`SWITCH_DELAY`].
    fn menu_hover_acts(&mut self, id: Id) -> bool {
        let (ctx, Some(scope)) = (&mut *self.ctx, &mut self.menu) else {
            return false;
        };
        scope.hovered = Some(id);
        let open = scope.state.open;
        if open == Some(id)
            && let Some(at) = ctx.input.pointer
        {
            // The last point on the open row, from which the pointer heads for its panel.
            scope.state.anchor = Some(at);
        }
        if scope.state.acted == Some(id) || ctx.input.down {
            return false;
        }
        if open.is_some_and(|open| open != id) {
            let (now, since) = (ctx.now(), ctx.hot_since);
            let moved = ctx.pointer_step().filter(|&(dx, dy)| dx != 0.0 || dy != 0.0);
            // The last move, when it was since the pointer came onto this row, and how long ago.
            let last = ctx.pointer_move().filter(|&(at, _)| since.is_none_or(|since| at >= since));
            let step = moved.or_else(|| last.map(|(_, step)| step));
            let heading = step.is_some_and(|step| {
                match (
                    ctx.input.pointer,
                    scope.state.anchor,
                    scope.state.panel.and_then(|panel| ctx.full_rect_of(panel)),
                ) {
                    (Some(to), Some(anchor), Some(panel)) => {
                        heading_to_panel(anchor, panel, (to.0 - step.0, to.1 - step.1), to)
                    }
                    _ => false,
                }
            });
            let rest = last.map_or(Duration::ZERO, |(at, _)| now.saturating_duration_since(at));
            if heading
                && rest < SWITCH_DELAY
                && let Some(since) = since
                && now < since + TRAVEL_LIMIT
            {
                // Still on the way: keep it open, and check again if the pointer pauses or the
                // limit passes.
                ctx.wake_at(now + (SWITCH_DELAY - rest));
                ctx.wake_at(since + TRAVEL_LIMIT);
                return false;
            }
            // Not heading for the panel: a move switches at once, while a pointer resting on the
            // row takes over after the delay.
            if moved.is_none()
                && let Some(at) = since.map(|since| since + SWITCH_DELAY)
                && now < at
            {
                ctx.wake_at(at);
                return false;
            }
        }
        scope.state.acted = Some(id);
        true
    }

    pub(super) fn menu_row(&mut self, row: MenuRow) -> Response {
        let ui = self;
        let id = ui.next_id(Kind::Button);
        let disabled = ui.disabled;
        let mut response = ui.respond(id);
        let t = ui.ctx.theme;
        // Arrows move focus between items; Space or Enter chooses, and Right opens a submenu.
        let focused = ui.ctx.focus == Some(id) && !disabled;
        if focused {
            if let Some(scope) = &mut ui.menu {
                scope.focused = Some(id);
            }
            let keys = if row.submenu.is_some() {
                KeySet::ACTIVATE.union(KeySet::of(&[Key::Right]))
            } else {
                KeySet::ACTIVATE
            };
            ui.ctx.claim_keys(keys);
        }
        if ui.activated(focused) || ui.menu_released_on(&response) {
            response.activate();
        }
        // Resting on another row closes an open submenu.
        if row.submenu.is_none()
            && !disabled
            && response.hovered
            && ui.menu_hover_acts(id)
            && let Some(scope) = &mut ui.menu
        {
            scope.state.open = None;
            scope.state.panel = None;
            scope.state.anchor = None;
        }
        let color = if row.danger { t.danger } else { t.foreground };
        let mut style = Style::item(&t, 0.0).dimmed(&t, disabled);
        if row.description.is_some() {
            // Two lines need room above and below that one line gets from the row height.
            style = style.py(6);
        }
        let node = ui.open(style, Content::Box);
        if !disabled {
            ui.ctx.widgets.push((id, node));
            ui.ctx.menu_items.push((id, node));
        }
        ui.nested(id, |ui| {
            let icon_size = t.font_size + 2.0;
            if let Some(icon) = row.icon {
                ui.menu_icons.1 = true;
                ui.icon_slot(&icon, icon_size, color);
            } else if ui.menu_icons.0 {
                ui.leaf(
                    Style::default().w(icon_size).h(icon_size),
                    (0.0, 0.0),
                    Content::Box,
                );
            }
            match row.description.clone() {
                Some(description) => {
                    ui.open(Style::column().gap(1), Content::Box);
                    ui.text_leaf_range(row.text.clone(), t.font_size, color, false);
                    let muted = t.muted_foreground;
                    ui.text_leaf_range(description, t.font_size_sm, muted, false);
                    ui.ctx.tree.close();
                }
                None => {
                    ui.text_leaf_range(row.text.clone(), t.font_size, color, false);
                }
            }
            ui.spacer();
            if let Some(shortcut) = row.shortcut {
                // Apart from the longest text.
                ui.leaf(Style::default().w(SHORTCUT_GAP), (0.0, 0.0), Content::Box);
                let muted = t.muted_foreground;
                ui.text_leaf(shortcut, t.font_size_sm, muted, false);
            }
            if row.submenu.is_some() {
                ui.leaf(Style::default().w(SHORTCUT_GAP), (0.0, 0.0), Content::Box);
                ui.chevron(ARROW, 0.0);
                ui.part_of_parent();
            }
            // An item switched off keeps the room of its check, so that nothing moves.
            let check = row.checked == Some(true) || row.toggled == Some(true);
            if check {
                check_mark(ui);
            } else if row.toggled.is_some() {
                let (w, h) = CHECK;
                ui.leaf(Style::default().w(w).h(h), (0.0, 0.0), Content::Box);
            }
        });
        ui.ctx.tree.close();
        let role = match (row.checked, row.toggled) {
            (Some(_), _) => accesskit::Role::ListBoxOption,
            (None, Some(_)) => accesskit::Role::MenuItemCheckBox,
            (None, None) => accesskit::Role::MenuItem,
        };
        let access = ui.describe(id, node, role);
        (access.label, access.selected) = (row.text, row.checked);
        access.toggled = row.toggled;
        access.expanded = row.submenu;
        if let Some(description) = row.description {
            access.description = description;
        }
        access.disabled = disabled;
        access.shortcut = row.shortcut;
        if response.clicked {
            // Toggled items and submenu triggers leave the menu open.
            ui.chosen |= row.toggled.is_none() && row.submenu.is_none();
            if let Some(action) = row.action {
                ui.ctx.trigger(action);
            }
        }
        response
    }
}

impl<'a> Submenu<'_, 'a> {
    /// Shows the icon `icon` before the text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// let item = ui.button("notes").ghost().response();
    /// ui.context_menu(&item).children(|ui| {
    ///     ui.submenu("Share").icon(IconName::Share).children(|ui| {
    ///         ui.menu_item("Copy Link");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.row.icon = Some(icon.into());
        self
    }

    /// A second, quieter line under the text, saying what the submenu holds.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let more = ui.button("More").response();
    /// ui.dropdown_menu(&more).children(|ui| {
    ///     ui.submenu("Export").description("Save in another format").children(|ui| {
    ///         ui.menu_item("PDF");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn description(mut self, text: impl Display) -> Self {
        self.row.description = Some(self.ui.push_text(text));
        self
    }

    /// Disables the submenu when `disabled` is true, preventing it from opening.
    ///
    /// # Examples
    ///
    /// ```
    /// # let has_selection = false;
    /// # cpui::doctest::show(move |ui| {
    /// let editor = ui.button("main.rs").ghost().response();
    /// ui.context_menu(&editor).children(|ui| {
    ///     ui.submenu("Refactor").disabled(!has_selection).children(|ui| {
    ///         ui.menu_item("Extract Function");
    ///     });
    /// });
    /// # });
    /// ```
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Places the submenu row; `f` declares its items while open. Returns the result of `f`, or
    /// `None` while closed. Closing with its menu, it fades out: `f` still runs for those frames
    /// to draw it, but nothing in it takes input.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let item = ui.button("report.txt").ghost().response();
    /// let format = ui.context_menu(&item).children(|ui| {
    ///     ui.submenu("Export").children(|ui| {
    ///         if ui.menu_item("PDF").clicked() {
    ///             return Some("pdf");
    ///         }
    ///         ui.menu_item("PNG").clicked().then_some("png")
    ///     })
    /// });
    /// if let Some(Some(Some(kind))) = format {
    ///     // Export as `kind`.
    /// }
    /// # });
    /// ```
    pub fn children<R>(self, f: impl FnOnce(&mut Ui<'a>) -> R) -> Option<R> {
        let mut slot = None;
        let mut f = Some(f);
        self.children_inner(&mut |ui| {
            if let Some(f) = f.take() {
                slot = Some(f(ui));
            }
        });
        slot
    }

    fn children_inner(mut self, f: &mut dyn FnMut(&mut Ui<'a>)) {
        let ui = self.ui;
        debug_assert!(
            ui.menu.is_some(),
            "a submenu belongs in a menu or a popover"
        );
        let id = ui.peek_id(Kind::Button);
        let disabled = ui.disabled || self.disabled;
        let was_open = !disabled && ui.menu.is_some_and(|scope| scope.state.open == Some(id));
        let row = ui.respond(id);
        let focused = !disabled && ui.ctx.focus == Some(id);
        let right = focused && ui.ctx.input.widget_keys().contains(&Key::Right);
        let key_open = !disabled && (right || ui.activated(focused));
        let hover_opens = !disabled && row.hovered && ui.menu_hover_acts(id);
        let panel = ui.nested(id, |ui| ui.peek_id(Kind::Overlay));

        let mut open = was_open;
        let mut closed_by_key = false;
        if was_open {
            let left =
                ui.ctx.input.widget_keys().contains(&Key::Left) && ui.ctx.is_top_closer(panel);
            let escape = ui.ctx.escape_closes(panel);
            // The widget pressed decides, not the row's rect, which may be covered.
            let outside =
                ui.ctx.input.pressed && !ui.ctx.pointer_inside(panel) && ui.ctx.hot != Some(id);
            if left || escape || outside {
                open = false;
                if left || escape {
                    closed_by_key = true;
                    (ui.ctx.focus, ui.ctx.focus_visible) = (Some(id), true);
                }
                if left && let Some(scope) = &mut ui.menu {
                    scope.left_consumed = true;
                }
            }
        }
        if !disabled && !closed_by_key && (row.clicked || key_open || hover_opens) {
            open = true;
            if right && let Some(scope) = &mut ui.menu {
                scope.right_consumed = true;
            }
        }
        if open && !was_open {
            // Escape and Left close this submenu first from the next pass on.
            ui.ctx.register_closer(panel);
        }
        if open {
            ui.ctx.claim_keys(KeySet::of(&[Key::Up, Key::Down, Key::Left]));
        }
        if let Some(scope) = &mut ui.menu {
            if open {
                if scope.state.open != Some(id) {
                    scope.state.panel = Some(panel);
                    // Opened under the pointer, travel starts from the point on its row.
                    scope.state.anchor = ui.ctx.input.pointer.filter(|_| row.hovered);
                }
                scope.state.open = Some(id);
            } else if scope.state.open == Some(id) {
                scope.state.open = None;
                scope.state.panel = None;
                scope.state.anchor = None;
            }
        }

        self.row.submenu = Some(open);
        let enabled = std::mem::replace(&mut ui.disabled, disabled);
        let response = ui.menu_row(self.row);
        ui.disabled = enabled;
        // Another submenu taking its place replaces it at once; closing the menu fades it out.
        let replaced = ui.menu.as_ref().is_some_and(|scope| scope.state.open.is_some());
        let shown = match open || !replaced {
            true => ui.float_shown(id, open),
            false => 0.0,
        };
        if shown <= 0.0 {
            return;
        }
        ui.nested(id, |ui| {
            let items_before = ui.ctx.menu_items.len();
            let place = Place::Anchored {
                anchor: response.last_rect,
                side: Side::Right,
                align: Align::Start,
            }
            .following(response.id);
            let radius = ui.ctx.theme.radius;
            let style = ui.panel_style(4.0).gap(0).rounded(radius).min_w(MENU_MIN_WIDTH);
            let style = style.opacity(shown);
            let outcome = ui.inert_unless(open, |ui| {
                ui.menu_panel_inner(place, style, accesskit::Role::Menu, f)
            });
            if !open {
                return;
            }
            // Opened from the keyboard, the submenu takes focus on its first item.
            if key_open && let Some(&(first, _)) = ui.ctx.menu_items[items_before..].first() {
                (ui.ctx.focus, ui.ctx.focus_visible) = (Some(first), true);
                (ui.ctx.reveal_focus, ui.ctx.settle) = (true, true);
            }
            if outcome.chosen {
                if let Some(scope) = &mut ui.menu
                    && scope.state.open == Some(id)
                {
                    scope.state.open = None;
                }
                ui.chosen = true;
            }
        });
    }
}

impl Element<'_, '_, MenuItem> {
    /// Shows the icon `icon` before the text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// let item = ui.button("notes").ghost().response();
    /// ui.context_menu(&item).children(|ui| {
    ///     ui.menu_item("Rename").icon(IconName::Edit);
    /// });
    /// # });
    /// ```
    pub fn icon(self, icon: impl Into<IconSource>) -> Self {
        self.with(|m| m.row.icon = Some(icon.into()))
    }

    /// Shows the keyboard shortcut of the same command at the end of the item. It does not
    /// handle the key; [`action`](Self::action) shows the bound key and handles it as well.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Shortcut;
    /// # cpui::doctest::show(move |ui| {
    /// let item = ui.button("notes").ghost().response();
    /// ui.context_menu(&item).children(|ui| {
    ///     ui.menu_item("Save").shortcut(Shortcut::command('s'));
    /// });
    /// # });
    /// ```
    pub fn shortcut(self, shortcut: Shortcut) -> Self {
        self.with(|m| m.row.shortcut = Some(shortcut))
    }

    /// Triggers `action` when chosen, so [`Ui::action`] handles the item and the action's keys in
    /// one place. The item shows the action's first key and is disabled while the action is (see
    /// [`Ui::set_action_enabled`]).
    ///
    /// # Examples
    ///
    /// ```
    /// cpui::actions! {
    ///     enum Command {
    ///         Rename = "rename",
    ///     }
    /// }
    ///
    /// # cpui::doctest::show(move |ui| {
    /// if ui.action(Command::Rename) {
    ///     // Start renaming.
    /// }
    /// let item = ui.button("notes").ghost().response();
    /// ui.context_menu(&item).children(|ui| {
    ///     ui.menu_item("Rename").action(Command::Rename);
    /// });
    /// # });
    /// ```
    pub fn action<A: Action>(self, action: A) -> Self {
        let action = ActionKey::of(action);
        let key = self.ui.ctx.keymap().first_key(action);
        let enabled = self.ui.ctx.action_enabled(action);
        self.with(|m| {
            m.row.action = Some(action);
            m.row.shortcut = m.row.shortcut.or(key);
        })
        .disabled(!enabled)
    }

    /// A second, quieter line under the text, saying what the item does.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let more = ui.button("More").response();
    /// ui.dropdown_menu(&more).children(|ui| {
    ///     ui.menu_item("New file").description("Create a new file");
    /// });
    /// # });
    /// ```
    pub fn description(self, text: impl Display) -> Self {
        let text = self.ui.push_text(text);
        self.with(|m| m.row.description = Some(text))
    }

    /// Makes the item one that is switched on and off, with a check at its end while `checked`.
    /// Choosing it leaves the menu open, so that several can be changed in a row: switch your
    /// value when it is [clicked](crate::Response::clicked).
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut bold = false;
    /// # cpui::doctest::show(move |ui| {
    /// let format = ui.button("Format").response();
    /// ui.dropdown_menu(&format).children(|ui| {
    ///     if ui.menu_item("Bold").checked(bold).clicked() {
    ///         bold = !bold;
    ///     }
    /// });
    /// # });
    /// ```
    pub fn checked(self, checked: bool) -> Self {
        self.with(|m| m.row.toggled = Some(checked))
    }

    /// A destructive command: the text and icon take the danger color.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let item = ui.button("notes").ghost().response();
    /// ui.context_menu(&item).children(|ui| {
    ///     ui.menu_item("Delete").danger();
    /// });
    /// # });
    /// ```
    pub fn danger(self) -> Self {
        self.with(|m| m.row.danger = true)
    }
}

impl Widget for MenuItem {
    fn show(self, ui: &mut Ui<'_>) -> Response {
        ui.menu_row(self.row)
    }
}
