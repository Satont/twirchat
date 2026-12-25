//! Scroll areas that come to rest on a child; see `Container::snap_start`.

use std::time::Duration;

use super::{Context, ScrollState};
use crate::id::Id;
use crate::inertia::Inertia;
use crate::motion::MotionEffect;
use crate::style::Align;

/// How long a wheel or trackpad has not scrolled an area before it snaps; momentum after a
/// trackpad gesture comes faster than this.
const QUIET: Duration = Duration::from_millis(150);

impl Context {
    /// Moves each snapping area that input left at rest to its nearest snap point, gliding there
    /// unless motion is off. One still scrolled by input, momentum or its scrollbar waits.
    pub(super) fn settle_snaps(&mut self) {
        let now = self.now();
        for i in 0..self.snaps.len() {
            let (id, align) = self.snaps[i];
            let Some(&(_, node, horizontal)) = self.scrollers.iter().find(|s| s.0 == id) else {
                continue;
            };
            let axis = usize::from(horizontal);
            // A fling lands on the point nearest where it would have stopped.
            if let Some((flung, reach)) = self.inertia[axis].unaimed_fling()
                && flung == id
                && let Some(state) = self.scroll.get(&id)
            {
                let target =
                    self.snap_target(id, node, horizontal, align, state, state.offset + reach);
                self.inertia[axis].aim(target - state.offset);
                continue;
            }
            let moving = |i: &Inertia| i.target() == Some(id) || i.gliding() == Some(id);
            if self.inertia.iter().any(moving) || self.active == Some(id.with("thumb")) {
                continue;
            }
            if let Some((area, at)) = self.scroll_gesture[axis]
                && area == id
                && now.saturating_duration_since(at) < QUIET
            {
                self.wake_at(at + QUIET);
                continue;
            }
            let Some(state) = self.scroll.get(&id) else {
                continue;
            };
            // Only input moves it off its snap point: code and new content leave it where they put
            // it.
            if state.moved_at <= state.settled_at {
                continue;
            }
            let target = self.snap_target(id, node, horizontal, align, state, state.offset);
            let delta = target - state.offset;
            if let Some(state) = self.scroll.get_mut(&id) {
                state.settled_at = Some(now);
            }
            if (delta * self.scale).abs() < 0.5 {
                continue;
            }
            if self.theme.motion_enabled(MotionEffect::Scroll) {
                self.inertia[axis].snap(id, delta, now, self.dt);
                self.repaint = true;
            } else if let Some(state) = self.scroll.get_mut(&id) {
                state.offset = target;
                self.relayout = true;
            }
        }
    }

    /// The offset of the snap point nearest `near`: where the `align` part of a child of
    /// `node`, or of a row of a virtual list, meets the same part of the area. Its start and end
    /// count too, so that one already there stays.
    fn snap_target(
        &self,
        id: Id,
        node: u32,
        horizontal: bool,
        align: Align,
        state: &ScrollState,
        near: f32,
    ) -> f32 {
        let part = match align {
            Align::Center => 0.5,
            Align::End => 1.0,
            _ => 0.0,
        };
        let (offset, view) = (near, state.viewport);
        let max = (state.extent - view).max(0.0);
        let nearest = |a: &f32, b: &f32| (a - offset).abs().total_cmp(&(b - offset).abs());
        let ends = [0.0, max];
        let heights = self.lists.get(&id).and_then(|list| list.heights.as_ref());
        let target = if let Some(heights) = heights {
            // The row there and its neighbors, built or not.
            let at = heights.row_at(offset + part * view);
            let rows = at.saturating_sub(1)..(at + 2).min(heights.len());
            let points =
                rows.map(|row| heights.offset_of(row) + part * (heights.height(row) - view));
            ends.into_iter().chain(points).min_by(nearest)
        } else if state.row > 0.0 {
            let row = state.row;
            let last = ((state.extent / row).round() - 1.0).max(0.0);
            let k = ((offset + part * (view - row)) / row).round().clamp(0.0, last);
            let point = k * row + part * (row - view);
            ends.into_iter().chain([point]).min_by(nearest)
        } else {
            let n = &self.tree.nodes[node as usize];
            let p = n.style.padding;
            // Children are laid out where the area's drawn offset puts them.
            let (start, laid) = match horizontal {
                true => (n.rect.x + p.left, n.scroll.0 as f32 / self.scale),
                false => (n.rect.y + p.top, n.scroll.1 as f32 / self.scale),
            };
            let point = |(at, len): (f32, f32)| laid + at - start + part * (len - view);
            let points = self.tree.in_flow(node).map(|c| match horizontal {
                true => point((c.rect.x, c.rect.w)),
                false => point((c.rect.y, c.rect.h)),
            });
            ends.into_iter().chain(points).min_by(nearest)
        };
        target.unwrap_or(state.offset).clamp(0.0, max)
    }
}
