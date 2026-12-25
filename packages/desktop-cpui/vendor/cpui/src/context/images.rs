//! Images drawn smaller than their bitmaps: averaged once per size and kept while shown, so that
//! a redraw copies pixels instead of averaging the source again.

use cpui_render::Rect;

use super::Context;
use crate::element::Content;
use crate::id::IdMap;
use crate::paint::round_half_up;
use crate::ui::Bitmap;

/// Bitmaps scaled down, by bitmap key.
#[derive(Default)]
pub(crate) struct Images {
    /// Copies at the sizes drawn, and whether a node showed each this frame.
    copies: IdMap<(u64, (u32, u32)), (Bitmap, bool)>,
    /// A copy of each bitmap twice or more as large as it is drawn, halved while it stays at least
    /// as large, which its copies are made from: a window being resized changes the size every
    /// frame, and averaging the whole bitmap each time would be slow. Kept while its bitmap is
    /// shown.
    halved: IdMap<u64, (Bitmap, bool)>,
}

impl Images {
    /// The copy of `bitmap` drawn into `rect` at `scale`, if it is drawn smaller.
    pub(crate) fn get(&self, bitmap: &Bitmap, rect: Rect, scale: f32) -> Option<&Bitmap> {
        let size = drawn_size(rect, scale);
        (self.copies.get(&(bitmap.key(), size))).map(|(copy, _)| copy)
    }

    /// Notes that `bitmap` is drawn into `rect` at `scale`, and makes its copy if it is drawn
    /// smaller and `visible`.
    fn show(&mut self, bitmap: &Bitmap, rect: Rect, scale: f32, visible: bool) {
        let (width, height) = bitmap.size();
        let size = drawn_size(rect, scale);
        if size.0 == 0 || size.1 == 0 || (size.0 >= width && size.1 >= height) {
            return;
        }
        let key = (bitmap.key(), size);
        if let Some((_, shown)) = self.copies.get_mut(&key) {
            *shown = true;
        } else if visible {
            let source = self.source(bitmap, size);
            let (w, h) = source.size();
            self.copies.insert(key, (source.scaled((0, 0, w, h), size), true));
        }
        if let Some((_, shown)) = self.halved.get_mut(&bitmap.key()) {
            *shown = true;
        }
    }

    /// What to average into `size`: `bitmap`, or a halved copy of it that is at least as large as
    /// `size` and less than twice as large.
    fn source(&mut self, bitmap: &Bitmap, size: (u32, u32)) -> Bitmap {
        let (width, height) = bitmap.size();
        // Halvings that keep it at least as large.
        let times = |from: u32, to: u32| (from / to.max(1)).checked_ilog2();
        let Some(n) = times(width, size.0).min(times(height, size.1)).filter(|&n| n > 0) else {
            return bitmap.clone();
        };
        let wanted = (width >> n, height >> n);
        match self.halved.get(&bitmap.key()) {
            Some((halved, _)) if halved.size() == wanted => halved.clone(),
            // Smaller from a larger copy, larger again from the bitmap.
            kept => {
                let from = match kept {
                    Some((halved, _)) if halved.size().0 > wanted.0 => halved,
                    _ => bitmap,
                };
                let (w, h) = from.size();
                let halved = from.scaled((0, 0, w, h), wanted);
                self.halved.insert(bitmap.key(), (halved.clone(), true));
                halved
            }
        }
    }
}

/// The size in physical pixels of an image drawn into `rect` at `scale`, rounded as the renderer
/// rounds its edges.
fn drawn_size(rect: Rect, scale: f32) -> (u32, u32) {
    let size = |from: f32, to: f32| {
        (round_half_up(to * scale) - round_half_up(from * scale)).max(0.0) as u32
    };
    (size(rect.x, rect.right()), size(rect.y, rect.bottom()))
}

impl Context {
    /// Makes the copies of the bitmaps this frame shows smaller than they are, and drops those it
    /// no longer shows.
    pub(super) fn shrink_images(&mut self) {
        let images = &mut self.images;
        images.copies.values_mut().for_each(|(_, shown)| *shown = false);
        images.halved.values_mut().for_each(|(_, shown)| *shown = false);
        for (i, content) in self.elements.iter().enumerate() {
            let Content::Image(bitmap) = content else {
                continue;
            };
            let node = &self.tree.nodes[i];
            // Sized where paint draws it: in a scroll area, where it lays out unscrolled.
            let ((x, y), _) = self.tree.drawn[i];
            let drawn = node.content_in(Rect::new(x, y, node.rect.w, node.rect.h));
            let visible = self.clips[i].intersect(node.content_in(node.rect));
            let seen = visible.w > 0.0 && visible.h > 0.0;
            images.show(bitmap, drawn, self.scale, seen);
        }
        images.copies.retain(|_, (_, shown)| *shown);
        images.halved.retain(|_, (_, shown)| *shown);
    }
}
