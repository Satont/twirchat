//! Keyboard: focus movement, revealing the focused widget, claimed keys and Escape.

use cpui_render::Rect;

use super::{Context, FocusRequest, ScrollState, scroll_px};
use crate::id::Id;
use crate::input::{Key, KeySet, Shortcut};
use crate::inspect::FocusVia;
use crate::layout::NONE;

impl Context {
    /// Claims `keys`, so [`Ui::key_pressed`](crate::Ui::key_pressed) no longer reports them.
    pub(crate) fn claim_keys(&mut self, keys: KeySet) {
        self.handling = self.handling.union(keys);
    }

    pub(crate) fn key_claimed(&self, key: Key) -> bool {
        self.handled.union(self.handling).contains(key)
    }

    pub(crate) fn shortcut_claimed(&self, shortcut: Shortcut) -> bool {
        self.handled.union(self.handling).covers(shortcut)
    }

    /// Focuses a widget and builds again to apply it this frame. Key-driven focus shows the ring.
    pub(crate) fn request_focus(&mut self, id: Id, keyboard: bool) {
        // Skip if focused, else per-frame callers never idle or scroll away.
        if self.has_focus(id) {
            return;
        }
        (self.focus, self.reveal_focus) = (Some(id), true);
        self.focus_visible = keyboard;
        self.settle = true;
    }

    /// Whether widget `id` has the keyboard, itself or in one of its parts.
    pub(crate) fn has_focus(&self, id: Id) -> bool {
        let mut parts = self.parts.iter().chain(&self.parts_before);
        self.focus == Some(id)
            || parts.any(|&(whole, part)| whole == id && self.focus == Some(part))
    }

    /// Whether `id` has the focus or is about to, so that a widget keeps it built.
    pub(crate) fn wants_focus(&self, id: Id) -> bool {
        self.focus == Some(id) || self.focus_requests.iter().any(|request| request.id == id)
    }

    pub(crate) fn focus_target(&self, id: Id) -> Option<(Id, u32)> {
        let candidates = || self.focusables.iter().chain(&self.menu_items);
        candidates().find(|&&(target, _)| target == id).copied().or_else(|| {
            let &(_, part) = self.parts.iter().find(|&&(whole, _)| whole == id)?;
            candidates().find(|&&(target, _)| target == part).copied()
        })
    }

    /// Commits an entry target only if it belongs to the dialog that still owns the keyboard.
    pub(super) fn apply_entry_focus(&mut self) -> Option<Id> {
        let entry = self.entry_focus.take()?;
        if self.modal != Some(entry.scrim) {
            return None;
        }
        let (target, node) = self.focus_target(entry.target)?;
        // A different floating layer (even one declared later) is not the dialog's body.
        if self.layers[node as usize] == self.layers[entry.panel as usize]
            && self.opacities[node as usize] > 0.0
            && let Some((_, full)) = self.focus_rects(target, node)
            && self.reveal_plan(node, full, true, |_, _| {}).is_some()
        {
            self.request_focus(target, entry.keyboard);
            self.reveal_focus = true;
            return Some(target);
        }
        None
    }

    /// Restored focus on a composite belongs to its representative part.
    pub(super) fn focus_parts(&mut self) {
        if !self.parts.is_empty()
            && let Some(id) = self.focus
            && let Some((target, _)) = self.focus_target(id)
            && target != id
        {
            (self.focus, self.settle) = (Some(target), true);
        }
    }

    /// Validate against this pass's controls, even when the response comes from a previous frame.
    pub(crate) fn request_widget_focus(&mut self, id: Id) {
        let keyboard = self.input.keyboard_origin();
        let modal = self.modal_before || self.modal.is_some();
        let target = self.focus_target(id);
        if let Some((target, _)) = target
            && !modal
        {
            self.focus_requests.clear();
            self.request_focus(target, keyboard);
            return;
        }
        if target.is_none() && self.access.iter().any(|a| a.id == id) {
            return;
        }
        // A request ahead of declaration must not send the remaining keys to the old focus.
        if !modal && !self.has_focus(id) && self.input.hold_for_focus(self.handling) {
            self.settle = true;
        }
        self.focus_requests.retain(|request| request.id != id);
        self.focus_requests.push(FocusRequest { id, keyboard });
    }

    /// An enabled input can take keys as it is first built, unless a modal owns the focus.
    pub(crate) fn request_autofocus(&mut self, id: Id) {
        if self.modal_before || self.modal.is_some() {
            self.request_widget_focus(id);
        } else {
            self.focus_requests.clear();
            self.request_focus(id, self.input.keyboard_origin());
        }
    }

    /// Takes the keyboard focus from the widget that has it, except an item of an open menu or
    /// select, whose arrows are claimed from the app either way.
    pub(crate) fn clear_focus(&mut self) {
        // A request waiting for a modal would take the focus back once the modal closes.
        self.focus_requests.clear();
        // The menu may be declared after this call: then the last pass knows its items.
        let mut items = self.menu_items.iter().chain(&self.menu_items_before);
        if self.focus.is_some_and(|focus| items.any(|&(id, _)| id == focus)) {
            return;
        }
        // Built again, widgets declared before this show no focus, and no input method opens.
        self.settle |= self.focus.take().is_some();
        // A widget Tab just reached would still select its text.
        self.tabbed = None;
    }

    pub(super) fn apply_focus_requests(&mut self) {
        let mut retry = true;
        while let Some(request) = self.focus_requests.last().copied() {
            let id = request.id;
            if let Some((target, node)) = self.focus_target(id) {
                self.sought_focus = None;
                self.focus_requests.clear();
                if self.layers[node as usize] >= self.modal_floor() {
                    self.request_focus(target, request.keyboard);
                    // A successful focus request wins over the dialog's default.
                    self.entry_focus = None;
                } else {
                    // Resolve the original widget again when the modal closes.
                    self.focus_requests.push(request);
                }
                return;
            }

            // A declared but non-focusable widget ignores the request. A missing row may need
            // one more pass to be built; that pass sees all the pending requests at once.
            retry &= self.sought_focus != Some(id);
            if retry && !self.rects.contains_key(&id) && !self.access.iter().any(|a| a.id == id) {
                self.sought_focus = Some(id);
                self.settle = true;
                return;
            }
            self.focus_requests.pop();
        }
    }

    /// Returns whether Escape should close this popup: it is the topmost closable one, or none was
    /// laid out last pass. Also registers it as closable and claims Escape.
    pub(crate) fn escape_closes(&mut self, closer: Id) -> bool {
        self.register_closer(closer);
        self.input.keys.contains(&Key::Escape) && self.escape_target.is_none_or(|t| t == closer)
    }

    /// Registers `closer` as closable with Escape without closing it this pass.
    pub(crate) fn register_closer(&mut self, closer: Id) {
        self.closers.push((closer, None));
        self.claim_keys(KeySet::of(&[Key::Escape]));
    }

    /// Registers `closer`, laid out as `node` and passed through by the pointer, as closable with
    /// Escape, which [`Self::is_top_closer`] then tells next pass.
    pub(crate) fn register_closer_at(&mut self, closer: Id, node: u32) {
        self.closers.push((closer, Some(node)));
        self.claim_keys(KeySet::of(&[Key::Escape]));
    }

    /// Returns whether the previous pass had anything for Escape to close.
    pub(crate) fn has_closer(&self) -> bool {
        self.escape_target.is_some()
    }

    /// Returns whether `closer` was the topmost closable popup in the previous pass.
    pub(crate) fn is_top_closer(&self, closer: Id) -> bool {
        self.escape_target == Some(closer)
    }

    pub(crate) fn modal_floor(&self) -> u16 {
        self.modal.map_or(0, |node| self.layers[node as usize])
    }

    /// Drops keyboard focus below the top modal, after its opening has saved the prior focus.
    pub(super) fn contain_modal_focus(&mut self) {
        if std::mem::take(&mut self.modal_focus_restored) {
            // A button can close its own dialog after this pass laid out its scrim.
            self.settle = true;
            return;
        }
        let Some(focus) = self.focus.filter(|_| self.modal.is_some()) else {
            return;
        };
        let floor = self.modal_floor();
        let inside = self
            .focusables
            .iter()
            .chain(&self.menu_items)
            .any(|&(id, node)| id == focus && self.layers[node as usize] >= floor);
        if !inside {
            self.focus = None;
            self.settle = true;
        }
    }

    /// Tab and Shift+Tab cycle through reachable focusables within the top modal, if any.
    pub(super) fn move_focus(&mut self) -> Option<Id> {
        let floor = self.modal_floor();
        let (tree, clips, layers) = (&self.tree, &self.clips, &self.layers);
        // What a table has scrolled away across is still reached, and then shown.
        let panned = |n: usize, rect: Rect| {
            let mut at = tree.nodes[n].parent;
            while at != NONE && !tree.nodes[at as usize].pans {
                at = tree.nodes[at as usize].parent;
            }
            at != NONE && {
                let area = clips[at as usize].intersect(tree.window_rect(at as usize));
                let win = tree.transform_of(n).rect(rect);
                let beside = win.x >= area.right() || win.right() <= area.x;
                let level = win.y < area.bottom() && win.bottom() > area.y;
                area.w > 0.0 && area.h > 0.0 && beside && level
            }
        };
        let reachable = |&(id, node): &(Id, u32)| {
            let n = node as usize;
            let opacity = if self.opacities[n] > 0.0 {
                self.opacities[n]
            } else {
                self.reveal_on_focus
                    .iter()
                    .find(|&&(target, _)| target == id)
                    .map_or(0.0, |&(_, gate)| self.opacities[gate as usize])
            };
            if layers[n] < floor || opacity <= 0.0 {
                return false;
            }
            let Some((seen, full)) = self.focus_rects(id, node) else {
                return false;
            };
            let visible = seen.w > 0.0 && seen.h > 0.0;
            if self.scrollers.is_empty() {
                return visible;
            }
            self.reveal_plan(node, full, true, |_, _| {})
                .is_some_and(|vertical| visible || vertical || panned(n, full))
        };
        // Use the focused stop as the origin, even if Tab would skip it after a click.
        let split = self
            .focusables
            .iter()
            .position(|stop| Some(stop.0) == self.focus && reachable(stop))
            .map_or(0, |i| i + usize::from(!self.input.shift));
        let (before, after) = self.focusables.split_at(split);
        let eligible = |stop: &&(Id, u32)| !self.tab_skipped.contains(&stop.0) && reachable(stop);
        let &(id, _) = if self.input.shift {
            before.iter().rev().chain(after.iter().rev()).find(eligible)
        } else {
            after.iter().chain(before).find(eligible)
        }?;
        let next = Some(id);
        self.focus = next;
        self.focus_via = match self.input.shift {
            true => FocusVia::BackTab,
            false => FocusVia::Tab,
        };
        (self.focus_visible, self.tabbed, self.reveal_focus) = (true, next, true);
        next
    }

    /// Plans a reveal from the layout actually drawn. Returns whether the visible target moves
    /// vertically, or `None` if it cannot be revealed. Nothing scrolls until the plan is applied.
    fn reveal_plan(
        &self,
        mut node: u32,
        mut rect: Rect,
        override_scroll: bool,
        mut change: impl FnMut(Id, f32),
    ) -> Option<bool> {
        let nodes = &self.tree.nodes;
        let mut vertical = false;
        loop {
            let child = &nodes[node as usize];
            // Outer areas only need to reveal the portion that survives the inner clips.
            rect = child.clip_rect(rect);
            if rect.w <= 0.0 || rect.h <= 0.0 {
                return None;
            }
            let parent = child.parent;
            if parent == NONE || child.float.is_some() {
                let visible = rect.intersect(nodes[0].rect);
                return (visible.w > 0.0 && visible.h > 0.0).then_some(vertical);
            }
            node = parent;
            rect = self.tree.child_to_parent(parent as usize, rect);
            // A pinned child stays put when its parent scrolls.
            if child.pin.is_some() {
                continue;
            }
            let area = &nodes[parent as usize];
            let eff_scale = self.scale * self.tree.transform_of(parent as usize).scale;
            let own = self.scroll_nodes.get(parent as usize).copied().unwrap_or_else(|| {
                let mut axes = [None; 2];
                if let Some(&(id, _, horizontal)) = self.scrollers.first().filter(|s| s.1 == parent)
                {
                    axes[usize::from(horizontal)] = Some(id);
                }
                axes
            });
            let followed = self.followers.iter().filter(|f| f.1 == parent);
            for id in own.into_iter().flatten().chain(followed.map(|f| super::across(f.0))) {
                let Some(state) = self.scroll.get(&id) else {
                    continue;
                };
                let drawn = if state.horizontal {
                    area.scroll.0
                } else {
                    area.scroll.1
                };
                let offset =
                    if !override_scroll && self.focus_offsets.iter().any(|&(area, _)| area == id) {
                        state.offset
                    } else {
                        state.offset_to_reveal(area.content_in(area.rect), rect, drawn, eff_scale)
                    };
                let pixels = scroll_px(offset, eff_scale) - drawn;
                if state.horizontal {
                    rect.x -= pixels as f32 / eff_scale;
                } else {
                    rect.y -= pixels as f32 / eff_scale;
                    vertical |= pixels != 0;
                }
                if offset != state.offset || (override_scroll && pixels != 0) {
                    change(id, offset);
                }
            }
        }
    }

    /// Up and Down: cycles through the topmost menu, starting at an end if focus is outside.
    pub(super) fn move_in_menu(&mut self) {
        let step = (self.input.widget_keys().iter()).fold(0i32, |step, key| match key {
            Key::Down => step + 1,
            Key::Up => step - 1,
            _ => step,
        });
        let layer_of = |&(_, node): &(Id, u32)| self.layers[node as usize];
        let floor = self.modal_floor();
        let Some(top) = self
            .menu_items
            .iter()
            .map(layer_of)
            .max()
            .filter(|&layer| step != 0 && layer >= floor)
        else {
            return;
        };
        let items = || self.menu_items.iter().filter(|item| layer_of(item) == top);
        let count = items().count() as i32;
        let current = items().position(|&(id, _)| Some(id) == self.focus);
        let next = match current {
            Some(i) => (i as i32 + step).rem_euclid(count),
            None if step > 0 => 0,
            None => count - 1,
        };
        self.focus = items().nth(next as usize).map(|&(id, _)| id);
        self.focus_visible = true;
        // Scroll the item into view in a tall menu.
        self.reveal_focus = true;
    }

    /// Scrolls enclosing scroll areas minimally to show the focused widget; laid out next pass.
    pub(super) fn reveal_focused(&mut self, override_scroll: bool) {
        let Some(focus) = self.focus else {
            return;
        };
        // Menu items are not Tab stops but arrows focus them.
        let mut candidates = self.focusables.iter().chain(&self.menu_items);
        if let Some(&(_, node)) = candidates.find(|&&(id, _)| id == focus) {
            if let Some((_, full)) = self.focus_rects(focus, node) {
                self.reveal_rect(node, full, override_scroll);
            }
        } else {
            // A row far from view is built only once it has the focus, as the next pass does.
            self.reveal_focus = self.settle;
        }
    }

    /// Scrolls enclosing scroll areas minimally to show widget `id`, if it was declared this
    /// pass; laid out next pass.
    pub(super) fn reveal_widget(&mut self, id: Id) {
        let mut candidates = self.widgets.iter().chain(&self.focusables);
        if let Some(&(_, node)) = candidates.find(|&&(widget, _)| widget == id) {
            let full =
                self.focus_rects(id, node).map_or(self.tree.nodes[node as usize].rect, |r| r.1);
            self.reveal_rect(node, full, false);
        }
    }

    /// Scrolls the enclosing scroll areas on the widget's layer minimally to show `rect`, part of it.
    pub(super) fn reveal_rect(&mut self, node: u32, rect: Rect, override_scroll: bool) {
        if self.scrollers.is_empty() {
            return;
        }
        let mut offsets = std::mem::take(&mut self.reveal_offsets);
        if self
            .reveal_plan(node, rect, override_scroll, |id, offset| {
                offsets.push((id, offset))
            })
            .is_some()
        {
            for &(id, offset) in &offsets {
                if override_scroll {
                    if let Some(entry) = self.focus_offsets.iter_mut().find(|entry| entry.0 == id) {
                        entry.1 = offset;
                    } else {
                        self.focus_offsets.push((id, offset));
                    }
                }
                let state = self.scroll.get_mut(&id).unwrap();
                if state.offset != offset {
                    state.offset = offset;
                    self.inertia.iter_mut().for_each(|i| i.stop(id));
                    self.relayout = true;
                }
            }
        }
        offsets.clear();
        self.reveal_offsets = offsets;
    }
}

impl ScrollState {
    fn offset_to_reveal(&self, view: Rect, rect: Rect, drawn: i32, scale: f32) -> f32 {
        const MARGIN: f32 = 8.0;
        let (start, at, length) = if self.horizontal {
            (view.x, rect.x, rect.w)
        } else {
            (view.y, rect.y, rect.h)
        };
        // An app request may have updated the offset after this rectangle was laid out.
        let at = at - (scroll_px(self.offset, scale) - drawn) as f32 / scale;
        let before = at - (start + MARGIN);
        let after = at + length - (start + self.viewport - MARGIN);
        // Scroll minimally; align the start of a target too large for the view.
        let delta = if before < 0.0 {
            before
        } else {
            after.max(0.0).min(before)
        };
        (self.offset + delta).clamp(0.0, (self.extent - self.viewport).max(0.0))
    }
}
