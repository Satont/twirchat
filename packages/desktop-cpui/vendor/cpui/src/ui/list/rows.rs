//! What a virtual list keeps between passes when its rows differ in height or have keys: their
//! heights, and a row in view that stays where it is as the rows above it change.

use std::ops::Range;

use crate::context::Context;
use crate::id::Id;

/// The scope of a row of the list with the given id, from the row's key.
pub(super) type RowScope<'k> = &'k dyn Fn(Id, usize) -> Id;

/// How tall a list's rows are.
#[derive(Clone, Copy)]
pub(crate) enum RowHeight {
    Fixed(f32),
    /// As tall as their content; a row not built yet counts as this tall.
    Estimated(f32),
}

/// A row to scroll a list to when it is next declared.
#[derive(Clone, Copy)]
pub(crate) struct RowRequest {
    pub(super) list: Id,
    pub(super) row: usize,
    pub(super) aim: Aim,
}

/// A row a list glides to, kept from frame to frame: where the glide was last aimed, so that
/// another moving it, as the wheel or a press, is told from rows being measured.
#[derive(Clone, Copy)]
pub(crate) struct RowGoal {
    pub(super) request: RowRequest,
    pub(super) aimed: f32,
}

impl RowGoal {
    /// The list that glides.
    pub(crate) fn list(&self) -> Id {
        self.request.list
    }
}

#[derive(Clone, Copy)]
pub(super) enum Aim {
    /// Just into view: from the side it was first reached from, once the list looks again.
    Reveal(Option<f32>),
    /// To the top, this far above it.
    Top(f32),
}

/// Where the rows of a list are: evenly spaced, or as their heights say.
#[derive(Clone, Copy)]
pub(super) enum Places<'h> {
    Even { height: f32, count: usize },
    Own(&'h Heights),
}

impl Places<'_> {
    fn len(self) -> usize {
        match self {
            Places::Even { count, .. } => count,
            Places::Own(heights) => heights.len(),
        }
    }

    /// The top and height of `row`.
    pub(super) fn span(self, row: usize) -> (f32, f32) {
        match self {
            Places::Even { height, .. } => (row as f32 * height, height),
            Places::Own(heights) => (heights.offset_of(row), heights.height(row)),
        }
    }

    /// The span of `row`, or of the last row, unless it is only estimated; empty at the top for
    /// a list without rows.
    pub(super) fn known(self, row: usize) -> Option<(f32, f32)> {
        let Some(last) = self.len().checked_sub(1) else {
            return Some((0.0, 0.0));
        };
        match self {
            Places::Own(heights) if !heights.is_measured(row.min(last)) => None,
            _ => Some(self.span(row.min(last))),
        }
    }

    /// The row at `offset`, or the first or last row beyond them.
    pub(super) fn row_at(self, offset: f32) -> usize {
        match self {
            Places::Even { height, count } => {
                ((offset / height) as usize).min(count.saturating_sub(1))
            }
            Places::Own(heights) => heights.row_at(offset),
        }
    }

    /// Whether the rows from `row` to the end are placed as they are, none of them estimated.
    pub(super) fn measured_from(self, row: usize) -> bool {
        match self {
            Places::Even { .. } => true,
            Places::Own(heights) => (row..heights.len()).all(|row| heights.is_measured(row)),
        }
    }

    pub(super) fn total(self) -> f32 {
        self.span(self.len()).0
    }
}

#[derive(Default)]
pub(crate) struct ListRows {
    /// `None` for rows of one height, `fixed`.
    pub(crate) heights: Option<Heights>,
    fixed: f32,
    count: usize,
    /// The row at the top of the view, and its key.
    pub(super) top: usize,
    pub(super) key: Option<Id>,
    /// The row that measuring keeps in place: the one at the top a pass earlier, while it is
    /// still built, so that scrolling goes as far as asked over rows not measured before.
    pub(super) held: usize,
    /// The rows built this pass.
    pub(super) built: Range<usize>,
    /// The last pass that declared it.
    pub(crate) seen: u64,
}

impl ListRows {
    pub(super) fn places(&self) -> Places<'_> {
        match &self.heights {
            Some(heights) => Places::Own(heights),
            None => Places::Even {
                height: self.fixed,
                count: self.count,
            },
        }
    }

    /// Takes this pass's rows. With keys, finds the top row again if rows were added or removed
    /// above it, and returns how far that moved it.
    pub(super) fn update(
        &mut self,
        count: usize,
        height: RowHeight,
        key: Option<(Id, RowScope<'_>)>,
    ) -> f32 {
        let was = self.places().span(self.top).0;
        let moved = key.zip(self.key).and_then(|((list, key), wanted)| {
            let at = |row: usize| row < count && key(list, row) == wanted;
            if at(self.top) {
                return None;
            }
            // Most often as many rows came or went above it as the count changed by.
            let guess = (self.top + count).saturating_sub(self.count);
            let near = |d| [self.top.checked_sub(d), Some(self.top + d)];
            let outward = (1..count.max(self.top + 1)).flat_map(near).flatten();
            std::iter::once(guess).chain(outward).find(|&row| at(row))
        });
        if let Some(row) = moved {
            let by = row as isize - self.top as isize;
            if let Some(heights) = &mut self.heights {
                heights.shift(by);
            }
            self.held = self.held.saturating_add_signed(by);
            self.top = row;
        }
        match height {
            RowHeight::Fixed(height) => (self.heights, self.fixed) = (None, height),
            RowHeight::Estimated(estimate) => {
                self.heights.get_or_insert_default().resize(count, estimate);
            }
        }
        self.count = count;
        moved.map_or(0.0, |row| self.places().span(row).0 - was)
    }
}

/// The heights of a list's rows: as measured, or the estimate before. A binary indexed tree of
/// them finds a row's offset, and the row at an offset, in logarithmic time.
#[derive(Default)]
pub(crate) struct Heights {
    estimate: f32,
    /// Negative for a row not measured.
    rows: Vec<f32>,
    sums: Vec<f64>,
    smallest: Option<f32>,
}

impl Heights {
    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    fn is_measured(&self, row: usize) -> bool {
        self.rows.get(row).is_some_and(|&h| h >= 0.0)
    }

    pub(crate) fn height(&self, row: usize) -> f32 {
        let measured = self.rows.get(row).copied().filter(|&h| h >= 0.0);
        measured.unwrap_or(self.estimate)
    }

    pub(crate) fn offset_of(&self, row: usize) -> f32 {
        let (mut i, mut sum) = (row.min(self.len()), 0.0);
        while i > 0 {
            sum += self.sums[i - 1];
            i &= i - 1;
        }
        sum as f32
    }

    pub(super) fn total(&self) -> f32 {
        self.offset_of(self.len())
    }

    /// The row at `offset`, or the first or last row beyond them.
    pub(crate) fn row_at(&self, offset: f32) -> usize {
        let (mut row, mut rest) = (0, f64::from(offset));
        let mut step = self.len().checked_ilog2().map_or(0, |log| 1 << log);
        while step > 0 {
            if row + step <= self.len() && self.sums[row + step - 1] <= rest {
                rest -= self.sums[row + step - 1];
                row += step;
            }
            step >>= 1;
        }
        row.min(self.len().saturating_sub(1))
    }

    /// The rows to build for a view of `viewport` at `offset`, and one on each side. A `rest`
    /// row, or the end, in view stays where it is as rows are measured, so they are counted from
    /// it. Rows not measured count as the smallest seen, to fill the view whatever the estimate.
    pub(super) fn window(&self, offset: f32, viewport: f32, rest: usize) -> Range<usize> {
        let least = self.smallest.unwrap_or(self.estimate);
        let least = least.min(self.estimate).max(8.0);
        let tall = |row: usize| {
            if self.is_measured(row) {
                self.rows[row]
            } else {
                least
            }
        };
        let rest = rest.min(self.len());
        let below = self.offset_of(rest) - offset;
        let (from, y) = if (0.0..=viewport + 1.0).contains(&below) {
            (rest, below)
        } else {
            let top = self.row_at(offset);
            (top, self.offset_of(top) - offset)
        };
        let (mut end, mut down) = (from, y);
        while end < self.len() && down < viewport {
            down += tall(end);
            end += 1;
        }
        // Cut short by the end, the view comes to rest there, and shows more above.
        let (mut start, mut up) = (from, y + (viewport - down).max(0.0));
        while start > 0 && up > 0.0 {
            start -= 1;
            up -= tall(start);
        }
        start.saturating_sub(1)..(end + 1).min(self.len())
    }

    /// Records a row's height, and returns whether that changed where rows are.
    fn measure(&mut self, row: usize, height: f32) -> bool {
        let new = !self.is_measured(row);
        let delta = height - self.height(row);
        self.smallest = Some(self.smallest.map_or(height, |h| h.min(height)));
        if delta.abs() < 0.01 {
            if new {
                self.rows[row] = self.estimate;
            }
            return false;
        }
        self.rows[row] = height;
        let mut i = row + 1;
        while i <= self.len() {
            self.sums[i - 1] += f64::from(delta);
            i += i & i.wrapping_neg();
        }
        true
    }

    fn resize(&mut self, count: usize, estimate: f32) {
        if self.estimate != estimate {
            self.estimate = estimate;
            self.rebuild();
        }
        // A prefix of the tree is the tree of the prefix.
        self.rows.truncate(count);
        self.sums.truncate(count);
        while self.rows.len() < count {
            self.rows.push(-1.0);
            self.push_sum(estimate);
        }
    }

    /// Adds `by` rows at the start, or removes as many.
    fn shift(&mut self, by: isize) {
        if by > 0 {
            let added = std::iter::repeat_n(-1.0, by as usize);
            self.rows.splice(0..0, added);
        } else {
            self.rows.drain(..by.unsigned_abs().min(self.rows.len()));
        }
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.sums.clear();
        for row in 0..self.rows.len() {
            self.push_sum(self.height(row));
        }
    }

    fn push_sum(&mut self, height: f32) {
        let i = self.sums.len() + 1;
        let (mut below, mut sum) = (i - 1, f64::from(height));
        while below > i & (i - 1) {
            sum += self.sums[below - 1];
            below &= below - 1;
        }
        self.sums.push(sum);
    }
}

impl Context {
    /// Takes the heights of the rows this pass laid out, before the scroll areas are settled.
    pub(crate) fn measure_rows(&mut self) {
        for &(id, node, _) in &self.scrollers {
            let Some(list) = self.lists.get_mut(&id) else {
                continue;
            };
            let Some(heights) = &mut list.heights else {
                continue;
            };
            let Some(state) = self.scroll.get_mut(&id) else {
                continue;
            };
            let held = list.held;
            let (within, tall) = (state.offset - heights.offset_of(held), heights.height(held));
            // The first child is the space of the rows above.
            let rows = self.tree.in_flow(node).skip(1);
            let mut changed = false;
            for (row, node) in list.built.clone().zip(rows) {
                changed |= heights.measure(row, node.rect.h);
            }
            if !changed {
                continue;
            }
            self.relayout = true;
            // A row seen part of the way down stays in view if it became shorter.
            let within = if (0.0..tall).contains(&within) {
                within.min(heights.height(held))
            } else {
                within
            };
            let offset = (heights.offset_of(held) + within).max(0.0);
            state.shift(offset - state.offset);
        }
    }
}
