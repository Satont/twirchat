//! Images drawn smaller than their bitmaps: averaged once per size and retained across frames
//! so looping animated bitmaps with stable keys hit the scaled cache without rescaling.

use cpui_render::Rect;

use super::Context;
use crate::element::Content;
use crate::id::IdMap;
use crate::paint::round_half_up;
use crate::ui::Bitmap;

/// Number of unshown frames a scaled bitmap entry is kept before eviction.
/// 180 frames covers >5s at 30fps, retaining all frames of looping animated emotes.
const MAX_CACHED_AGE: u16 = 180;

/// Maximum number of cached scaled bitmap copies kept at once.
const MAX_CACHED_SCALES: usize = 1536;

/// Maximum number of cached halved intermediate bitmaps kept at once.
const MAX_CACHED_HALVED: usize = 1536;

/// Bitmaps scaled down, by bitmap key.
#[derive(Default)]
pub(crate) struct Images {
    /// Copies at the sizes drawn, paired with frames elapsed since last shown (`0` = this frame).
    copies: IdMap<(u64, (u32, u32)), (Bitmap, u16)>,
    /// A copy of each bitmap twice or more as large as it is drawn, halved while it stays at least
    /// as large, which its copies are made from: a window being resized changes the size every
    /// frame, and averaging the whole bitmap each time would be slow. Retained across recent
    /// frames using the same age counter as `copies`.
    halved: IdMap<u64, (Bitmap, u16)>,
}

impl Images {
    /// The copy of `bitmap` drawn into `rect` at `scale`, if it is drawn smaller.
    pub(crate) fn get(&self, bitmap: &Bitmap, rect: Rect, scale: f32) -> Option<&Bitmap> {
        let size = drawn_size(rect, scale);
        (self.copies.get(&(bitmap.key(), size))).map(|(copy, _)| copy)
    }

    pub(crate) fn copies_len(&self) -> usize {
        self.copies.len()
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
        if let Some((_, age)) = self.copies.get_mut(&key) {
            *age = 0;
        } else if visible {
            let source = self.source(bitmap, size);
            let (w, h) = source.size();
            self.copies.insert(key, (source.scaled((0, 0, w, h), size), 0));
        }
        if let Some((_, age)) = self.halved.get_mut(&bitmap.key()) {
            *age = 0;
        }
    }

    /// Ages every cached entry by one frame before marking the bitmaps shown this frame.
    fn begin_frame(&mut self) {
        self.copies
            .values_mut()
            .for_each(|(_, age)| *age = age.saturating_add(1));
        self.halved
            .values_mut()
            .for_each(|(_, age)| *age = age.saturating_add(1));
    }

    /// Drops entries older than `MAX_CACHED_AGE` and enforces the hard entry cap by evicting the
    /// oldest entries first.
    fn evict_stale(&mut self) {
        self.copies.retain(|_, (_, age)| *age <= MAX_CACHED_AGE);
        self.halved.retain(|_, (_, age)| *age <= MAX_CACHED_AGE);

        if self.copies.len() > MAX_CACHED_SCALES {
            let excess = self.copies.len() - MAX_CACHED_SCALES;
            let mut by_age: Vec<((u64, (u32, u32)), u16)> =
                self.copies.iter().map(|(&k, &(_, age))| (k, age)).collect();
            by_age.select_nth_unstable_by(excess, |a, b| b.1.cmp(&a.1));
            for (k, _) in by_age.into_iter().take(excess) {
                self.copies.remove(&k);
            }
        }
        if self.halved.len() > MAX_CACHED_HALVED {
            let excess = self.halved.len() - MAX_CACHED_HALVED;
            let mut by_age: Vec<(u64, u16)> =
                self.halved.iter().map(|(&k, &(_, age))| (k, age)).collect();
            by_age.select_nth_unstable_by(excess, |a, b| b.1.cmp(&a.1));
            for (k, _) in by_age.into_iter().take(excess) {
                self.halved.remove(&k);
            }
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
                self.halved.insert(bitmap.key(), (halved.clone(), 0));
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
    /// Makes the copies of the bitmaps this frame shows smaller than they are, and ages out those
    /// not shown recently.
    pub(super) fn shrink_images(&mut self) {
        let images = &mut self.images;
        images.begin_frame();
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
        images.evict_stale();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_bitmap(w: u32, h: u32, r: u8) -> Bitmap {
        let rgba = [r, 128, 255, 255].repeat((w * h) as usize);
        Bitmap::from_rgba(w, h, rgba).expect("valid rgba")
    }

    #[test]
    fn retains_scaled_copies_across_animation_loop_and_evicts_after_max_age() {
        let mut images = Images::default();
        let rect = Rect::new(0.0, 0.0, 28.0, 28.0);
        let f0 = solid_bitmap(56, 56, 10);
        let f1 = solid_bitmap(56, 56, 200);

        // Frame 0: show f0.
        images.begin_frame();
        images.show(&f0, rect, 1.0, true);
        images.evict_stale();
        let cached_f0_key = images.get(&f0, rect, 1.0).expect("f0 scaled").key();

        // Frame 1: show f1; f0 stays cached with age = 1.
        images.begin_frame();
        images.show(&f1, rect, 1.0, true);
        images.evict_stale();
        assert_eq!(images.get(&f0, rect, 1.0).expect("f0 retained").key(), cached_f0_key);

        // Frame 2: loop back to f0; hits the exact same scaled Bitmap (same key, zero rescale).
        images.begin_frame();
        images.show(&f0, rect, 1.0, true);
        images.evict_stale();
        assert_eq!(images.get(&f0, rect, 1.0).expect("f0 reused").key(), cached_f0_key);

        // Advance MAX_CACHED_AGE frames without showing f0 -> still present at age == MAX_CACHED_AGE.
        for _ in 0..MAX_CACHED_AGE {
            images.begin_frame();
            images.evict_stale();
        }
        assert!(images.get(&f0, rect, 1.0).is_some());

        // One more frame -> age exceeds MAX_CACHED_AGE -> evicted.
        images.begin_frame();
        images.evict_stale();
        assert!(images.get(&f0, rect, 1.0).is_none());
    }

    #[test]
    fn hard_cap_evicts_oldest_entries_first() {
        let mut images = Images::default();
        let rect = Rect::new(0.0, 0.0, 16.0, 16.0);

        // Insert 10 old entries first, then age them by 5 frames.
        let old: Vec<Bitmap> = (0..10).map(|i| solid_bitmap(32, 32, i)).collect();
        images.begin_frame();
        for bmp in &old {
            images.show(bmp, rect, 1.0, true);
        }
        images.evict_stale();
        for _ in 0..5 {
            images.begin_frame();
            images.evict_stale();
        }

        // Now fill up to MAX_CACHED_SCALES + 5 fresh entries on the current frame.
        images.begin_frame();
        let fresh: Vec<Bitmap> = (0..(MAX_CACHED_SCALES + 5))
            .map(|i| solid_bitmap(32, 32, (i % 255) as u8))
            .collect();
        for bmp in &fresh {
            images.show(bmp, rect, 1.0, true);
        }
        images.evict_stale();

        assert!(images.copies.len() <= MAX_CACHED_SCALES);
        // Every old entry (age 6) must have been evicted before fresh (age 0) entries.
        assert!(old.iter().all(|bmp| images.get(bmp, rect, 1.0).is_none()));
    }
}
