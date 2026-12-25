//! Single- and multiple-selection trees with WAI-ARIA tree view keyboard behavior.

use std::collections::BTreeSet;
use std::fmt::Display;
use std::hash::Hash;
use std::ops::Range;

use super::collapsible::REVEAL;
use super::{IconSource, Response, Ui};
use crate::element::Content;
use crate::id::Id;
use crate::input::{Key, KeySet};
use crate::style::Style;

/// Width of the column the arrow is in, in logical pixels; leaves keep it so labels align.
const ARROW: f32 = 14.0;
/// How far each level is indented.
const INDENT: f32 = 16.0;
/// Space between the row's fill and its content, on each side.
const PAD: f32 = 6.0;

/// A row recorded in one pass for keyboard handling in the next.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TreeLine {
    pub(crate) tree: Id,
    pub(crate) item: Id,
    /// `None` at the top level.
    pub(crate) parent: Option<Id>,
    pub(crate) branch: bool,
    pub(crate) open: bool,
    pub(crate) selected: bool,
}

const NAVIGATION_KEYS: KeySet = KeySet::of(&[
    Key::Up,
    Key::Down,
    Key::Left,
    Key::Right,
    Key::Home,
    Key::End,
]);
const MULTI_NAVIGATION_KEYS: KeySet = NAVIGATION_KEYS.union(KeySet::of(&[Key::SelectAll]));

/// The set a multiple selection goes into. Behind a reference, it needs no ordering of the items
/// of a tree with one selection.
trait Selected<T> {
    fn contains(&self, value: &T) -> bool;
    /// Adds `value` if missing; returns whether it was.
    fn insert(&mut self, value: &T) -> bool;
    fn remove(&mut self, value: &T) -> bool;
    fn clear(&mut self);
    fn len(&self) -> usize;
}

impl<T: Ord + Clone> Selected<T> for BTreeSet<T> {
    fn contains(&self, value: &T) -> bool {
        BTreeSet::contains(self, value)
    }

    fn insert(&mut self, value: &T) -> bool {
        !BTreeSet::contains(self, value) && BTreeSet::insert(self, value.clone())
    }

    fn remove(&mut self, value: &T) -> bool {
        BTreeSet::remove(self, value)
    }

    fn clear(&mut self) {
        BTreeSet::clear(self);
    }

    fn len(&self) -> usize {
        BTreeSet::len(self)
    }
}

/// Multi-selection action planned for this pass before items are declared.
#[derive(Clone, Copy)]
enum TreeOp {
    None,
    /// Replace selection with only `Id`.
    Only(Id),
    /// Toggle `Id` in the selection.
    Toggle(Id),
    /// Replace selection with the rows from one end to the other, with `lead` recorded in
    /// `selected`.
    Range {
        ends: (Id, Id),
        lead: Id,
    },
    /// Select every visible (non-closing) item in the tree.
    All,
}

/// Result of keyboard navigation on a focused tree.
struct TreeNav {
    focus: Option<Id>,
    start: Option<usize>,
    target: Option<usize>,
    range_move: bool,
    select_all: bool,
}

/// A tree being declared, created by [`Ui::tree`].
///
/// # Examples
///
/// ```
/// # use cpui::IconName;
/// # let mut selected = None;
/// # cpui::doctest::show(move |ui| {
/// ui.tree(&mut selected).children(|tree| {
///     tree.item("src", "src").icon(IconName::Folder).children(|tree| {
///         tree.item("src/main.rs", "main.rs").icon(IconName::File).show();
///     });
///     tree.item("README.md", "README.md").icon(IconName::File).show();
/// });
/// # });
/// ```
#[must_use = "a tree is declared by `children`"]
pub struct Tree<'u, 'a, T> {
    ui: &'u mut Ui<'a>,
    selected: &'u mut Option<T>,
    selection: Option<&'u mut dyn Selected<T>>,
    expanded: Option<&'u mut dyn Selected<T>>,
}

impl<'a> Ui<'a> {
    /// A hierarchical list of expandable items, with the selection bound to `selected`.
    ///
    /// [`Tree::children`] declares top-level [`TreeUi::item`]s. Values identify items, preserving
    /// expansion across insertion, removal and reordering. Every item is declared, but only the
    /// rows near the visible part of the tree are built and drawn.
    ///
    /// A click selects; the arrow or a double click toggles. The tree is one Tab stop. Focused, Up
    /// and Down select, Right expands or enters the first child, Left collapses or goes to the
    /// parent, Home and End go to the ends, and Enter activates. Chain [`Tree::selection`] to allow
    /// selecting several items with Command/Control-click, Shift-click, Shift + arrows and
    /// Command/Control + A.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut selected = Some(2);
    /// # cpui::doctest::show(move |ui| {
    /// ui.tree(&mut selected).children(|tree| {
    ///     tree.item(1, "Inbox").icon(IconName::Mail).show();
    ///     tree.item(2, "Projects").default_open(true).children(|tree| {
    ///         tree.item(3, "CPUI").show();
    ///         tree.item(4, "Website").show();
    ///     });
    /// });
    /// # });
    /// ```
    pub fn tree<'u, T: PartialEq + Hash>(
        &'u mut self,
        selected: &'u mut Option<T>,
    ) -> Tree<'u, 'a, T> {
        Tree {
            ui: self,
            selected,
            selection: None,
            expanded: None,
        }
    }
}

impl<'u, 'a, T: Ord + Clone + Hash> Tree<'u, 'a, T> {
    /// Allows selecting several items, bound to `items`.
    ///
    /// Click selects one item, Command-click (Control outside macOS) toggles it and Shift-click
    /// selects the visible items from the last non-Shift anchor. Focused Up, Down, Home and End
    /// move, or with Shift extend, the selection; Command + A selects all visible items.
    /// `selected` holds the last chosen item. A secondary click inside the selection keeps it for
    /// a context menu, and one outside selects only that item.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::collections::BTreeSet;
    /// # use cpui::IconName;
    /// # let mut last = None;
    /// # let mut picked = BTreeSet::new();
    /// # cpui::doctest::show(move |ui| {
    /// ui.tree(&mut last).selection(&mut picked).children(|tree| {
    ///     tree.item("src", "src").icon(IconName::Folder).default_open(true).children(|tree| {
    ///         tree.item("src/main.rs", "main.rs").icon(IconName::File).show();
    ///         tree.item("src/lib.rs", "lib.rs").icon(IconName::File).show();
    ///     });
    /// });
    /// ui.text(format_args!("{} selected", picked.len()));
    /// # });
    /// ```
    pub fn selection(mut self, items: &'u mut BTreeSet<T>) -> Self {
        self.selection = Some(items);
        self
    }

    /// Keeps which branches are expanded in `items`, by their values: the user's clicks and
    /// arrows change it, and so can the app, as to show a file in a tree of folders or to
    /// collapse them all. [`TreeItem::default_open`] is then without effect.
    ///
    /// # Examples
    ///
    /// ```
    /// # use std::collections::BTreeSet;
    /// # let mut selected = None;
    /// # let mut open = BTreeSet::new();
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Show main.rs").clicked() {
    ///     open.insert("src");
    ///     selected = Some("src/main.rs");
    /// }
    /// ui.tree(&mut selected).expanded(&mut open).children(|tree| {
    ///     tree.item("src", "src").children(|tree| {
    ///         tree.item("src/main.rs", "main.rs").show();
    ///     });
    /// });
    /// # });
    /// ```
    pub fn expanded(mut self, items: &'u mut BTreeSet<T>) -> Self {
        self.expanded = Some(items);
        self
    }
}

impl<'a, T: PartialEq + Hash> Tree<'_, 'a, T> {
    /// Places the tree; `f` declares its top-level items.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut selected = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.scroll().h(200).children(|ui| {
    ///     ui.tree(&mut selected).children(|tree| {
    ///         for i in 0..20 {
    ///             tree.item(i, format_args!("Item {i}")).show();
    ///         }
    ///     });
    /// });
    /// # });
    /// ```
    pub fn children(self, f: impl FnOnce(&mut TreeUi<'_, 'a, T>)) {
        let Tree {
            ui,
            selected,
            selection,
            expanded,
        } = self;
        let id = ui.next_id(super::Kind::Container);
        let multi = selection.is_some();
        let nav = ui.tree_navigation(id, multi);
        let has_selected = (ui.ctx.last_tree_lines.iter()).any(|l| l.tree == id && l.selected);
        // The keyboard is in the tree: focus is on one of its rows.
        let focus_now = ui.ctx.focus;
        let focused =
            (ui.ctx.last_tree_lines.iter()).any(|l| l.tree == id && Some(l.item) == focus_now);
        let op = match selection {
            Some(_) => ui.plan_tree_selection(id, &nav, focus_now),
            None => TreeOp::None,
        };
        let node = ui.open(Style::column().w_fill(), Content::Box);
        ui.describe(id, node, accesskit::Role::Tree);
        let window = ui.cull_window(id);
        ui.nested(id, |ui| {
            let mut tree = TreeUi {
                ui,
                selected,
                selection: selection.map(|s| s as &mut dyn Selected<T>),
                expanded: expanded.map(|s| s as &mut dyn Selected<T>),
                op,
                between: false,
                tree: id,
                parent: None,
                depth: 0,
                focus: nav.focus,
                has_selected,
                focused,
                tab_stop_placed: false,
                found_selected: false,
                chosen: 0,
                kept: Vec::new(),
                first: true,
                closing: false,
                y: 0.0,
                window,
                skipped: 0.0,
            };
            f(&mut tree);
            tree.flush();
            tree.keep_only_chosen();
        });
        ui.ctx.tree.close();
        ui.ctx.culled.push((id, node, window.0, window.1));
    }
}

impl Ui<'_> {
    /// Handles navigation keys using last pass's rows.
    fn tree_navigation(&mut self, tree: Id, multi: bool) -> TreeNav {
        let empty = TreeNav {
            focus: None,
            start: None,
            target: None,
            range_move: false,
            select_all: false,
        };
        let ctx = &mut *self.ctx;
        let Some(start) =
            (ctx.last_tree_lines.iter()).position(|l| l.tree == tree && Some(l.item) == ctx.focus)
        else {
            return empty;
        };
        ctx.claim_keys(if multi {
            MULTI_NAVIGATION_KEYS
        } else {
            NAVIGATION_KEYS
        });
        let lines = &ctx.last_tree_lines;
        // Last pass declared exactly the visible rows, in display order.
        let ours = |i: &usize| lines[*i].tree == tree;
        let mut at = start;
        let (mut focus, mut moved, mut range_move, mut select_all, mut toggle) =
            (None, None, false, false, None);
        for &key in ctx.input.widget_keys() {
            if multi && key == Key::SelectAll {
                select_all = true;
                continue;
            }
            let line = lines[at];
            let next = || (at + 1..lines.len()).find(ours);
            let (target, is_range) = match key {
                Key::Down => (next(), true),
                Key::Up => ((0..at).rev().find(ours), true),
                Key::Home => ((0..lines.len()).find(ours), true),
                Key::End => ((0..lines.len()).rev().find(ours), true),
                Key::Right if line.branch && !line.open => {
                    toggle = Some((line.item, true));
                    (None, false)
                }
                // An open branch without children keeps the focus.
                Key::Right if line.branch => (
                    next().filter(|&i| lines[i].parent == Some(line.item)),
                    false,
                ),
                Key::Left if line.branch && line.open => {
                    toggle = Some((line.item, false));
                    (None, false)
                }
                Key::Left => (
                    line.parent
                        .and_then(|p| (0..at).rev().find(|&i| ours(&i) && lines[i].item == p)),
                    false,
                ),
                _ => (None, false),
            };
            if let Some(target) = target {
                at = target;
                focus = Some(lines[target].item);
                moved = Some(target);
                range_move = is_range;
                select_all = false;
            }
        }
        if let Some(focus) = focus {
            ctx.focus = Some(focus);
            ctx.focus_visible = true;
            ctx.reveal_focus = true;
        }
        if let Some((item, open)) = toggle {
            let frame = ctx.frames;
            ctx.toggles.insert(item, (open, frame));
        }
        TreeNav {
            focus,
            start: Some(start),
            target: moved,
            range_move,
            select_all,
        }
    }

    /// Plans this pass's multi-selection change and updates the range anchor.
    fn plan_tree_selection(&mut self, tree: Id, nav: &TreeNav, focus_now: Option<Id>) -> TreeOp {
        if self.disabled {
            return TreeOp::None;
        }
        let mut anchor = self.local((tree, "anchor"), || None::<Id>);
        let lines = &self.ctx.last_tree_lines;
        let pos = |item: Id| lines.iter().position(|l| l.tree == tree && l.item == item);
        if anchor.is_some_and(|a| pos(a).is_none()) {
            anchor = None;
        }
        let (command, shift) = (self.ctx.input.command, self.ctx.input.shift);
        // A click or Space on `item`: toggles it with Command, selects up to it from the anchor
        // with Shift, else selects only it.
        let choose = |item: Id, anchor: &mut Option<Id>| {
            if shift && !command {
                let from = anchor.unwrap_or(item);
                return TreeOp::Range {
                    ends: (from, item),
                    lead: item,
                };
            }
            *anchor = Some(item);
            match command {
                true => TreeOp::Toggle(item),
                false => TreeOp::Only(item),
            }
        };
        let on_line = |item: Id| pos(item).map(|_| item);
        let op = if let Some(clicked) = self.ctx.clicked.and_then(on_line) {
            choose(clicked, &mut anchor)
        } else if let Some((sec, idx)) = self.ctx.secondary.and_then(|s| Some((s, pos(s)?))) {
            // A secondary click inside the selection keeps it for a context menu.
            if lines[idx].selected {
                TreeOp::None
            } else {
                anchor = Some(sec);
                TreeOp::Only(sec)
            }
        } else if nav.select_all {
            TreeOp::All
        } else if let Some(target) = nav.target {
            let lead = lines[target].item;
            if shift && nav.range_move {
                let from = anchor.or(nav.start.map(|start| lines[start].item));
                anchor = from;
                TreeOp::Range {
                    ends: (from.unwrap_or(lead), lead),
                    lead,
                }
            } else {
                anchor = Some(lead);
                TreeOp::Only(lead)
            }
        } else if self.ctx.input.widget_keys().contains(&Key::Space)
            && let Some(focused) = focus_now.and_then(on_line)
        {
            choose(focused, &mut anchor)
        } else {
            TreeOp::None
        };
        self.local_mut((tree, "anchor"), || None::<Id>, |a| *a = anchor);
        op
    }
}

/// Declares items, passed to [`Tree::children`] and [`TreeItem::children`].
///
/// # Examples
///
/// ```
/// # let mut selected = None;
/// # cpui::doctest::show(move |ui| {
/// ui.tree(&mut selected).children(|tree| {
///     let notes = tree.item("notes", "Notes").show();
///     tree.ui().context_menu(&notes).children(|ui| {
///         ui.menu_item("Rename");
///     });
/// });
/// # });
/// ```
pub struct TreeUi<'t, 'a, T> {
    ui: &'t mut Ui<'a>,
    selected: &'t mut Option<T>,
    selection: Option<&'t mut dyn Selected<T>>,
    expanded: Option<&'t mut dyn Selected<T>>,
    op: TreeOp,
    /// The rows declared so far reached one end of a range and not the other.
    between: bool,
    tree: Id,
    parent: Option<Id>,
    depth: usize,
    /// The item reached by keyboard, selected when declared.
    focus: Option<Id>,
    /// An item was selected last pass.
    has_selected: bool,
    /// Focus is on one of the tree's items.
    focused: bool,
    /// Whether this pass already gave one item the tree's Tab stop.
    tab_stop_placed: bool,
    /// A row this pass is selected: rows far from view after it need no look at the selection.
    found_selected: bool,
    /// Rows a click or range selects this pass, and their items but the one chosen last.
    chosen: usize,
    kept: Vec<T>,
    /// The next item is the tree's first.
    first: bool,
    /// The items are inside a branch that is closing: shown, but out of keyboard reach.
    closing: bool,
    /// Top of the next row in the tree's height.
    y: f32,
    /// Rows outside this range of the tree's height are not built but leave their space.
    window: (f32, f32),
    /// Height of the rows not built since the last one built.
    skipped: f32,
}

impl<T> TreeUi<'_, '_, T> {
    /// After a click or a range replaced the selection, drops what no row of this pass held, such
    /// as items in closed branches.
    fn keep_only_chosen(&mut self) {
        let Some(sel) = self.selection.as_mut() else {
            return;
        };
        if !matches!(self.op, TreeOp::Only(_) | TreeOp::Range { .. }) || sel.len() == self.chosen {
            return;
        }
        let last = self.chosen > self.kept.len();
        sel.clear();
        for value in self.kept.drain(..) {
            sel.insert(&value);
        }
        if let Some(value) = self.selected.as_ref().filter(|_| last) {
            sel.insert(value);
        }
    }

    /// Places the space of the rows not built.
    fn flush(&mut self) {
        let h = std::mem::take(&mut self.skipped);
        if h > 0.0 {
            self.ui.leaf(Style::default().w_fill().h(h), (0.0, 0.0), Content::Box);
        }
    }
}

impl<'t, 'a, T: PartialEq + Hash> TreeUi<'t, 'a, T> {
    /// An item with `value`, unique within the tree, shown as `label`.
    ///
    /// It is selected when `selected` holds its value.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut selected = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.tree(&mut selected).children(|tree| {
    ///     if tree.item(7, "Trash").icon(IconName::Trash).show().submitted() {
    ///         // Double-clicked, or Enter pressed: open the trash.
    ///     }
    /// });
    /// # });
    /// ```
    pub fn item<'u>(&'u mut self, value: T, label: impl Display) -> TreeItem<'u, 't, 'a, T> {
        let label = self.ui.push_text(label);
        TreeItem {
            tree: self,
            value,
            label,
            icon: None,
            default_open: false,
        }
    }

    /// Returns the tree's [`Ui`], for item popups such as context menus.
    ///
    /// Do not declare other widgets between items with it.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut selected = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.tree(&mut selected).children(|tree| {
    ///     let item = tree.item(1, "Report.pdf").show();
    ///     tree.ui().context_menu(&item).children(|ui| {
    ///         ui.menu_item("Delete").danger();
    ///     });
    /// });
    /// # });
    /// ```
    pub fn ui(&mut self) -> &mut Ui<'a> {
        self.ui
    }
}

/// A tree item being declared, created by [`TreeUi::item`].
///
/// Place it with [`show`](TreeItem::show), or [`children`](TreeItem::children) if it has any.
///
/// # Examples
///
/// ```
/// # use cpui::IconName;
/// # let mut selected = None;
/// # cpui::doctest::show(move |ui| {
/// ui.tree(&mut selected).children(|tree| {
///     tree.item("docs", "docs").icon(IconName::Folder).children(|tree| {
///         tree.item("docs/guide.md", "guide.md").show();
///     });
/// });
/// # });
/// ```
#[must_use = "a tree item is placed by `show` or `children`"]
pub struct TreeItem<'u, 't, 'a, T> {
    tree: &'u mut TreeUi<'t, 'a, T>,
    value: T,
    label: Range<u32>,
    icon: Option<IconSource>,
    default_open: bool,
}

impl<'a, T: PartialEq + Hash> TreeItem<'_, '_, 'a, T> {
    /// An icon before the label.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # let mut selected = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.tree(&mut selected).children(|tree| {
    ///     tree.item(1, "photo.png").icon(IconName::Image).show();
    /// });
    /// # });
    /// ```
    pub fn icon(mut self, icon: impl Into<IconSource>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Starts expanded when first shown.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut selected = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.tree(&mut selected).children(|tree| {
    ///     tree.item(1, "Favorites").default_open(true).children(|tree| {
    ///         tree.item(2, "Desktop").show();
    ///     });
    /// });
    /// # });
    /// ```
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// Places an item without children.
    ///
    /// [`changed`](Response::changed) reports selection, [`submitted`](Response::submitted) double
    /// click or Enter, [`secondary_clicked`](Response::secondary_clicked) a context menu.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut selected = None;
    /// # cpui::doctest::show(move |ui| {
    /// ui.tree(&mut selected).children(|tree| {
    ///     if tree.item(1, "notes.txt").show().changed() {
    ///         // Show a preview of the selected file.
    ///     }
    /// });
    /// # });
    /// ```
    pub fn show(self) -> Response {
        self.place(None::<fn(&mut TreeUi<'_, 'a, T>)>)
    }

    /// Places an item whose children `f` declares while expanded. Responds as [`show`](Self::show).
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut selected = None;
    /// # let folders = [("Music", 3), ("Video", 2)];
    /// # cpui::doctest::show(move |ui| {
    /// // Items are told apart by (folder, track); a folder itself has no track.
    /// ui.tree(&mut selected).children(|tree| {
    ///     for (f, (name, count)) in folders.into_iter().enumerate() {
    ///         tree.item((f, None), name).children(|tree| {
    ///             for t in 0..count {
    ///                 tree.item((f, Some(t)), format_args!("Track {}", t + 1)).show();
    ///             }
    ///         });
    ///     }
    /// });
    /// # });
    /// ```
    pub fn children(self, f: impl FnOnce(&mut TreeUi<'_, 'a, T>)) -> Response {
        self.place(Some(f))
    }

    fn place(self, children: Option<impl FnOnce(&mut TreeUi<'_, 'a, T>)>) -> Response {
        let TreeItem {
            tree,
            value,
            label,
            icon,
            default_open,
        } = self;
        let branch = children.is_some();
        let first = std::mem::replace(&mut tree.first, false);
        let ui = &mut *tree.ui;
        let t = ui.ctx.theme;
        let id = ui.parent.with(("tree-item", &value));
        ui.ctx.check_key(id);
        let frame = ui.ctx.frames;
        let mut open = branch
            && match &mut tree.expanded {
                Some(expanded) => {
                    // A click or an arrow since the last pass.
                    if let Some((asked, _)) = ui.ctx.toggles.remove(&id) {
                        match asked {
                            true => expanded.insert(&value),
                            false => expanded.remove(&value),
                        };
                    }
                    expanded.contains(&value)
                }
                None => match ui.ctx.toggles.get_mut(&id) {
                    Some(entry) => {
                        entry.1 = frame;
                        entry.0
                    }
                    None => {
                        ui.ctx.toggles.insert(id, (default_open, frame));
                        if let Some(outer) = tree.parent {
                            ui.ctx.inside.insert(id, outer);
                        }
                        default_open
                    }
                },
            };
        let disabled = ui.disabled;
        let mut response = ui.respond(id);
        let (focused, ring) = ui.take_focus(id, KeySet::ACTIVATE);
        let keys = ui.ctx.input.widget_keys();
        let (space, enter) = (
            focused && keys.contains(&Key::Space),
            focused && keys.contains(&Key::Enter),
        );
        let mods = ui.ctx.input.command || ui.ctx.input.shift;
        let multi = tree.selection.is_some();
        // Rows far from view are only counted, except the ones focus is on or moves to.
        let near = tree.y + t.row_height > tree.window.0 && tree.y < tree.window.1;
        let selected = if let Some(sel) = &mut tree.selection {
            match tree.op {
                TreeOp::None => {
                    // Far from view, only until the first selected row, for the Tab stop.
                    let look = near || !tree.found_selected || focused || tree.focus == Some(id);
                    let on = look && sel.contains(&value);
                    tree.found_selected |= on;
                    on
                }
                TreeOp::Only(target) => {
                    let prev = sel.contains(&value);
                    let on = !disabled && !tree.closing && id == target;
                    if on {
                        sel.insert(&value);
                        tree.chosen += 1;
                        *tree.selected = Some(value);
                    } else if prev {
                        sel.remove(&value);
                    }
                    response.changed = on != prev;
                    on
                }
                TreeOp::Toggle(target) => {
                    if !disabled && !tree.closing && id == target {
                        let on = if sel.remove(&value) {
                            false
                        } else {
                            sel.insert(&value);
                            true
                        };
                        *tree.selected = Some(value);
                        response.changed = true;
                        on
                    } else {
                        sel.contains(&value)
                    }
                }
                TreeOp::Range { ends, lead } => {
                    let prev = sel.contains(&value);
                    // Rows come in display order: the range runs from the end met first to the
                    // other.
                    let end = !tree.closing && (id == ends.0 || id == ends.1);
                    let in_range = !disabled && !tree.closing && (tree.between || end);
                    if end {
                        tree.between = !tree.between && ends.0 != ends.1;
                    }
                    if in_range {
                        sel.insert(&value);
                        tree.chosen += 1;
                        if id == lead {
                            *tree.selected = Some(value);
                        } else {
                            tree.kept.push(value);
                        }
                    } else if prev {
                        sel.remove(&value);
                    }
                    response.changed = in_range != prev;
                    in_range
                }
                TreeOp::All => {
                    if !disabled && !tree.closing {
                        let added = sel.insert(&value);
                        response.changed = added;
                        true
                    } else {
                        sel.contains(&value)
                    }
                }
            }
        } else {
            let mut on = tree.selected.as_ref() == Some(&value);
            let chosen = response.clicked || space || (tree.focus == Some(id) && !disabled);
            if chosen && !on {
                *tree.selected = Some(value);
                (on, response.changed) = (true, true);
            }
            on
        };
        let activated = (response.double_clicked() && !(multi && mods)) || enter;
        response.submitted = activated;
        let mut toggle = branch && activated;
        let turn = match branch {
            true => ui.ctx.animate_slower(id, 1, f32::from(open), REVEAL),
            false => 0.0,
        };
        // The tree's one Tab stop is the focused item, the first selected item, or the first item
        // without a selection.
        let tab_stop = if tree.closing {
            false
        } else if focused {
            tree.tab_stop_placed = true;
            true
        } else if multi {
            let pick = !tree.focused
                && !tree.tab_stop_placed
                && (selected || (first && !tree.has_selected));
            if pick {
                tree.tab_stop_placed = true;
            }
            pick
        } else {
            selected || (first && !tree.has_selected)
        };
        tree.y += t.row_height;
        if !(near || tab_stop || tree.focus == Some(id) || tree.ui.ctx.wants_focus(id)) {
            tree.skipped += t.row_height;
        } else {
            tree.flush();
            let ui = &mut *tree.ui;
            let hover = (ui.ctx).animate(id, 0, if response.hovered { 1.0 } else { 0.0 });
            // The selected row is tinted with the accent while the tree has the keyboard, and
            // half as much while it does not; the pointer shows the plain fill of a row.
            let on = ui.ctx.animate(id, 2, f32::from(selected));
            let held = ui.ctx.animate(id, 3, f32::from(tree.focused));
            let tint = t.accent.alpha(0.08 + 0.08 * held);
            let fill = t.muted.alpha(hover).mix(tint, on);
            // The fill stops a pixel short above and below, so that rows read apart; the guides
            // run the whole height, and join from row to row.
            let style = Style::stack().w_fill().h(t.row_height).dimmed(&t, disabled);
            let node = ui.open(style, Content::Box);
            if !disabled {
                ui.ctx.widgets.push((id, node));
                ui.focus_item(id, node, tab_stop);
            }
            let pill = Style::default()
                .w_fill()
                .h(t.row_height - 2.0)
                .offset(0, 1)
                .rounded(t.radius_sm)
                .bg(fill)
                .focus_ring(&t, ring);
            ui.leaf(pill, (0.0, 0.0), Content::Box);
            ui.open(Style::row().w_fill().h_fill().pl(PAD).pr(PAD), Content::Box);
            ui.nested(id, |ui| {
                // A line down from each open ancestor's arrow.
                for _ in 0..tree.depth {
                    let guide =
                        Style::row().w(INDENT).self_stretch().items_stretch().pl(ARROW / 2.0);
                    ui.open(guide, Content::Box);
                    ui.leaf(
                        Style::default().w(1).bg(t.border),
                        (0.0, 0.0),
                        Content::Rule,
                    );
                    ui.ctx.tree.close();
                }
                if branch {
                    toggle |= ui.tree_arrow(turn).clicked;
                } else {
                    ui.leaf(Style::default().w(ARROW), (0.0, 0.0), Content::Box);
                }
                if let Some(icon) = icon {
                    ui.icon_slot(&icon, t.font_size + 2.0, t.muted_foreground);
                    ui.leaf(Style::default().w(6), (0.0, 0.0), Content::Box);
                }
                ui.text_from(label.clone()).truncate();
            });
            ui.ctx.tree.close();
            ui.ctx.tree.close();
            let access = ui.describe(id, node, accesskit::Role::TreeItem);
            access.label = label;
            access.selected = Some(selected);
            access.level = Some(tree.depth);
            access.disabled = disabled;
        }
        let ui = &mut *tree.ui;
        if toggle {
            open = !open;
            ui.ctx.toggles.insert(id, (open, frame));
            // Taken into the app's set by the next pass.
            ui.ctx.relayout |= tree.expanded.is_some();
        }
        if let Some(access) = (ui.ctx.access.last_mut()).filter(|a| a.id == id) {
            access.expanded = branch.then_some(open);
        }
        let line = TreeLine {
            tree: tree.tree,
            item: id,
            parent: tree.parent,
            branch,
            open,
            selected,
        };
        if !tree.closing {
            ui.ctx.tree_lines.push(line);
        }
        // The children are declared while open, and until they have closed. On the way they
        // are clipped to last frame's height times the progress, so the rows below slide.
        if let Some(f) = children.filter(|_| open || turn > 0.0) {
            tree.flush();
            let body = Style::column().w_fill();
            let body_id = id.with("children");
            // A moving body shows its last height times the progress, as `begin_reveal` clips.
            let shown = tree.ui.ctx.local_rect_of(body_id).map_or(0.0, |r| r.h) * turn;
            let moving = tree.ui.begin_reveal(body_id, turn, body);
            let start = tree.y;
            let outer = (
                tree.parent.replace(id),
                tree.depth,
                tree.closing,
                tree.window,
            );
            tree.depth += 1;
            tree.closing |= !open;
            if moving {
                tree.window.1 = tree.window.1.min(start + shown);
            }
            let saved = (tree.ui.parent, tree.ui.counts);
            (tree.ui.parent, tree.ui.counts) = (id, [0; super::KINDS]);
            f(tree);
            tree.flush();
            (tree.ui.parent, tree.ui.counts) = saved;
            (tree.parent, tree.depth, tree.closing, tree.window) = outer;
            if moving {
                tree.y = start + shown;
            }
            tree.ui.end_reveal(moving);
        }
        response
    }
}

impl Ui<'_> {
    /// The arrow of a folder: a small one, pointing right at `turn` 0 and down at 1.
    fn tree_arrow(&mut self, turn: f32) -> Response {
        self.canvas(ARROW, ARROW).paint(|p| {
            let (sin, cos) = (turn * std::f32::consts::FRAC_PI_2).sin_cos();
            let c = ARROW / 2.0;
            let at = |x: f32, y: f32| (c + x * cos - y * sin, c + x * sin + y * cos);
            let color = p.theme().muted_foreground.alpha(0.7);
            p.line(at(-1.5, -3.0), at(1.5, 0.0), 1.25, color);
            p.line(at(1.5, 0.0), at(-1.5, 3.0), 1.25, color);
        })
    }
}
