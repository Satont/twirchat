//! Render hints and partial redraw: finds changed areas by comparing node paint between frames.

use std::hash::{Hash, Hasher};
use std::ops::Range;

use cpui_render::{Color, Font, GradientShape, Rect, Renderer};

use super::text::union;
use super::{Context, exact_scale};
use crate::element::{Cmd, Content};
use crate::id::{FxHasher, Id};
use crate::layout::NONE;
use crate::paint::{boxed, pixels, round_half_up};

/// Maximum number of base rects.
const BASE_LIMIT: usize = 256;
/// Maximum number of individual non-base rects tracked before collapsing into a union bound. The
/// list holds as many from the start, so that frames do not allocate as their number varies.
pub(super) const NON_BASE_LIMIT: usize = 512;

/// About how many times more a shadow costs to draw than to copy, per pixel. On the reference
/// machine, the shadows of a 6K feed of cards draw in 6.8 ms, and its pixels copy in 0.76 ms.
const SHADOW_COST: f32 = 8.0;

/// What a node paints in a frame, compared with the next frame to find what changed.
#[derive(Clone, Copy)]
pub(super) struct Paint {
    /// Where it paints.
    ink: Rect,
    /// Where it draws; see [`crate::layout::Tree::drawn`].
    drawn: ((f32, f32), (i32, i32)),
    /// Hash of what it paints, wherever it is.
    look: u64,
    /// Hash of what it paints and where.
    hash: u64,
    parent: u32,
    /// Pinned to its parent, as a scrollbar is, so it does not move with scrolled content.
    pinned: bool,
    /// For `Content::Input`: full hash excluding `caret: bool`, paired with the caret's narrow
    /// window-space rect. When only `caret` flips between frames, we damage just that strip.
    caret_only: Option<(u64, Rect)>,
}

/// A scroll area as drawn, to find whether only its content moved since the last frame.
#[derive(Clone, Copy)]
pub(super) struct Scrolled {
    id: Id,
    /// Its node and the end of its subtree.
    nodes: (u32, u32),
    rect: Rect,
    clip: Rect,
    /// Across and down, in whole physical pixels.
    offset: (i32, i32),
    /// The look of its own node.
    look: u64,
}

/// A scroll area whose content moved by whole physical pixels since the last frame.
struct Moved {
    /// Its subtree now and in the last frame.
    now: Range<usize>,
    before: Range<usize>,
    clip: Rect,
    /// In logical pixels, and in physical ones to compare positions.
    by: (f32, f32),
    by_px: (i32, i32),
}

impl Context {
    /// Declares areas needing no background fill: large opaque canvases and base rects.
    pub(super) fn declare_hints(&mut self, renderer: &mut Renderer) {
        let n = self.tree.nodes.len();
        self.base.clear();
        self.based.clear();
        self.chain.clear();
        self.non_base.clear();
        let mut non_base_overflow: Option<Rect> = None;
        let mut base_area = 0.0;
        let (w, h) = renderer.logical_size();
        let window = Rect::new(0.0, 0.0, w, h);
        let scale = self.scale;
        for i in 0..n {
            let node = &self.tree.nodes[i];
            // Overlays draw on higher layers; invisible subtrees draw nothing.
            if self.layers[i] != 0 || self.opacities[i] <= 0.0 {
                self.chain.push(false);
                self.based.push(false);
                continue;
            }
            let style = &node.style;
            let has_content = !matches!(self.elements[i], Content::Box | Content::Rule);
            let empty = style.background.is_none_or(|c| c.a <= 0.0)
                && style.gradient.is_none()
                && style.border.is_none()
                && !style.has_outset()
                && self.opacities[i] >= 1.0;
            let plain = style.background.is_some_and(|c| c.a >= 1.0)
                && style.gradient.is_none()
                && style.radius.max() == 0.0
                && style.border.is_none()
                && !style.has_outset()
                && self.opacities[i] >= 1.0;
            let parent_ok = node.parent == NONE || self.chain[node.parent as usize];
            let drawn = |r: Rect| match self.elements[i] {
                Content::Rule => crate::paint::rule(r, scale),
                _ => r,
            };
            // Only the visible part in scroll areas, and where scrolled content draws.
            let rect = match self.tree.drawn[i] {
                (_, (0, 0)) => drawn(node.rect).intersect(self.clips[i]),
                ((x, y), (dx, dy)) => {
                    let unscrolled = Rect::new(x, y, node.rect.w, node.rect.h);
                    let (x0, y0, x1, y1) = pixels(drawn(unscrolled), scale);
                    let c = self.clips_px[i];
                    let (x0, y0) = ((x0 + dx).max(c.0), (y0 + dy).max(c.1));
                    let (x1, y1) = ((x1 + dx).min(c.2), (y1 + dy).min(c.3));
                    let size = ((x1 - x0) as f32 / scale, (y1 - y0) as f32 / scale);
                    Rect::new(x0 as f32 / scale, y0 as f32 / scale, size.0, size.1)
                }
            }
            .intersect(window);
            let visible_rect = visible(rect);
            // A base rect is drawn before everything: over what is drawn before it, it would end up
            // under it instead.
            let over = |r: Rect| visible(r.intersect(rect));
            // Asked last: it looks through what is drawn before, and few nodes get this far.
            let blocked = || {
                visible_rect
                    && (non_base_overflow.is_some_and(over)
                        || self.non_base.iter().any(|&r| over(r)))
            };
            let t = self.tree.transform_of(i);
            let transformed = !t.is_identity();
            let take = parent_ok && plain && !transformed && i != 0 && !blocked();
            let rounded_clip = style.clip && style.radius.max() > 0.0;
            let has_child_transform = node.child_transform != NONE;
            self.chain.push(
                parent_ok
                    && !has_content
                    && !rounded_clip
                    && !has_child_transform
                    && !transformed
                    && (empty || take),
            );
            self.based.push(take);
            if take
                && visible_rect
                && let Some(color) = style.background
            {
                self.base.push((rect, color));
                base_area += rect.w * rect.h;
            }
            if has_content || (!take && !empty) {
                let ink = self.reach(i, self.text_pad(i)).intersect(window);
                if visible(ink) {
                    if self.non_base.last().is_some_and(|&prev| contains(prev, ink)) {
                        // Already covered by the previous non-base container.
                    } else if self.non_base.len() < NON_BASE_LIMIT {
                        self.non_base.push(ink);
                    } else {
                        non_base_overflow = Some(match non_base_overflow {
                            Some(u) => union(u, ink),
                            None => ink,
                        });
                    }
                }
            }
        }
        // Too many base rects cost more than drawing them one by one.
        if self.base.len() > BASE_LIMIT {
            self.base.clear();
            self.based.iter_mut().for_each(|b| *b = false);
            base_area = 0.0;
        }

        // Faded, transformed or rounded-clipped content cannot skip the background fill safely.
        let cover = (self.opaque.iter().map(|&i| i as usize))
            .filter(|&i| {
                self.opacities[i] >= 1.0
                    && self.tree.transform_of(i).is_identity()
                    && !self.under_rounded_clip(i)
            })
            .map(|i| self.tree.nodes[i].rect.intersect(self.clips[i]).intersect(window))
            .max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)));
        match cover {
            Some(rect) if rect.w * rect.h > base_area => {
                self.base.clear();
                self.based.iter_mut().for_each(|b| *b = false);
                renderer.cover_next_frame(rect);
            }
            _ => renderer.base_next_frame(&self.base),
        }
    }

    /// Declares old and new paint rects of changed nodes and returns the declared area. A theme or
    /// window size change redraws everything, as does a renderer that draws the frame whole.
    pub(super) fn declare_damage(&mut self, renderer: &mut Renderer) -> f32 {
        self.paints.clear();
        for i in 0..self.tree.nodes.len() {
            let paint = self.paint(i);
            self.paints.push(paint);
        }
        self.scrolled.clear();
        for &(id, node, _) in &self.scrollers {
            // An area scrolling both ways once, with both offsets.
            if self.scrolled.last().is_some_and(|s| s.nodes.0 == node) {
                continue;
            }
            let n = &self.tree.nodes[node as usize];
            self.scrolled.push(Scrolled {
                id,
                nodes: (node, n.end),
                rect: n.rect,
                clip: self.clips[node as usize],
                offset: n.scroll,
                look: self.paints[node as usize].look,
            });
        }
        let (w, h) = renderer.logical_size();
        // The focus inspector draws over the frame wherever it likes: redraw all of it while it is
        // on, and once more when it is turned off, so that the outline leaves nothing behind.
        let inspected = self.inspect || self.inspected;
        if renderer.is_invalidated()
            || self.painted_with != Some((self.theme, (w, h), self.scale))
            || inspected
        {
            if inspected {
                renderer.damage_next_frame(Rect::new(0.0, 0.0, w, h));
            }
            return w * h;
        }
        if let Some(moved) = self.moved_area(renderer) {
            return self.declare_moved(renderer, &moved);
        }

        let mut area = 0.0;
        let n = self.paints.len().max(self.painted.len());
        for i in 0..n {
            let (now, before) = (self.paints.get(i), self.painted.get(i));
            if let (Some(a), Some(b)) = (now, before) {
                if a.hash == b.hash {
                    continue;
                }
                // Caret-only blink in an otherwise unchanged text input: damage just the narrow
                // caret strip rather than the entire input box.
                if let (Some((ha, rect_a)), Some((hb, rect_b))) = (a.caret_only, b.caret_only)
                    && ha == hb
                {
                    let rect = if rect_a == rect_b {
                        rect_a
                    } else {
                        union(rect_a, rect_b)
                    };
                    if rect.w > 0.0 && rect.h > 0.0 {
                        renderer.damage_next_frame(rect);
                        area += rect.w * rect.h;
                    }
                    continue;
                }
            }
            // Count an unmoved rect once.
            let moved = before.filter(|b| now.is_none_or(|a| a.ink != b.ink));
            for entry in now.into_iter().chain(moved) {
                let rect = entry.ink;
                if rect.w > 0.0 && rect.h > 0.0 {
                    renderer.damage_next_frame(rect);
                    area += rect.w * rect.h;
                }
            }
        }
        if area == 0.0 {
            // Nothing changed: declare an empty area so only buffer rotation misses are redrawn.
            renderer.damage_next_frame(Rect::new(0.0, 0.0, 0.0, 0.0));
        }
        area
    }

    /// The one scroll area whose content alone moved since the last frame, by whole physical
    /// pixels, if copying its pixels is right and pays: nothing is drawn over it, nothing but
    /// plain backgrounds behind it, and shadows cover enough of it to cost more to draw again than
    /// to copy. Other content draws faster than its pixels are copied.
    fn moved_area(&self, renderer: &Renderer) -> Option<Moved> {
        if self.top_layer > 0 || renderer.wallpaper().is_some() {
            return None;
        }
        let mut scrolled = self.scrolled.iter().filter_map(|now| {
            let before = self.scrolled_before.iter().find(|before| before.id == now.id)?;
            (now.offset != before.offset).then_some((now, before))
        });
        let (now, before) = scrolled.next()?;
        let same = |s: &Scrolled| (s.rect, s.clip, s.look);
        if scrolled.next().is_some() || same(now) != same(before) {
            return None;
        }
        let (start, end) = (now.nodes.0 as usize, now.nodes.1 as usize);
        let style = &self.tree.nodes[start].style;
        // Its own background and edges stay in place.
        let plain = matches!(self.elements[start], Content::Box)
            && style.gradient.is_none()
            && style.radius.max() == 0.0
            && style.border.is_none()
            && !style.has_outset()
            && self.opacities[start] >= 1.0;
        let (w, h) = renderer.logical_size();
        let clip = now.clip.intersect(Rect::new(0.0, 0.0, w, h));
        let by_px = (
            before.offset.0 - now.offset.0,
            before.offset.1 - now.offset.1,
        );
        if !plain || !visible(clip) || by_px == (0, 0) || self.under_rounded_clip(start) {
            return None;
        }
        if !self.tree.transforms.is_empty()
            && (start..end).any(|i| {
                !self.tree.transform_of(i).is_identity()
                    || self.tree.nodes[i].child_transform != NONE
            })
        {
            return None;
        }
        // A custom area is not moved by whole pixels, so it moves exactly only at exact scales.
        let custom = |i: usize| matches!(self.elements[i], Content::Custom { .. });
        if !exact_scale(self.scale) && (start + 1..end).any(custom) {
            return None;
        }
        let covers = |i: usize| visible(self.reach(i, self.text_pad(i)).intersect(clip));
        if (end..self.tree.nodes.len()).any(covers) {
            return None;
        }
        if !style.background.is_some_and(|c| c.a >= 1.0) {
            let behind = |k: usize| {
                let node = &self.tree.nodes[k];
                let r = node.rect;
                let around = r.x <= clip.x
                    && r.y <= clip.y
                    && r.right() >= clip.right()
                    && r.bottom() >= clip.bottom();
                around
                    && matches!(self.elements[k], Content::Box)
                    && node.style.gradient.is_none()
                    && node.style.radius.max() == 0.0
                    && node.style.border.is_none()
                    && !node.style.has_outset()
            };
            if (0..start).any(|k| covers(k) && !behind(k)) {
                return None;
            }
        }
        let area = |r: Rect| r.w * r.h;
        let shadowed: f32 = (start + 1..end)
            .filter_map(|i| {
                self.shadow_ink(i).map(|r| area(r.intersect(self.clips[i]).intersect(clip)))
            })
            .sum();
        if shadowed * SHADOW_COST < area(clip) {
            return None;
        }
        let by = (by_px.0 as f32 / self.scale, by_px.1 as f32 / self.scale);
        let before = before.nodes.0 as usize..before.nodes.1 as usize;
        Some(Moved {
            now: start..end,
            before,
            clip,
            by,
            by_px,
        })
    }

    /// Declares the move of `moved` and what changed around it and within it, and returns the
    /// declared area.
    fn declare_moved(&self, renderer: &mut Renderer, moved: &Moved) -> f32 {
        let Moved {
            now,
            before,
            clip,
            by,
            by_px,
        } = moved;
        renderer.scroll_next_frame(*clip, by.0, by.1);
        // What comes into view.
        let mut area = by.0.abs() * clip.h + by.1.abs() * clip.w;
        let mut add = |rect: Rect| {
            if visible(rect) {
                renderer.damage_next_frame(rect);
                area += rect.w * rect.h;
            }
        };

        // Outside the area, nodes pair up by index, from the start and from the end.
        let mut outside = |a: Option<&Paint>, b: Option<&Paint>| match (a, b) {
            (Some(a), Some(b)) if a.hash == b.hash => {}
            (a, b) => a.into_iter().chain(b).for_each(|p| add(p.ink)),
        };
        for i in 0..now.start.max(before.start) {
            let a = (i < now.start).then(|| &self.paints[i]);
            outside(a, (i < before.start).then(|| &self.painted[i]));
        }
        let tails = (self.paints.len() - now.end, self.painted.len() - before.end);
        for k in 0..tails.0.max(tails.1) {
            let a = (k < tails.0).then(|| &self.paints[now.end + k]);
            outside(a, (k < tails.1).then(|| &self.painted[before.end + k]));
        }

        // Inside, a virtual list or a tree may add and drop rows at the ends, which shifts the
        // indices of all others: find the shift from a few nodes in view.
        let inner = (now.start + 1..now.end, before.start + 1..before.end);
        let pinned = |p: &Paint, area: usize| p.pinned && p.parent as usize == area;
        // Rows coming and going above a node move where it lays out by rounding error: it
        // still draws the same pixels if its edges and middle round to the same ones.
        let scale = self.scale;
        let placed = |p: &Paint, (w, h): (f32, f32)| {
            let ((x, y), _) = p.drawn;
            let middle = round_half_up((y + h / 2.0) * scale) as i32;
            (pixels(Rect::new(x, y, w, h), scale), middle)
        };
        let moved_along = |i: usize, j: usize| {
            let (a, b) = (&self.paints[i], &self.painted[j]);
            let size = (self.tree.nodes[i].rect.w, self.tree.nodes[i].rect.h);
            !pinned(a, now.start)
                && !pinned(b, before.start)
                && a.look == b.look
                && (b.drawn.1.0 + by_px.0, b.drawn.1.1 + by_px.1) == a.drawn.1
                && placed(a, size) == placed(b, size)
        };
        let pair =
            |i: usize, shift: isize| i.checked_add_signed(shift).filter(|j| inner.1.contains(j));
        let probes = [1, 2, 3].into_iter().filter_map(|quarter| {
            let from = inner.0.start + inner.0.len() * quarter / 4;
            (from..inner.0.end).find(|&i| {
                let p = &self.paints[i];
                visible(p.ink) && !pinned(p, now.start)
            })
        });
        let same = before.start as isize - now.start as isize;
        let shift = if probes.clone().any(|i| pair(i, same).is_some_and(|j| moved_along(i, j))) {
            same
        } else {
            probes
                .clone()
                .find_map(|i| {
                    let j = inner.1.clone().find(|&j| moved_along(i, j))?;
                    Some(j as isize - i as isize)
                })
                .unwrap_or(same)
        };
        let moved_ink = |p: &Paint| {
            let r = p.ink;
            Rect::new(r.x + by.0, r.y + by.1, r.w, r.h).intersect(*clip)
        };
        for i in inner.0.clone() {
            match pair(i, shift) {
                Some(j) if moved_along(i, j) => {}
                Some(j) => {
                    add(self.paints[i].ink);
                    add(moved_ink(&self.painted[j]));
                }
                None => add(self.paints[i].ink),
            }
        }
        for j in inner.1.clone() {
            let i = j.checked_add_signed(-shift);
            if i.is_none_or(|i| !inner.0.contains(&i)) {
                add(moved_ink(&self.painted[j]));
            }
        }
        area
    }

    /// Antialiasing reaches 2 pixels past text; other content stays within its rect.
    fn text_pad(&self, i: usize) -> f32 {
        match self.elements[i] {
            Content::Text { .. } | Content::Rich { .. } | Content::Input { .. } => 2.0,
            _ => 0.0,
        }
    }

    /// The shadow's ink before clipping, in window coordinates at the scrolled position of its box.
    fn shadow_ink(&self, i: usize) -> Option<Rect> {
        let node = &self.tree.nodes[i];
        let shadow = node.style.visible_shadow()?;
        let t = self.tree.transform_of(i);
        if !t.is_identity() {
            let eff = self.scale * t.scale;
            let rect = boxed(&node.style, node.rect, eff);
            let caster = shadow.caster(rect)?;
            let blur = shadow.blur + 2.0 / eff;
            return Some(t.rect(caster.inset(-blur, -blur)));
        }
        let ((x, y), (dx, dy)) = self.tree.drawn[i];
        let unscrolled = Rect::new(x, y, node.rect.w, node.rect.h);
        let rect = boxed(&node.style, unscrolled, self.scale);
        let caster = shadow.caster(rect)?;
        // Allow for rounding the caster and the blur in physical pixels.
        let blur = shadow.blur + 2.0 / self.scale;
        let mut ink = caster.inset(-blur, -blur);
        ink.x += dx as f32 / self.scale;
        ink.y += dy as f32 / self.scale;
        Some(ink)
    }
    /// Where node `i` paints, within its clip: its rect or all its lines, its shadow and ring,
    /// and `pad` window logical pixels more.
    pub(crate) fn reach(&self, i: usize, pad: f32) -> Rect {
        let node = &self.tree.nodes[i];
        let t = self.tree.transform_of(i);
        let ring = node.style.ring.map_or(0.0, |(w, _)| w.max(0.0));
        let local_pad = if t.scale < 1.0 { pad / t.scale } else { pad };
        let mut out = ring + local_pad + self.elements[i].overflow();
        let mut r = node.rect;
        // Squeezed text still draws all lines: size by content.
        if let Content::Text { .. } | Content::Rich { .. } = self.elements[i] {
            (r.w, r.h) = (r.w.max(node.content.0), r.h.max(node.content.1));
        }
        // The focus ring of a link inside text reaches past it.
        if let Content::Rich { .. } = self.elements[i] {
            out += crate::style::FOCUS_RING + crate::rich::RING_GAP;
        }
        let mut reach = t.rect(r.inset(-out, -out));
        if let Some(ink) = self.shadow_ink(i) {
            reach = union(reach, ink);
        }
        let reach = reach.intersect(self.clips[i]);
        if visible(reach) {
            reach
        } else {
            Rect::new(0.0, 0.0, 0.0, 0.0)
        }
    }

    /// What node `i` paints.
    fn paint(&self, i: usize) -> Paint {
        let node = &self.tree.nodes[i];
        let style = &node.style;
        // Shadows and focus rings draw outside; 2 more pixels cover text antialiasing.
        let ink = self.reach(i, 2.0);
        let mut h = FxHasher(0);
        for v in [node.rect.w, node.rect.h].into_iter().chain(style.radius.to_array()) {
            v.to_bits().hash(&mut h);
        }
        style.clip.hash(&mut h);
        for e in [
            style.padding.left,
            style.padding.top,
            style.padding.right,
            style.padding.bottom,
        ] {
            e.to_bits().hash(&mut h);
        }
        hash_color(style.background, &mut h);
        if let Some(g) = style.gradient {
            match g.shape {
                GradientShape::Linear(angle) => angle.to_bits().hash(&mut h),
                _ => u32::MAX.hash(&mut h),
            }
            (g.colors, g.at, g.via).hash(&mut h);
        }
        style.border_style.hash(&mut h);
        for line in [style.border, style.ring] {
            // A border is not a ring of the same width and color.
            line.is_some().hash(&mut h);
            if let Some((width, color)) = line {
                width.to_bits().hash(&mut h);
                hash_color(Some(color), &mut h);
            }
        }
        if let Some(s) = style.visible_shadow() {
            [s.blur, s.offset.0, s.offset.1, s.spread].map(f32::to_bits).hash(&mut h);
            hash_color(Some(s.color), &mut h);
        }
        self.opacities[i].to_bits().hash(&mut h);
        self.based.get(i).hash(&mut h);
        // A change of the app's theme redraws everything; a scoped one counts per node.
        self.scoped_ink(i).hash(&mut h);
        let text = |r: &std::ops::Range<u32>| &self.strings[r.start as usize..r.end as usize];
        let mut input_caret: Option<(bool, Rect)> = None;
        match &self.elements[i] {
            Content::Box => 0u8.hash(&mut h),
            Content::Rule => 10u8.hash(&mut h),
            Content::Text {
                text: t,
                font,
                color,
                lines,
                ellipsis,
                metrics,
                align,
                selection,
                ..
            } => {
                1u8.hash(&mut h);
                selection.hash(&mut h);
                text(t).hash(&mut h);
                hash_font(*font, &mut h);
                metrics.hash(&mut h);
                (ellipsis, *align as u8).hash(&mut h);
                for &(a, b) in &self.lines[lines.start as usize..lines.end as usize] {
                    (a - t.start, b - t.start).hash(&mut h);
                }
                hash_color(Some(*color), &mut h);
            }
            Content::Switch {
                on,
                hover,
                press,
                thumb,
            } => {
                (6u8, on.to_bits(), hover.to_bits(), press.to_bits()).hash(&mut h);
                hash_color(Some(*thumb), &mut h);
            }
            Content::Input {
                text: t,
                preedit,
                converting,
                selection,
                lines,
                highlights,
                caret_at,
                scroll,
                advance,
                placeholder,
                focused,
                caret,
                size,
                mono,
            } => {
                (2u8, mono).hash(&mut h);
                (
                    text(t),
                    preedit.clone(),
                    converting.clone(),
                    selection.clone(),
                )
                    .hash(&mut h);
                for &(a, b) in &self.input_lines[lines.start as usize..lines.end as usize] {
                    (a - t.start, b - t.start).hash(&mut h);
                }
                let highlights = highlights.start as usize..highlights.end as usize;
                for (range, color) in &self.input_highlights[highlights] {
                    range.hash(&mut h);
                    hash_color(Some(*color), &mut h);
                }
                let floats = [caret_at.0, caret_at.1, scroll.0, scroll.1, *advance, *size];
                floats.map(f32::to_bits).hash(&mut h);
                (placeholder, focused).hash(&mut h);
                let inner = node.content_in(node.rect);
                let t = self.tree.transform_of(i);
                let caret_local = Rect::new(
                    inner.x + caret_at.0 - 1.5,
                    inner.y + caret_at.1 - 2.0,
                    4.5,
                    (*advance).max(*size * 1.5) + 4.0,
                );
                let caret_win = t.rect(caret_local).intersect(self.clips[i]);
                let caret_win = if visible(caret_win) {
                    caret_win
                } else {
                    Rect::new(0.0, 0.0, 0.0, 0.0)
                };
                input_caret = Some((*caret, caret_win));
            }
            Content::Check {
                checked,
                mixed,
                hover,
            } => {
                (3u8, checked.to_bits(), mixed.to_bits(), hover.to_bits()).hash(&mut h);
            }
            Content::Radio { on, hover } => (8u8, on.to_bits(), hover.to_bits()).hash(&mut h),
            Content::Drawing { cmds, .. } => {
                5u8.hash(&mut h);
                for cmd in &self.cmds[cmds.start as usize..cmds.end as usize] {
                    hash_cmd(cmd, &self.strings, &mut h);
                }
            }
            Content::Rich {
                text: t,
                font,
                color,
                runs,
                pieces,
                ellipsis,
                metrics,
                align,
                selection,
                ..
            } => {
                9u8.hash(&mut h);
                (text(t), selection, *align as u8).hash(&mut h);
                hash_font(*font, &mut h);
                metrics.hash(&mut h);
                hash_color(Some(*color), &mut h);
                ellipsis.map(f32::to_bits).hash(&mut h);
                for run in &self.runs[runs.start as usize..runs.end as usize] {
                    let look = &run.look;
                    (run.text.0 - t.start, run.text.1 - t.start).hash(&mut h);
                    hash_font(look.font, &mut h);
                    hash_color(Some(look.color), &mut h);
                    hash_color(look.background, &mut h);
                    let sizes = [look.pad, look.radius, look.underline, run.ring];
                    sizes.map(f32::to_bits).hash(&mut h);
                    look.line_through.hash(&mut h);
                }
                for p in &self.pieces[pieces.start as usize..pieces.end as usize] {
                    (p.text.0 - t.start, p.text.1 - t.start, p.row, p.rtl).hash(&mut h);
                    [p.x, p.w, p.pads.0, p.pads.1].map(f32::to_bits).hash(&mut h);
                }
            }
            Content::Image(bitmap) => (7u8, bitmap.key(), bitmap.size()).hash(&mut h),
            Content::Custom { key, revision } => {
                (4u8, key).hash(&mut h);
                revision.unwrap_or(self.frames).hash(&mut h);
                revision.is_some().hash(&mut h);
            }
        }
        let t = self.tree.transform_of(i);
        if !t.is_identity() {
            t.scale.to_bits().hash(&mut h);
        }
        let look = match input_caret {
            Some((caret_on, _)) => {
                let mut hl = FxHasher(h.0);
                caret_on.hash(&mut hl);
                hl.finish()
            }
            None => h.finish(),
        };
        let drawn = self.tree.drawn[i];
        for v in [ink.x, ink.y, ink.w, ink.h, drawn.0.0, drawn.0.1] {
            v.to_bits().hash(&mut h);
        }
        if !t.is_identity() {
            [t.x, t.y].map(f32::to_bits).hash(&mut h);
        }
        drawn.1.hash(&mut h);
        let (hash, caret_only) = match input_caret {
            Some((caret_on, caret_rect)) => {
                let without_caret = h.finish();
                caret_on.hash(&mut h);
                (h.finish(), Some((without_caret, caret_rect)))
            }
            None => (h.finish(), None),
        };
        Paint {
            ink,
            drawn,
            look,
            hash,
            parent: node.parent,
            pinned: node.pin.is_some(),
            caret_only,
        }
    }

    /// Whether node `i` or any ancestor on the same layer clips to rounded corners.
    fn under_rounded_clip(&self, mut i: usize) -> bool {
        loop {
            let node = &self.tree.nodes[i];
            if node.style.clip && node.style.radius.max() > 0.0 {
                return true;
            }
            if node.parent == NONE || node.float.is_some() {
                return false;
            }
            i = node.parent as usize;
        }
    }
}

fn visible(rect: Rect) -> bool {
    rect.w > 0.0 && rect.h > 0.0
}

/// Whether `inner` lies within `outer`.
fn contains(outer: Rect, inner: Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

fn hash_color(color: Option<Color>, h: &mut FxHasher) {
    match color {
        Some(c) => [c.r, c.g, c.b, c.a].map(f32::to_bits).hash(h),
        None => 0u8.hash(h),
    }
}

fn hash_cmd(cmd: &Cmd, strings: &str, h: &mut FxHasher) {
    let bits = |v: &[f32], h: &mut FxHasher| v.iter().for_each(|f| f.to_bits().hash(h));
    match *cmd {
        Cmd::Rect {
            rect,
            color,
            radius,
        } => {
            0u8.hash(h);
            bits(&[rect.x, rect.y, rect.w, rect.h, radius], h);
            hash_color(Some(color), h);
        }
        Cmd::Line {
            from,
            to,
            width,
            color,
        } => {
            1u8.hash(h);
            bits(&[from.0, from.1, to.0, to.1, width], h);
            hash_color(Some(color), h);
        }
        Cmd::Circle {
            center,
            radius,
            width,
            color,
        } => {
            2u8.hash(h);
            bits(&[center.0, center.1, radius, width], h);
            hash_color(Some(color), h);
        }
        Cmd::Text {
            at,
            text,
            font,
            color,
        } => {
            3u8.hash(h);
            bits(&[at.0, at.1], h);
            hash_font(font, h);
            strings[text.0 as usize..text.1 as usize].hash(h);
            hash_color(Some(color), h);
        }
        Cmd::Icon { name, rect, color } => {
            4u8.hash(h);
            name.hash(h);
            bits(&[rect.x, rect.y, rect.w, rect.h], h);
            hash_color(Some(color), h);
        }
        Cmd::Path { hash, .. } => {
            5u8.hash(h);
            hash.hash(h);
        }
    }
}

fn hash_font(font: Font, h: &mut impl Hasher) {
    let style = (font.weight, font.italic, font.tabular_nums);
    (font.kind, font.size.to_bits(), style).hash(h);
    if font.letter_spacing != 0.0 {
        font.letter_spacing.to_bits().hash(h);
    }
}
