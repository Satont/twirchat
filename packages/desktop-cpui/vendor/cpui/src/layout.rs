//! Flex layout: fits content bottom-up, distributes space top-down, then places.
//!
//! Nodes are stored in preorder, so subtrees are contiguous. Buffers are reused across frames.

use cpui_render::Rect;

use crate::style::{Align, Direction, Sizing, Style};

/// How a node floating above other content is positioned.
///
/// # Examples
///
/// ```
/// # use cpui::{Place, Style};
/// # cpui::doctest::show(move |ui| {
/// let more = ui.button("More").response();
/// let surface = ui.theme().surface;
/// ui.overlay(Place::Below(more.rect())).style(Style::column().p(8).bg(surface)).children(|ui| {
///     ui.text("Shown below the button");
/// });
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// 4 logical pixels below the rectangle, left-aligned; above it if only that side has room.
    Below(Rect),
    /// 4 logical pixels from `side` of the rectangle `anchor`, on the opposite side if only that
    /// one has room. Along that side it starts where the rectangle starts, is centered on it or
    /// ends where it ends, as `align` is [`Align::Start`], [`Align::Center`] or [`Align::End`];
    /// any other alignment is the start.
    Anchored {
        /// The rectangle to stay beside, in window logical pixels.
        anchor: Rect,
        /// The side of it to appear on.
        side: Side,
        /// Where along that side.
        align: Align,
    },
    /// Top left at `(x, y)`, in window logical pixels.
    At(f32, f32),
    /// In the middle of the window.
    Center,
    /// Filling the window.
    Fill,
    /// Against `side` of the window, with no gap, starting at the window's top or left.
    Edge(Side),
}

/// A side of a rectangle, for what appears beside it.
///
/// # Examples
///
/// ```
/// # use cpui::Side;
/// # cpui::doctest::show(move |ui| {
/// let help = ui.button("Help").response();
/// ui.popover(&help).side(Side::Right).children(|ui| {
///     ui.text("Shown to the right of the button");
/// });
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Side {
    /// Above.
    Top,
    /// To the right.
    Right,
    /// Below.
    #[default]
    Bottom,
    /// To the left.
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Pin {
    /// Distances from the parent's right and top.
    Right { right: f32, top: f32 },
    /// Distances from the parent's left and bottom.
    Bottom { left: f32, bottom: f32 },
}

impl Pin {
    fn origin(self, parent: Rect, size: Rect) -> (f32, f32) {
        match self {
            Pin::Right { right, top } => (parent.right() - right - size.w, parent.y + top),
            Pin::Bottom { left, bottom } => (parent.x + left, parent.bottom() - bottom - size.h),
        }
    }
}

/// Gap from a float to its anchor and the window edges, in logical pixels.
pub(crate) const FLOAT_GAP: f32 = 4.0;

pub(crate) const NONE: u32 = u32::MAX;

/// Bounds of a subtree scale factor; values outside are clamped, and non-positive or non-finite
/// values fall back to 1.
pub(crate) const MIN_SCALE: f32 = 0.05;
pub(crate) const MAX_SCALE: f32 = 16.0;

/// Keeps a subtree scale factor finite and within [`MIN_SCALE`]..=[`MAX_SCALE`].
pub(crate) fn sanitize_scale(factor: f32) -> f32 {
    if factor.is_finite() && factor > 0.0 {
        factor.clamp(MIN_SCALE, MAX_SCALE)
    } else {
        1.0
    }
}

/// Replaces a non-finite translation offset with 0.
pub(crate) fn sanitize_translate(offset: f32) -> f32 {
    if offset.is_finite() { offset } else { 0.0 }
}

/// Replaces a non-positive or non-finite grid track stretch weight with 1.
fn sanitize_weight(weight: f32) -> f32 {
    if weight.is_finite() && weight > 0.0 {
        weight
    } else {
        1.0
    }
}

/// An axis-aligned 2D scale and translation mapping local logical coordinates to another space:
/// `x' = x * scale + x_offset`, `y' = y * scale + y_offset`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Transform {
    pub(crate) scale: f32,
    pub(crate) x: f32,
    pub(crate) y: f32,
}

impl Default for Transform {
    fn default() -> Transform {
        Transform::IDENTITY
    }
}

impl Transform {
    pub(crate) const IDENTITY: Transform = Transform {
        scale: 1.0,
        x: 0.0,
        y: 0.0,
    };

    pub(crate) fn is_identity(self) -> bool {
        self.scale == 1.0 && self.x == 0.0 && self.y == 0.0
    }

    pub(crate) fn point(self, (x, y): (f32, f32)) -> (f32, f32) {
        (self.x + x * self.scale, self.y + y * self.scale)
    }

    pub(crate) fn inverse_point(self, (x, y): (f32, f32)) -> (f32, f32) {
        ((x - self.x) / self.scale, (y - self.y) / self.scale)
    }

    pub(crate) fn rect(self, rect: Rect) -> Rect {
        Rect::new(
            self.x + rect.x * self.scale,
            self.y + rect.y * self.scale,
            rect.w * self.scale,
            rect.h * self.scale,
        )
    }

    pub(crate) fn inverse_rect(self, rect: Rect) -> Rect {
        Rect::new(
            (rect.x - self.x) / self.scale,
            (rect.y - self.y) / self.scale,
            rect.w / self.scale,
            rect.h / self.scale,
        )
    }
}

/// A column of two-child rows sharing a label column, or the row itself.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PairLayout {
    None,
    List { stacked: bool },
    Row,
}

#[derive(Debug, Clone)]
pub(crate) struct Node {
    pub(crate) style: Style,
    /// Leaf content size in logical pixels, without padding.
    pub(crate) content: (f32, f32),
    pub(crate) parent: u32,
    first: u32,
    last: u32,
    next: u32,
    pub(crate) end: u32,
    /// Scroll offsets across and down, in whole physical pixels.
    pub(crate) scroll: (i32, i32),
    /// Scrolls across its direction too: its content does not size it either way.
    pub(crate) both_axes: bool,
    /// Scrolls content across, as a table does.
    pub(crate) pans: bool,
    /// Narrower than its content where there is no room for it.
    pub(crate) yields: bool,
    pub(crate) pairs: PairLayout,
    pub(crate) rect: Rect,
    /// Content width and height without padding: along the layout direction all children with
    /// gaps, across it the widest.
    pub(crate) extent: (f32, f32),
    /// Sized during growth because its share broke its minimum or maximum.
    frozen: bool,
    /// May be narrower than its content: shrinkable text and non-fixed containers of it.
    shrink: bool,
    /// Minimum content width: widest unbreakable unit, or the ellipsis.
    min_content: f32,
    min_w: f32,
    /// Floating: takes no space in the parent.
    pub(crate) float: Option<Place>,
    /// A float at a point such as the pointer: it opens up or left of the point when down or right
    /// runs short, so the point stays on a corner.
    pub(crate) at_pointer: bool,
    /// Pinned: takes no space and does not scroll.
    pub(crate) pin: Option<Pin>,
    /// Ends the line before it in a row that wraps. It is also absolute, so takes no space.
    pub(crate) breaks: bool,
    line: u32,
    /// Content top to first baseline; negative without text.
    baseline: f32,
    /// Index in [`Tree::child_transforms`], or [`NONE`] when children share the parent's space.
    pub(crate) child_transform: u32,
    /// Range `(start, len)` in [`Tree::grid_weights`] for column stretch factors, or `(0, 0)`.
    col_weights: (u32, u32),
    /// Range `(start, len)` in [`Tree::grid_weights`] for row stretch factors, or `(0, 0)`.
    row_weights: (u32, u32),
}

impl Node {
    pub(crate) fn clips_x(&self) -> bool {
        self.style.clip || matches!(self.pairs, PairLayout::List { .. })
    }

    /// Clips a rectangle to this node alone, before applying any ancestor clips.
    pub(crate) fn clip_rect(&self, rect: Rect) -> Rect {
        if self.style.clip {
            rect.intersect(self.rect)
        } else if self.clips_x() {
            rect.intersect(Rect::new(self.rect.x, rect.y, self.rect.w, rect.h))
        } else {
            rect
        }
    }

    /// Where its content draws when it draws in `rect`: `rect` without its padding.
    pub(crate) fn content_in(&self, rect: Rect) -> Rect {
        let pad = self.style.padding;
        let (w, h) = (rect.w - pad.left - pad.right, rect.h - pad.top - pad.bottom);
        Rect::new(rect.x + pad.left, rect.y + pad.top, w, h)
    }

    /// Takes no space in its parent: floating, pinned or absolute.
    fn detached(&self) -> bool {
        self.float.is_some() || self.pin.is_some() || self.style.absolute
    }

    fn wraps(&self) -> bool {
        self.style.wrap && self.style.direction == Direction::Row
    }
}

/// Physical pixels a scroll area's content scrolls by before it is laid out again where it draws;
/// see [`Tree::drawn`].
const SCROLL_BLOCK: i32 = 1 << 16;

#[derive(Default)]
pub(crate) struct Tree {
    pub(crate) nodes: Vec<Node>,
    open: Vec<u32>,
    /// Where each node draws: its top left corner as if nothing scrolled, in logical pixels, and
    /// the whole physical pixels its scroll areas move it by. `rect` is both put together, so
    /// scrolled content covers the same pixels, moved, at any scale, and they can be copied.
    pub(crate) drawn: Vec<((f32, f32), (i32, i32))>,
    /// Per-container child transforms, indexed by [`Node::child_transform`].
    pub(crate) child_transforms: Vec<Transform>,
    /// Accumulated local-to-window transform per node; empty when no container transforms its
    /// children.
    pub(crate) transforms: Vec<Transform>,
    /// Sanitized grid column and row stretch weights, referenced by node ranges.
    grid_weights: Vec<f32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Axis {
    X,
    Y,
}

#[derive(Default)]
struct PairWidths {
    label: f32,
    value: f32,
    label_min: f32,
    value_min: f32,
    gap: f32,
}

impl Tree {
    pub(crate) fn clear(&mut self) {
        self.nodes.clear();
        self.open.clear();
        self.child_transforms.clear();
        self.transforms.clear();
        self.grid_weights.clear();
    }

    /// Stores sanitized grid track weights and returns their `(start, len)` range.
    pub(crate) fn push_grid_weights(&mut self, weights: &[f32]) -> (u32, u32) {
        if weights.is_empty() {
            return (0, 0);
        }
        let start = self.grid_weights.len() as u32;
        self.grid_weights.extend(weights.iter().map(|&w| sanitize_weight(w)));
        (start, weights.len() as u32)
    }

    /// Attaches column and row stretch weight ranges to `index`.
    pub(crate) fn set_grid_weights(&mut self, index: u32, cols: (u32, u32), rows: (u32, u32)) {
        let node = &mut self.nodes[index as usize];
        node.col_weights = cols;
        node.row_weights = rows;
    }

    fn grid_weight(&self, (start, len): (u32, u32), index: u32) -> f32 {
        if index < len {
            self.grid_weights[(start + index) as usize]
        } else {
            1.0
        }
    }

    fn weight_sum(&self, range: (u32, u32), indices: std::ops::Range<u32>) -> f32 {
        if range.1 == 0 {
            (indices.end - indices.start) as f32
        } else {
            indices.map(|k| self.grid_weight(range, k)).sum()
        }
    }

    /// Sets the 2D transform applied to the children of `index`.
    pub(crate) fn set_child_transform(&mut self, index: u32, transform: Transform) {
        if transform.is_identity() {
            return;
        }
        let slot = self.child_transforms.len() as u32;
        self.child_transforms.push(transform);
        self.nodes[index as usize].child_transform = slot;
    }

    /// The transform applied to the children of node `index`, if any.
    pub(crate) fn child_transform_of(&self, index: usize) -> Option<Transform> {
        let slot = self.nodes[index].child_transform;
        (slot != NONE).then(|| self.child_transforms[slot as usize])
    }

    /// The accumulated local-to-window transform of node `index`.
    pub(crate) fn transform_of(&self, index: usize) -> Transform {
        self.transforms.get(index).copied().unwrap_or(Transform::IDENTITY)
    }

    /// The rectangle of node `index` in window logical coordinates.
    pub(crate) fn window_rect(&self, index: usize) -> Rect {
        self.transform_of(index).rect(self.nodes[index].rect)
    }

    /// Maps `rect` from `parent`'s child coordinate space into `parent`'s own coordinate space.
    pub(crate) fn child_to_parent(&self, parent: usize, rect: Rect) -> Rect {
        let Some(t) = self.child_transform_of(parent) else {
            return rect;
        };
        let p = &self.nodes[parent];
        Rect::new(
            p.rect.x + p.style.padding.left + t.x + rect.x * t.scale,
            p.rect.y + p.style.padding.top + t.y + rect.y * t.scale,
            rect.w * t.scale,
            rect.h * t.scale,
        )
    }

    /// The children of node `i` that take space in it.
    pub(crate) fn in_flow(&self, i: u32) -> impl Iterator<Item = &Node> + '_ {
        let first = Some(self.nodes[i as usize].first).filter(|&c| c != NONE);
        let next = |&c: &u32| Some(self.nodes[c as usize].next).filter(|&n| n != NONE);
        let kids = std::iter::successors(first, next).map(|c| &self.nodes[c as usize]);
        kids.filter(|n| !n.detached())
    }

    pub(crate) fn current(&self) -> u32 {
        self.open.last().copied().unwrap_or(NONE)
    }

    pub(crate) fn open(&mut self, style: Style) -> u32 {
        let index = self.nodes.len() as u32;
        let parent = self.current();
        self.nodes.push(Node {
            style,
            content: (0.0, 0.0),
            parent,
            first: NONE,
            last: NONE,
            next: NONE,
            end: NONE,
            scroll: (0, 0),
            both_axes: false,
            pans: false,
            yields: false,
            pairs: PairLayout::None,
            rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            extent: (0.0, 0.0),
            frozen: false,
            shrink: false,
            min_content: 0.0,
            min_w: 0.0,
            float: None,
            at_pointer: false,
            pin: None,
            breaks: false,
            line: 0,
            baseline: -1.0,
            child_transform: NONE,
            col_weights: (0, 0),
            row_weights: (0, 0),
        });
        if parent != NONE {
            let p = &mut self.nodes[parent as usize];
            let previous = p.last;
            p.last = index;
            if previous == NONE {
                p.first = index;
            } else {
                self.nodes[previous as usize].next = index;
            }
        }
        self.open.push(index);
        index
    }

    pub(crate) fn open_float(&mut self, style: Style, place: Place) -> u32 {
        let index = self.open(style);
        self.nodes[index as usize].float = Some(place);
        index
    }

    /// A float whose `place` is a point such as the pointer rather than a position.
    pub(crate) fn open_pointer_float(&mut self, style: Style, place: Place) -> u32 {
        let index = self.open_float(style, place);
        self.nodes[index as usize].at_pointer = true;
        index
    }

    pub(crate) fn pinned(&mut self, style: Style, size: (f32, f32), pin: Pin) -> u32 {
        let index = self.leaf(style.w(size.0).h(size.1), (0.0, 0.0));
        self.nodes[index as usize].pin = Some(pin);
        index
    }

    pub(crate) fn close(&mut self) {
        if let Some(index) = self.open.pop() {
            self.nodes[index as usize].end = self.nodes.len() as u32;
        }
    }

    pub(crate) fn leaf(&mut self, style: Style, content: (f32, f32)) -> u32 {
        let index = self.open(style);
        self.nodes[index as usize].content = content;
        self.close();
        index
    }

    /// A text leaf that can narrow from `content` to `min_content`.
    pub(crate) fn wrap_leaf(&mut self, style: Style, content: (f32, f32), min_content: f32) -> u32 {
        let index = self.leaf(style, content);
        let node = &mut self.nodes[index as usize];
        (node.shrink, node.min_content) = (true, min_content);
        index
    }

    pub(crate) fn set_baseline(&mut self, index: u32, baseline: f32) {
        self.nodes[index as usize].baseline = baseline;
    }

    /// Distance from the node's top to its first baseline; valid after heights are known.
    ///
    /// Containers use the first child's. Textless, empty and wrapping nodes use the bottom.
    fn baseline_of(&self, n: u32) -> f32 {
        let node = &self.nodes[n as usize];
        let top = node.style.padding.top;
        if node.first == NONE {
            return if node.baseline >= 0.0 {
                top + node.baseline
            } else {
                node.rect.h
            };
        }
        let mut child = node.first;
        while child != NONE && self.nodes[child as usize].detached() {
            child = self.nodes[child as usize].next;
        }
        if child == NONE || node.wraps() {
            return node.rect.h;
        }
        let c = &self.nodes[child as usize];
        let child_t = self.child_transform_of(n as usize);
        let child_scale = child_t.map_or(1.0, |t| t.scale);
        let inner = (node.rect.h - top - node.style.padding.bottom).max(0.0) / child_scale;
        let down = match node.style.direction {
            Direction::Column => {
                // A column's first child position depends on the total height.
                let (mut used, mut count) = (0.0f32, 0u32);
                let mut k = node.first;
                while k != NONE {
                    let kid = &self.nodes[k as usize];
                    if !kid.detached() {
                        (used, count) = (used + outer(kid, Axis::Y), count + 1);
                    }
                    k = kid.next;
                }
                used += node.style.main_gap() * count.saturating_sub(1) as f32;
                offset(node.style.main, (inner - used).max(0.0), count) + c.style.margin.top
            }
            Direction::Row | Direction::Stack => {
                let align = c.style.align_self.unwrap_or(node.style.cross);
                offset(align, (inner - outer(c, Axis::Y)).max(0.0), 1) + c.style.margin.top
            }
        };
        let offset_y = child_t.map_or(0.0, |t| t.y);
        top + offset_y + (down + self.baseline_of(child)) * child_scale
    }

    #[cfg(test)]
    pub(crate) fn layout(&mut self) {
        self.layout_widths();
        self.layout_heights(1.0);
    }

    /// Widths come first: the caller then wraps text and writes back its height.
    pub(crate) fn layout_widths(&mut self) {
        while !self.open.is_empty() {
            self.close();
        }
        self.fit(Axis::X);
        self.grow(Axis::X);
    }

    /// Heights come second, then positions, at `scale` for the scroll offsets.
    pub(crate) fn layout_heights(&mut self, scale: f32) {
        self.fit(Axis::Y);
        self.grow(Axis::Y);
        self.place(scale);
    }

    /// Children follow parents, so reverse order is bottom-up.
    fn fit(&mut self, axis: Axis) {
        for i in (0..self.nodes.len()).rev() {
            let node = &self.nodes[i];
            let (pad, sizing, content) = match axis {
                Axis::X => (
                    node.style.padding.left + node.style.padding.right,
                    node.style.width,
                    node.content.0,
                ),
                Axis::Y => (
                    node.style.padding.top + node.style.padding.bottom,
                    node.style.height,
                    node.content.1,
                ),
            };
            let along = main_axis(node.style.direction) == Some(axis);
            let wraps = node.wraps();
            // Baseline row: maximum heights above and below the baseline.
            let by_baseline = axis == Axis::Y && node.style.direction == Direction::Row && !wraps;
            let (mut above, mut below) = (0.0f32, 0.0f32);
            let (mut sum, mut max, mut count) = (0.0f32, 0.0f32, 0u32);
            let (mut min_sum, mut min_max, mut shrink) = (0.0f32, 0.0f32, false);
            let (mut lines, mut line_max, mut line) = (0.0f32, 0.0f32, 0u32);
            let mut child = node.first;
            while child != NONE {
                let c = &self.nodes[child as usize];
                if c.detached() {
                    child = c.next;
                    continue;
                }
                let size = outer(c, axis);
                if c.line != line {
                    lines += line_max + node.style.gaps().1;
                    (line, line_max) = (c.line, 0.0);
                }
                line_max = line_max.max(size);
                if by_baseline && c.style.align_self.unwrap_or(node.style.cross) == Align::Baseline
                {
                    let baseline = self.baseline_of(child) + c.style.margin.top;
                    (above, below) = (above.max(baseline), below.max(size - baseline));
                }
                (sum, max, count) = (sum + size, max.max(size), count + 1);
                let min_w = c.min_w + c.style.margin.left + c.style.margin.right;
                (min_sum, min_max, shrink) =
                    (min_sum + min_w, min_max.max(min_w), shrink || c.shrink);
                child = c.next;
            }
            let gaps = node.style.main_gap() * count.saturating_sub(1) as f32;
            let (inner, min_inner) = match count {
                0 => (
                    content,
                    if node.shrink {
                        node.min_content
                    } else {
                        content
                    },
                ),
                // A clipping container scrolls and ignores content size, except up to a max size.
                _ if (along || node.both_axes)
                    && node.style.clip
                    && limits(&node.style, axis).1.is_infinite() =>
                {
                    (0.0, 0.0)
                }
                // Wrapping: as wide as the widest child, as high as all lines.
                _ if wraps && axis == Axis::X && node.style.columns > 0 => {
                    // Fixed columns: each as wide as the widest cell.
                    let n = node.style.columns as f32;
                    (max * n + node.style.main_gap() * (n - 1.0), min_max)
                }
                _ if wraps && axis == Axis::X && node.style.column_min > 0.0 => {
                    let n = count as f32;
                    (node.style.column_min * n + gaps, min_max)
                }
                _ if wraps && axis == Axis::X => (sum + gaps, min_max),
                _ if wraps => (lines + line_max, 0.0),
                _ if along => (sum + gaps, min_sum + gaps),
                _ => (max.max(above + below), min_max),
            };
            let inner = match (axis, node.pairs) {
                (Axis::X, PairLayout::List { stacked: false }) => {
                    let widths = self.pair_widths(i);
                    widths.label + widths.gap + widths.value
                }
                _ => inner,
            };
            let (min_inner, shrink) = match node.yields {
                true => (0.0, true),
                false => (min_inner, shrink),
            };
            let child_scale = self.child_transform_of(i).map_or(1.0, |t| t.scale);
            let (inner, min_inner) = (inner * child_scale, min_inner * child_scale);
            // Aspect ratio sets the content-sized side from the other.
            let ratio = node.style.aspect_ratio.filter(|r| *r > 0.0 && sizing == Sizing::Fit);
            let fixed = match (sizing, ratio, axis) {
                (Sizing::Fixed(v), ..) => Some(v),
                (_, Some(ratio), Axis::Y) => Some(node.rect.w / ratio),
                (_, Some(ratio), Axis::X) => match node.style.height {
                    Sizing::Fixed(h) => Some(h * ratio),
                    _ => None,
                },
                _ => None,
            };
            let node = &mut self.nodes[i];
            let size = clamp(&node.style, axis, fixed.unwrap_or(inner + pad));
            set(&mut node.rect, axis, size);
            if axis == Axis::X {
                node.min_w = clamp(&node.style, axis, fixed.unwrap_or(min_inner + pad));
                node.shrink = fixed.is_none()
                    && (shrink || (count == 0 && node.shrink) || (wraps && count > 0));
            }
        }
    }

    /// Top-down: percent children take a fraction, growing children share the rest by weight.
    fn grow(&mut self, axis: Axis) {
        for i in 0..self.nodes.len() {
            let node = &self.nodes[i];
            if node.first == NONE {
                continue;
            }
            let pad = match axis {
                Axis::X => node.style.padding.left + node.style.padding.right,
                Axis::Y => node.style.padding.top + node.style.padding.bottom,
            };
            let child_scale = self.child_transform_of(i).map_or(1.0, |t| t.scale);
            let transformed = node.child_transform != NONE;
            let inner = (get(node.rect, axis) - pad).max(0.0) / child_scale;
            if axis == Axis::X {
                match node.pairs {
                    PairLayout::List { stacked } => {
                        self.size_pairs(i, inner, stacked);
                        continue;
                    }
                    PairLayout::Row => continue, // The list has sized both slots.
                    PairLayout::None => {}
                }
            }
            let along = main_axis(node.style.direction) == Some(axis);
            let gap = node.style.main_gap();
            let wraps = node.wraps();
            // Own alignment wins. In a stack, `main` is horizontal and `cross` vertical.
            let stacked = node.style.direction == Direction::Stack;
            let (main, cross) = (node.style.main, node.style.cross);
            let aligned = move |c: &Style| match (stacked, axis) {
                (true, Axis::X) => c.justify_self.unwrap_or(main),
                _ => c.align_self.unwrap_or(cross),
            };

            // Size the unweighted children and total their lengths and weights.
            let (mut fixed, mut weight, mut count) = (0.0f32, 0.0f32, 0u32);
            let window = get(self.nodes[0].rect, axis);
            let length = if transformed {
                inner
            } else {
                get(node.rect, axis)
            };
            let mut child = node.first;
            while child != NONE {
                let c = &mut self.nodes[child as usize];
                if c.pin.is_some() {
                    child = c.next;
                    continue;
                }
                if c.style.absolute {
                    let size = absolute_size(c, axis, length);
                    set(&mut c.rect, axis, clamp(&c.style, axis, size));
                    child = c.next;
                    continue;
                }
                if let Some(place) = c.float {
                    // Floats fit content up to the window width; filling ones take the window.
                    let size = match place {
                        Place::Fill => window,
                        _ if axis == Axis::X && c.shrink => {
                            get(c.rect, axis).min(window - 2.0 * FLOAT_GAP).max(c.min_w)
                        }
                        _ => get(c.rect, axis),
                    };
                    set(&mut c.rect, axis, clamp(&c.style, axis, size));
                    child = c.next;
                    continue;
                }
                let sizing = match axis {
                    Axis::X => c.style.width,
                    Axis::Y => c.style.height,
                };
                c.frozen = false;
                let shrinks = axis == Axis::X && c.shrink;
                // Margins take from the room across, and from the space shared along.
                let (before, after) = margins(&c.style, axis);
                let room = inner - before - after;
                match sizing {
                    Sizing::Percent(p) => set(&mut c.rect, axis, clamp(&c.style, axis, inner * p)),
                    Sizing::Grow(_) if !along && !wraps => {
                        set(&mut c.rect, axis, clamp(&c.style, axis, room));
                    }
                    Sizing::Fit if !along && !wraps && aligned(&c.style) == Align::Stretch => {
                        set(&mut c.rect, axis, clamp(&c.style, axis, room));
                    }
                    Sizing::Grow(w) if along && w > 0.0 => weight += w,
                    // Shrinkable content stays within the parent, so text wraps.
                    Sizing::Fit if !along && shrinks => {
                        let w = get(c.rect, axis).min(room).max(c.min_w);
                        set(&mut c.rect, axis, w);
                    }
                    _ => {}
                }
                fixed += before + after;
                if !matches!(sizing, Sizing::Grow(w) if along && w > 0.0) {
                    fixed += get(c.rect, axis);
                }
                count += 1;
                child = c.next;
            }
            if wraps {
                match axis {
                    Axis::X => self.break_lines(i, inner),
                    Axis::Y => self.stretch_lines(i, inner),
                }
                continue;
            }
            if !along {
                continue;
            }
            let gaps = gap * count.saturating_sub(1) as f32;
            if weight > 0.0 {
                self.share(i, axis, inner - fixed - gaps, weight);
            }
            // Horizontal scrollers let content overflow.
            if axis == Axis::X && !self.nodes[i].style.clip {
                self.shrink_overflow(i, inner - gaps);
            }
        }
    }

    fn pair_widths(&self, list: usize) -> PairWidths {
        let mut widths = PairWidths::default();
        for row in self.in_flow(list as u32) {
            let label = &self.nodes[row.first as usize];
            let value = &self.nodes[label.next as usize];
            widths.label = widths.label.max(label.rect.w);
            widths.value = widths.value.max(value.rect.w);
            widths.label_min = widths.label_min.max(label.min_w);
            widths.value_min = widths.value_min.max(value.min_w);
            widths.gap = widths.gap.max(row.style.gaps().0);
        }
        widths
    }

    /// Uses one label width for the whole list, giving the value its minimum before stacking.
    fn size_pairs(&mut self, list: usize, inner: f32, stacked: bool) {
        let columns = if stacked {
            None
        } else {
            let widths = self.pair_widths(list);
            let available = inner - widths.gap;
            let label = widths.label.min(available * 0.5).min(available - widths.value_min);
            (label >= widths.label_min).then_some((label, available - label))
        };
        let (direction, align) = if columns.is_some() {
            (Direction::Row, Align::Baseline)
        } else {
            (Direction::Column, Align::Start)
        };
        let mut row = self.nodes[list].first;
        while row != NONE {
            let item = &mut self.nodes[row as usize];
            item.rect.w = inner;
            (item.style.direction, item.style.cross) = (direction, align);
            let label = item.first as usize;
            row = item.next;
            let value = self.nodes[label].next as usize;
            let (label_w, value_w) =
                columns.unwrap_or_else(|| (self.nodes[label].rect.w.min(inner), inner));
            self.nodes[label].rect.w = label_w;
            self.nodes[value].rect.w = value_w;
        }
    }

    /// Distributes `avail` by weight among node `i`'s growing children.
    ///
    /// Minimum wins over maximum. A round freezes only the children below
    /// minimum if the total violation is positive, else only those above maximum. Freezing both
    /// at once would lose the space freed by the latter.
    fn share(&mut self, i: usize, axis: Axis, mut avail: f32, mut weight: f32) {
        let floor = |c: &Node| {
            if axis == Axis::X && c.shrink {
                c.min_w
            } else {
                get(c.rect, axis)
            }
        };
        let bounded = |c: &Node, target: f32| target.min(limits(&c.style, axis).1).max(floor(c));
        while weight > 0.0 {
            let share = avail / weight;
            let mut excess = 0.0f32;
            let mut child = self.nodes[i].first;
            while child != NONE {
                let c = &self.nodes[child as usize];
                if let Some(w) = grower(c, axis) {
                    excess += bounded(c, share * w) - share * w;
                }
                child = c.next;
            }
            // Space that is not a number can never be shared out: without this, forever.
            if excess == 0.0 || !excess.is_finite() {
                break;
            }
            let mut child = self.nodes[i].first;
            while child != NONE {
                let c = &mut self.nodes[child as usize];
                if let Some(w) = grower(c, axis) {
                    let size = bounded(c, share * w);
                    let violation = size - share * w;
                    if (excess > 0.0 && violation > 0.0) || (excess < 0.0 && violation < 0.0) {
                        c.frozen = true;
                        set(&mut c.rect, axis, size);
                        (avail, weight) = (avail - size, weight - w);
                    }
                }
                child = c.next;
            }
        }
        if weight <= 0.0 {
            return;
        }
        let share = avail.max(0.0) / weight;
        let mut child = self.nodes[i].first;
        while child != NONE {
            let c = &mut self.nodes[child as usize];
            if let Some(w) = grower(c, axis) {
                set(&mut c.rect, axis, clamp(&c.style, axis, share * w));
            }
            child = c.next;
        }
    }

    /// Narrows shrinkable content-width children to fit `avail`, down to their minimum.
    ///
    /// Lower [`Style::layout_priority`] goes first; within a level, in proportion to slack.
    fn shrink_overflow(&mut self, i: usize, avail: f32) {
        let shrinkable = |c: &Node| c.shrink && c.style.width == Sizing::Fit && !c.detached();
        let mut used = 0.0f32;
        let mut child = self.nodes[i].first;
        while child != NONE {
            let c = &self.nodes[child as usize];
            if !c.detached() {
                used += outer(c, Axis::X);
            }
            child = c.next;
        }
        let mut over = used - avail;
        let mut done = f32::NEG_INFINITY;
        while over > 0.0 {
            let (mut level, mut slack) = (f32::INFINITY, 0.0f32);
            let mut child = self.nodes[i].first;
            while child != NONE {
                let c = &self.nodes[child as usize];
                let priority = c.style.layout_priority;
                if shrinkable(c) && priority > done {
                    let room = (c.rect.w - c.min_w).max(0.0);
                    if priority < level {
                        (level, slack) = (priority, room);
                    } else if priority == level {
                        slack += room;
                    }
                }
                child = c.next;
            }
            if level.is_infinite() {
                return;
            }
            done = level;
            if slack <= 0.0 {
                continue;
            }
            let k = (over / slack).min(1.0);
            let mut child = self.nodes[i].first;
            while child != NONE {
                let c = &mut self.nodes[child as usize];
                if shrinkable(c) && c.style.layout_priority == level {
                    c.rect.w -= (c.rect.w - c.min_w).max(0.0) * k;
                }
                child = c.next;
            }
            over -= slack * k;
        }
    }

    /// Breaks node `i`'s children into lines and sizes widths within `inner`.
    ///
    /// Grid columns are equal, fixed in number or as many as fit. Otherwise children keep width
    /// and growing ones share each line's free space.
    fn break_lines(&mut self, i: usize, inner: f32) {
        let style = self.nodes[i].style;
        let gap = style.gaps().0;
        if style.column_min > 0.0 || style.columns > 0 {
            let columns = match style.columns {
                0 => (((inner + gap) / (style.column_min + gap)).floor() as u32).max(1),
                fixed => fixed,
            };
            let avail = (inner - gap * (columns - 1) as f32).max(0.0);
            let col_weights = self.nodes[i].col_weights;
            let unit = avail / self.weight_sum(col_weights, 0..columns);
            // Wrap when the remaining columns are too few.
            let (mut child, mut column, mut line) = (self.nodes[i].first, 0, 0);
            while child != NONE {
                if !self.nodes[child as usize].detached() {
                    let span = self.nodes[child as usize].style.col_span.clamp(1, columns);
                    if column + span > columns {
                        (column, line) = (0, line + 1);
                    }
                    let spanned = unit * self.weight_sum(col_weights, column..column + span)
                        + gap * (span - 1) as f32;
                    let c = &mut self.nodes[child as usize];
                    let (left, right) = margins(&c.style, Axis::X);
                    (c.rect.w, c.line) = (clamp(&c.style, Axis::X, spanned - left - right), line);
                    column += span;
                }
                child = self.nodes[child as usize].next;
            }
            return;
        }
        let (mut start, mut used, mut weight, mut line) = (NONE, 0.0f32, 0.0f32, 0u32);
        let mut child = self.nodes[i].first;
        while child != NONE {
            let c = &mut self.nodes[child as usize];
            let next = c.next;
            if c.breaks {
                // The line so far is complete; where none has begun, there is nothing to end.
                self.share_line(start, child, inner - used, weight);
                (start, used, weight, line) = (NONE, 0.0, 0.0, line + 1);
                child = next;
                continue;
            }
            if c.detached() {
                child = next;
                continue;
            }
            let (left, right) = margins(&c.style, Axis::X);
            if c.shrink {
                c.rect.w = c.rect.w.min(inner - left - right).max(c.min_w);
            }
            let w = c.rect.w + left + right;
            if start != NONE && used + gap + w > inner + 0.5 {
                self.share_line(start, child, inner - used, weight);
                (start, used, weight, line) = (NONE, 0.0, 0.0, line + 1);
            }
            let c = &mut self.nodes[child as usize];
            c.line = line;
            if let Sizing::Grow(g) = c.style.width {
                weight += g;
            }
            used += if start == NONE { w } else { gap + w };
            if start == NONE {
                start = child;
            }
            child = next;
        }
        if start != NONE {
            self.share_line(start, NONE, inner - used, weight);
        }
    }

    /// Shares `free` among growing children in `start..end`.
    fn share_line(&mut self, start: u32, end: u32, free: f32, weight: f32) {
        if weight <= 0.0 || free <= 0.0 {
            return;
        }
        let mut child = start;
        while child != end && child != NONE {
            let c = &mut self.nodes[child as usize];
            if let Sizing::Grow(g) = c.style.width
                && !c.detached()
            {
                c.rect.w = clamp(&c.style, Axis::X, c.rect.w + free * g / weight);
            }
            child = c.next;
        }
    }

    /// Returns `(weights_range, height_per_unit)` when grid `i` distributes `inner` height across
    /// rows by [`Node::row_weights`], or `None` when rows stay content-sized.
    fn row_unit(&self, i: usize, inner: f32) -> Option<((u32, u32), f32)> {
        let node = &self.nodes[i];
        let weights = node.row_weights;
        if weights.1 == 0 || (node.style.column_min <= 0.0 && node.style.columns == 0) {
            return None;
        }
        let gap_y = node.style.gaps().1;
        let (mut line_count, mut natural) = (0u32, 0.0f32);
        let mut start = node.first;
        while start != NONE {
            let (end, _, height, count) = self.line_from(start);
            if count > 0 {
                if line_count > 0 {
                    natural += gap_y;
                }
                natural += height;
                line_count += 1;
            }
            start = end;
        }
        if line_count == 0 || (node.style.height == Sizing::Fit && inner <= natural + 0.5) {
            return None;
        }
        let avail = (inner - gap_y * (line_count - 1) as f32).max(0.0);
        Some((weights, avail / self.weight_sum(weights, 0..line_count)))
    }

    fn row_height(&self, unit: Option<((u32, u32), f32)>, row: u32, natural: f32) -> f32 {
        match unit {
            Some((weights, per_unit)) => natural.max(per_unit * self.grid_weight(weights, row)),
            None => natural,
        }
    }

    fn stretch_lines(&mut self, i: usize, inner: f32) {
        let cross = self.nodes[i].style.cross;
        let unit = self.row_unit(i, inner);
        let default_cross = if unit.is_some() && cross == Align::Start {
            Align::Stretch
        } else {
            cross
        };
        let mut row = 0u32;
        let mut start = self.nodes[i].first;
        while start != NONE {
            let (end, _, mut height, count) = self.line_from(start);
            if count > 0 {
                height = self.row_height(unit, row, height);
                row += 1;
            }
            let mut child = start;
            while child != end {
                let c = &mut self.nodes[child as usize];
                let stretched = match c.style.height {
                    Sizing::Grow(_) => true,
                    Sizing::Fit => c.style.align_self.unwrap_or(default_cross) == Align::Stretch,
                    _ => false,
                };
                if stretched && !c.detached() {
                    let (top, bottom) = margins(&c.style, Axis::Y);
                    c.rect.h = clamp(&c.style, Axis::Y, height - top - bottom);
                }
                child = c.next;
            }
            start = end;
        }
    }

    /// Measures the line starting at `start`.
    ///
    /// Returns the next line's first child (or [`NONE`]), width with gaps, height and child count.
    fn line_from(&self, start: u32) -> (u32, f32, f32, u32) {
        let (gap, _) = self.nodes[self.nodes[start as usize].parent as usize].style.gaps();
        let (mut width, mut height, mut line, mut count) = (0.0f32, 0.0f32, None, 0u32);
        let mut child = start;
        while child != NONE {
            let c = &self.nodes[child as usize];
            if !c.detached() {
                match line {
                    None => line = Some(c.line),
                    Some(l) if l != c.line => break,
                    Some(_) => width += gap,
                }
                (width, height) = (width + outer(c, Axis::X), height.max(outer(c, Axis::Y)));
                count += 1;
            }
            child = c.next;
        }
        (child, width, height, count)
    }

    /// Moves `child` to `at`, as if nothing scrolled, and by `shift` whole physical pixels.
    fn put(
        &mut self,
        child: u32,
        at: (f32, f32),
        shift: (i32, i32),
        scale: f32,
        transform: Transform,
    ) {
        self.drawn[child as usize] = (at, shift);
        let rect = &mut self.nodes[child as usize].rect;
        (rect.x, rect.y) = (at.0 + shift.0 as f32 / scale, at.1 + shift.1 as f32 / scale);
        if !self.transforms.is_empty() {
            self.transforms[child as usize] = transform;
        }
    }

    /// The rect of node `i` as if nothing scrolled, and the shift of its children.
    fn unscrolled(&self, i: usize) -> (Rect, (i32, i32)) {
        let ((x, y), shift) = self.drawn[i];
        let node = &self.nodes[i];
        (Rect::new(x, y, node.rect.w, node.rect.h), shift)
    }

    /// Coordinate frame for the children of node `i`: content rect, reference rect for absolute
    /// and pinned children, inherited scroll shift, local-to-window transform and physical scale.
    fn child_space(&self, i: usize, scale: f32) -> (Rect, Rect, (i32, i32), Transform, f32) {
        let parent_t = self.transform_of(i);
        let node = &self.nodes[i];
        let pad = node.style.padding;
        if let Some(local_t) = self.child_transform_of(i) {
            let inner_w = (node.rect.w - pad.left - pad.right).max(0.0) / local_t.scale;
            let inner_h = (node.rect.h - pad.top - pad.bottom).max(0.0) / local_t.scale;
            let ox = node.rect.x + pad.left + local_t.x;
            let oy = node.rect.y + pad.top + local_t.y;
            let child_t = Transform {
                scale: parent_t.scale * local_t.scale,
                x: parent_t.x + parent_t.scale * ox,
                y: parent_t.y + parent_t.scale * oy,
            };
            let local = Rect::new(0.0, 0.0, inner_w, inner_h);
            // The container's own box in the space of its children, which absolute and pinned
            // children are placed against: its size with the padding taken out of the local
            // origin, so that the box edges stay where an untransformed container puts them, and
            // `translate` moves them as it moves every other child.
            let boxed = Rect::new(
                -pad.left / local_t.scale,
                -pad.top / local_t.scale,
                node.rect.w / local_t.scale,
                node.rect.h / local_t.scale,
            );
            (local, boxed, (0, 0), child_t, scale * child_t.scale)
        } else {
            let (rect, shift) = self.unscrolled(i);
            let content = Rect::new(
                rect.x + pad.left,
                rect.y + pad.top,
                (rect.w - pad.left - pad.right).max(0.0),
                (rect.h - pad.top - pad.bottom).max(0.0),
            );
            (content, rect, shift, parent_t, scale * parent_t.scale)
        }
    }

    fn place_lines(&mut self, i: usize, scale: f32) {
        let style = self.nodes[i].style;
        let (content, rect, shift, child_t, child_scale) = self.child_space(i, scale);
        // Scrolled as the children of a row or column are; see `place`.
        let ((bx, by), scrolled) = self.scrolled(i, shift);
        let (bx, by) = (bx as f32 / child_scale, by as f32 / child_scale);
        let x0 = content.x - bx;
        let inner = content.w;
        let window = self.nodes[0].rect;
        let (gap_x, gap_y) = style.gaps();
        let top = content.y - by;
        let mut y = top;
        let mut widest = 0.0f32;
        let unit = self.row_unit(i, content.h);
        let mut row = 0u32;
        let mut start = self.nodes[i].first;
        while start != NONE {
            let (end, width, mut height, count) = self.line_from(start);
            if count > 0 {
                height = self.row_height(unit, row, height);
                row += 1;
            }
            let free = (inner - width).max(0.0);
            let extra = spread(style.main, free, count);
            let mut x = x0 + offset(style.main, free, count);
            let mut child = start;
            while child != end {
                let c = &self.nodes[child as usize];
                let next = c.next;
                if let Some(place) = c.float {
                    let at = float_origin(place, c.at_pointer, c.rect, c.style.offset, window);
                    self.put(child, at, (0, 0), scale, Transform::IDENTITY);
                    child = next;
                    continue;
                }
                let (at, moved) = if let Some(pin) = c.pin {
                    (pin.origin(rect, c.rect), shift)
                } else if c.style.absolute {
                    let (x, y) = absolute_origin(c, rect);
                    ((x - bx, y - by), scrolled)
                } else {
                    let align = c.style.align_self.unwrap_or(style.cross);
                    let (top, _) = margins(&c.style, Axis::Y);
                    let down = offset(align, (height - outer(c, Axis::Y)).max(0.0), 1) + top;
                    let (left, _) = margins(&c.style, Axis::X);
                    let (dx, dy) = c.style.offset;
                    let at = (x + left + dx, y + down + dy);
                    x += outer(c, Axis::X) + gap_x + extra;
                    (at, scrolled)
                };
                self.put(child, at, moved, child_scale, child_t);
                child = next;
            }
            widest = widest.max(width);
            y += height + gap_y;
            start = end;
        }
        self.nodes[i].extent = (widest, (y - gap_y - top).max(0.0));
    }

    /// How the children of node `i` are scrolled: where they would draw scrolled by whole blocks,
    /// in physical pixels, and the rest as their shift. Their coordinates stay as small and
    /// precise as unscrolled ones, and only crossing a block changes where they draw.
    fn scrolled(&self, i: usize, shift: (i32, i32)) -> ((i32, i32), (i32, i32)) {
        let (x, y) = self.nodes[i].scroll;
        let blocks = |px: i32| px - px.rem_euclid(SCROLL_BLOCK);
        let (bx, by) = (blocks(x), blocks(y));
        ((bx, by), (shift.0 - (x - bx), shift.1 - (y - by)))
    }

    fn place(&mut self, scale: f32) {
        self.drawn.clear();
        self.drawn.resize(self.nodes.len(), ((0.0, 0.0), (0, 0)));
        self.transforms.clear();
        if !self.child_transforms.is_empty() {
            self.transforms.resize(self.nodes.len(), Transform::IDENTITY);
        }
        if let Some(root) = self.nodes.first() {
            self.drawn[0].0 = (root.rect.x, root.rect.y);
        }
        for i in 0..self.nodes.len() {
            let node = &self.nodes[i];
            if node.first == NONE {
                continue;
            }
            if node.wraps() {
                self.place_lines(i, scale);
                continue;
            }
            let style = node.style;
            let (content, rect, shift, child_t, child_scale) = self.child_space(i, scale);
            let (inner_x, inner_y, inner_w, inner_h) = (content.x, content.y, content.w, content.h);
            let Some(main) = main_axis(style.direction) else {
                let window = self.nodes[0].rect;
                let mut child = node.first;
                while child != NONE {
                    let c = &self.nodes[child as usize];
                    let next = c.next;
                    if let Some(place) = c.float {
                        let at = float_origin(place, c.at_pointer, c.rect, c.style.offset, window);
                        self.put(child, at, (0, 0), scale, Transform::IDENTITY);
                        child = next;
                        continue;
                    }
                    let (at, moved) = if let Some(pin) = c.pin {
                        (pin.origin(rect, c.rect), shift)
                    } else if c.style.absolute {
                        (absolute_origin(c, rect), shift)
                    } else {
                        // Margins keep a stacked child from the edges it is aligned to.
                        let across = c.style.justify_self.unwrap_or(style.main);
                        let down = c.style.align_self.unwrap_or(style.cross);
                        let (left, top) = (c.style.margin.left, c.style.margin.top);
                        let free_x = (inner_w - outer(c, Axis::X)).max(0.0);
                        let free_y = (inner_h - outer(c, Axis::Y)).max(0.0);
                        let (dx, dy) = c.style.offset;
                        let at = (
                            inner_x + left + offset(across, free_x, 1) + dx,
                            inner_y + top + offset(down, free_y, 1) + dy,
                        );
                        (at, shift)
                    };
                    self.put(child, at, moved, child_scale, child_t);
                    child = next;
                }
                continue;
            };
            let cross = if main == Axis::X { Axis::Y } else { Axis::X };
            let (main_start, main_len) = if main == Axis::X {
                (inner_x, inner_w)
            } else {
                (inner_y, inner_h)
            };
            let (cross_start, cross_len) = if main == Axis::X {
                (inner_y, inner_h)
            } else {
                (inner_x, inner_w)
            };

            let (mut used, mut widest, mut count) = (0.0f32, 0.0f32, 0u32);
            let mut child = node.first;
            while child != NONE {
                let c = &self.nodes[child as usize];
                if !c.detached() {
                    (used, count) = (used + outer(c, main), count + 1);
                    widest = widest.max(outer(c, cross));
                }
                child = c.next;
            }
            used += style.main_gap() * count.saturating_sub(1) as f32;
            let free = (main_len - used).max(0.0);
            let extra = spread(style.main, free, count);
            let ((bx, by), scrolled) = self.scrolled(i, shift);
            let (main_blocks, cross_blocks) = if main == Axis::X { (bx, by) } else { (by, bx) };
            let mut cursor =
                main_start + offset(style.main, free, count) - main_blocks as f32 / child_scale;
            let cross_start = cross_start - cross_blocks as f32 / child_scale;
            // Without children in its flow, it keeps the extent its own content gave it, as a
            // text input does.
            if count > 0 {
                self.nodes[i].extent = match main {
                    Axis::X => (used, widest),
                    Axis::Y => (widest, used),
                };
            }
            // Baseline row: align to the lowest baseline.
            let mut lowest = 0.0f32;
            if main == Axis::X {
                let mut child = self.nodes[i].first;
                while child != NONE {
                    let c = &self.nodes[child as usize];
                    let aligned = c.style.align_self.unwrap_or(style.cross) == Align::Baseline;
                    if aligned && !c.detached() {
                        lowest = lowest.max(self.baseline_of(child) + c.style.margin.top);
                    }
                    child = c.next;
                }
            }

            let window = self.nodes[0].rect;
            let mut child = self.nodes[i].first;
            while child != NONE {
                let c = &self.nodes[child as usize];
                let next = c.next;
                if let Some(place) = c.float {
                    let at = float_origin(place, c.at_pointer, c.rect, c.style.offset, window);
                    self.put(child, at, (0, 0), scale, Transform::IDENTITY);
                    child = next;
                    continue;
                }
                if let Some(pin) = c.pin {
                    self.put(child, pin.origin(rect, c.rect), shift, child_scale, child_t);
                    child = next;
                    continue;
                }
                if c.style.absolute {
                    // Placed in the box as unscrolled, and scrolled with the content.
                    let (x, y) = absolute_origin(c, rect);
                    let at = (x - bx as f32 / child_scale, y - by as f32 / child_scale);
                    self.put(child, at, scrolled, child_scale, child_t);
                    child = next;
                    continue;
                }
                let (before, after) = margins(&c.style, main);
                let (above, _) = margins(&c.style, cross);
                let size = get(c.rect, main);
                let align = c.style.align_self.unwrap_or(style.cross);
                let at = if align == Align::Baseline && main == Axis::X {
                    cross_start + lowest - self.baseline_of(child)
                } else {
                    let free = (cross_len - outer(c, cross)).max(0.0);
                    cross_start + above + offset(align, free, 1)
                };
                // Offset moves only the drawing, not the space taken.
                let (dx, dy) = self.nodes[child as usize].style.offset;
                let at = match main {
                    Axis::X => (cursor + before + dx, at + dy),
                    Axis::Y => (at + dx, cursor + before + dy),
                };
                self.put(child, at, scrolled, child_scale, child_t);
                cursor += before + size + after + style.main_gap() + extra;
                child = next;
            }
        }
    }
}

/// Float origin kept inside the window, then moved by `(dx, dy)`; only the size of `rect` is
/// used.
fn float_origin(
    place: Place,
    at_pointer: bool,
    rect: Rect,
    (dx, dy): (f32, f32),
    window: Rect,
) -> (f32, f32) {
    let (w, h) = (rect.w, rect.h);
    let (x, y) = match place {
        Place::Fill => return (window.x + dx, window.y + dy),
        Place::Edge(side) => {
            let (x, y) = match side {
                Side::Right => (window.x + window.w - w, window.y),
                Side::Bottom => (window.x, window.y + window.h - h),
                Side::Left | Side::Top => (window.x, window.y),
            };
            return (x + dx, y + dy);
        }
        Place::At(x, y) if at_pointer => {
            // A menu opens away from its point, up or left when down or right runs short, so the
            // pointer stays on the corner it was opened from.
            let flip = |v: f32, len: f32, start: f32, size: f32| {
                if v + len > start + size - FLOAT_GAP && v - len >= start + FLOAT_GAP {
                    v - len
                } else {
                    v
                }
            };
            (
                flip(x, w, window.x, window.w),
                flip(y, h, window.y, window.h),
            )
        }
        Place::At(x, y) => (x, y),
        Place::Center => (
            window.x + (window.w - w) / 2.0,
            window.y + (window.h - h) / 2.0,
        ),
        Place::Below(anchor) => beside(anchor, Side::Bottom, Align::Start, (w, h), window),
        Place::Anchored {
            anchor,
            side,
            align,
        } => beside(anchor, side, align, (w, h), window),
    };
    let clamp = |v: f32, len: f32, start: f32, size: f32| {
        v.min(start + size - FLOAT_GAP - len).max(start + FLOAT_GAP)
    };
    (
        clamp(x, w, window.x, window.w) + dx,
        clamp(y, h, window.y, window.h) + dy,
    )
}

/// The room a float on `place` may take before it is sized: the taller side of its anchor, or the
/// whole window where the place names no side.
pub(crate) fn float_room(place: Place, window: Rect) -> f32 {
    let (above, below) = match place {
        Place::Below(anchor)
        | Place::Anchored {
            anchor,
            side: Side::Top | Side::Bottom,
            ..
        } => (anchor.y - window.y, window.bottom() - anchor.bottom()),
        _ => return window.h,
    };
    above.max(below)
}

/// Origin of a float `(w, h)` on `side` of `anchor`, or on the opposite side when only that one
/// has room in `window`.
fn beside(anchor: Rect, side: Side, align: Align, (w, h): (f32, f32), window: Rect) -> (f32, f32) {
    // Along the side: from the anchor's start `from`, `len` long, for a float `size` long.
    let along = |from: f32, len: f32, size: f32| match align {
        Align::Center => from + (len - size) / 2.0,
        Align::End => from + len - size,
        _ => from,
    };
    // Across it: `before` the anchor's start if asked and there is room, or after its end.
    let across = |start: f32, end: f32, size: f32, (low, high): (f32, f32), before: bool| {
        let (room_ahead, room_behind) = (start - low, high - end);
        let needed = size + 2.0 * FLOAT_GAP;
        let ahead = match (room_ahead >= needed, room_behind >= needed) {
            (true, true) => before,
            (true, false) => true,
            (false, true) => false,
            // Neither side holds it: the roomier one, which the clamp then presses inside.
            (false, false) => room_ahead > room_behind,
        };
        match ahead {
            true => start - FLOAT_GAP - size,
            false => end + FLOAT_GAP,
        }
    };
    match side {
        Side::Top | Side::Bottom => {
            let rows = (window.y, window.bottom());
            let y = across(anchor.y, anchor.bottom(), h, rows, side == Side::Top);
            (along(anchor.x, anchor.w, w), y)
        }
        Side::Left | Side::Right => {
            let columns = (window.x, window.right());
            let x = across(anchor.x, anchor.right(), w, columns, side == Side::Left);
            (x, along(anchor.y, anchor.h, h))
        }
    }
}

fn limits(style: &Style, axis: Axis) -> (f32, f32) {
    match axis {
        Axis::X => (style.min_width, style.max_width),
        Axis::Y => (style.min_height, style.max_height),
    }
}

/// The minimum wins. A size that is not a number, as from a division by zero, counts as none.
fn clamp(style: &Style, axis: Axis, v: f32) -> f32 {
    let (lo, hi) = limits(style, axis);
    let v = if v.is_finite() { v } else { 0.0 };
    v.min(hi).max(lo)
}

fn grower(node: &Node, axis: Axis) -> Option<f32> {
    match sizing_of(node, axis) {
        Sizing::Grow(w) if w > 0.0 && !node.frozen && !node.detached() => Some(w),
        _ => None,
    }
}

fn sizing_of(node: &Node, axis: Axis) -> Sizing {
    match axis {
        Axis::X => node.style.width,
        Axis::Y => node.style.height,
    }
}

/// `None` for a stack, where both axes behave as cross axes.
fn main_axis(direction: Direction) -> Option<Axis> {
    match direction {
        Direction::Row => Some(Axis::X),
        Direction::Column => Some(Axis::Y),
        Direction::Stack => None,
    }
}

/// Start offset for `free` space among `count` children.
fn offset(align: Align, free: f32, count: u32) -> f32 {
    match align {
        Align::Start | Align::Between | Align::Stretch | Align::Baseline => 0.0,
        Align::Center => free / 2.0,
        Align::End => free,
        // Half on each side of each child.
        Align::Around => free / (2 * count.max(1)) as f32,
        Align::Evenly => free / (count + 1) as f32,
    }
}

/// Extra distance between children when spreading `free`.
fn spread(align: Align, free: f32, count: u32) -> f32 {
    match align {
        Align::Between if count > 1 => free / (count - 1) as f32,
        Align::Around if count > 0 => free / count as f32,
        Align::Evenly => free / (count + 1) as f32,
        _ => 0.0,
    }
}

fn get(rect: Rect, axis: Axis) -> f32 {
    match axis {
        Axis::X => rect.w,
        Axis::Y => rect.h,
    }
}

fn set(rect: &mut Rect, axis: Axis, value: f32) {
    match axis {
        Axis::X => rect.w = value,
        Axis::Y => rect.h = value,
    }
}

/// The margins of `style` before and after along `axis`.
fn margins(style: &Style, axis: Axis) -> (f32, f32) {
    let m = style.margin;
    match axis {
        Axis::X => (m.left, m.right),
        Axis::Y => (m.top, m.bottom),
    }
}

/// The space a node takes in its parent along `axis`: its size and its margins.
fn outer(node: &Node, axis: Axis) -> f32 {
    let (before, after) = margins(&node.style, axis);
    get(node.rect, axis) + before + after
}

/// The size of an absolute node along `axis` in its parent's box of length `len`.
fn absolute_size(node: &Node, axis: Axis, len: f32) -> f32 {
    let (before, after) = margins(&node.style, axis);
    let (near, far) = insets(&node.style, axis);
    let between = len - before - after - near.unwrap_or(0.0) - far.unwrap_or(0.0);
    let size = get(node.rect, axis);
    match sizing_of(node, axis) {
        Sizing::Percent(p) => len * p,
        Sizing::Grow(_) => between,
        Sizing::Fit if near.is_some() && far.is_some() => between,
        Sizing::Fit if axis == Axis::X && node.shrink => size.min(between).max(node.min_w),
        Sizing::Fit | Sizing::Fixed(_) => size,
    }
}

/// Where an absolute node starts along `axis` in its parent's box from `start` of length `len`:
/// from the side it is set against, else aligned, then moved by its offset.
fn absolute_start(node: &Node, axis: Axis, start: f32, len: f32) -> f32 {
    let (before, after) = margins(&node.style, axis);
    let (near, far) = insets(&node.style, axis);
    let (align, shift) = match axis {
        Axis::X => (node.style.justify_self, node.style.offset.0),
        Axis::Y => (node.style.align_self, node.style.offset.1),
    };
    let size = get(node.rect, axis);
    let at = match (near, far) {
        (Some(near), _) => start + near + before,
        (None, Some(far)) => start + len - far - after - size,
        (None, None) => {
            let free = (len - size - before - after).max(0.0);
            start + before + offset(align.unwrap_or(Align::Start), free, 1)
        }
    };
    at + shift
}

/// Where an absolute node goes in its parent's box `parent`.
fn absolute_origin(node: &Node, parent: Rect) -> (f32, f32) {
    (
        absolute_start(node, Axis::X, parent.x, parent.w),
        absolute_start(node, Axis::Y, parent.y, parent.h),
    )
}

/// The distances of an absolute `style` from its parent's edges before and after along `axis`.
fn insets(style: &Style, axis: Axis) -> (Option<f32>, Option<f32>) {
    let i = style.inset;
    match axis {
        Axis::X => (i.left, i.right),
        Axis::Y => (i.top, i.bottom),
    }
}

#[cfg(test)]
mod tests;
