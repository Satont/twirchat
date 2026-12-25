//! The damaged region: up to [`MAX`] rectangles in physical pixels, without allocating.
//!
//! Overlapping rectangles merge, and extra ones join where area grows least. Nothing is lost, but
//! the region may exceed the true union.

use crate::draw::canvas::IRect;

/// Most rectangles a region holds.
pub(crate) const MAX: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Region {
    rects: [IRect; MAX],
    count: usize,
}

impl Region {
    pub(crate) const EMPTY: Region = Region {
        rects: [IRect {
            x0: 0,
            y0: 0,
            x1: 0,
            y1: 0,
        }; MAX],
        count: 0,
    };

    pub(crate) fn add(&mut self, rect: IRect) {
        if rect.is_empty() {
            return;
        }
        // Merge until disjoint, so no pixel is drawn twice, and until no two share a full edge:
        // touching rectangles cost a slot and a damage call each while their union costs one.
        let mut merged = rect;
        while let Some(i) = (0..self.count).find(|&i| joins(self.rects[i], merged)) {
            merged = self.rects[i].union(merged);
            self.remove(i);
        }
        if self.count < MAX {
            self.rects[self.count] = merged;
            self.count += 1;
            return;
        }
        let grow = |r: IRect| area(r.union(merged)) - area(r);
        let best = (0..self.count).min_by_key(|&i| grow(self.rects[i])).unwrap_or(0);
        let combined = self.rects[best].union(merged);
        self.remove(best);
        self.add(combined);
    }

    pub(crate) fn merge(&mut self, other: &Region) {
        for &r in other.iter() {
            self.add(r);
        }
    }

    /// Disjoint rectangles.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &IRect> {
        self.rects[..self.count].iter()
    }

    /// Total area in pixels.
    pub(crate) fn area(&self) -> i64 {
        self.iter().map(|&r| area(r)).sum()
    }

    fn remove(&mut self, i: usize) {
        self.rects.copy_within(i + 1..self.count, i);
        self.count -= 1;
    }
}

fn area(r: IRect) -> i64 {
    r.pixels() as i64
}

/// Whether `a` and `b` overlap, or abut along a full edge so their union is a rectangle.
fn joins(a: IRect, b: IRect) -> bool {
    if !a.intersect(b).is_empty() {
        return true;
    }
    (a.x0 == b.x0 && a.x1 == b.x1 && (a.y0 == b.y1 || a.y1 == b.y0))
        || (a.y0 == b.y0 && a.y1 == b.y1 && (a.x0 == b.x1 || a.x1 == b.x0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: i32, y: i32, w: i32, h: i32) -> IRect {
        IRect::new(x, y, w, h)
    }

    #[test]
    fn keeps_up_to_max_separate_rects() {
        let mut region = Region::EMPTY;
        for i in 0..MAX {
            let col = (i % 6) as i32;
            let row = (i / 6) as i32;
            region.add(r(col * 100, row * 100, 28, 28));
        }
        assert_eq!(region.iter().count(), MAX);
        assert_eq!(region.area(), (MAX as i64) * 28 * 28);
    }

    #[test]
    fn overflow_rect_merges_where_area_grows_least() {
        let mut region = Region::EMPTY;
        for i in 0..MAX {
            let x = (i as i32) * 200;
            region.add(r(x, 0, 10, 10));
        }
        // Adjacent to the first rect (2px gap), far from all others.
        region.add(r(12, 0, 10, 10));
        let rects: Vec<_> = region.iter().copied().collect();
        assert!(rects.contains(&r(0, 0, 22, 10)), "{rects:?}");
        assert_eq!(rects.len(), MAX);
    }

    #[test]
    fn overlapping_rects_merge_so_no_pixel_is_painted_twice() {
        let mut region = Region::EMPTY;
        region.add(r(0, 0, 10, 10));
        region.add(r(100, 0, 10, 10));
        region.add(r(5, 5, 100, 2));
        let rects: Vec<_> = region.iter().copied().collect();
        assert_eq!(rects, vec![r(0, 0, 110, 10)]);
    }

    #[test]
    fn contained_rects_do_not_take_a_slot() {
        let mut region = Region::EMPTY;
        region.add(r(0, 0, 100, 100));
        region.add(r(10, 10, 5, 5));
        region.add(r(0, 0, 0, 5));
        assert_eq!(region.iter().count(), 1);
    }

    #[test]
    fn rects_sharing_a_whole_edge_merge_into_one() {
        let mut region = Region::EMPTY;
        region.add(r(0, 0, 10, 4));
        region.add(r(0, 4, 10, 4));
        region.add(r(0, 8, 10, 4));
        assert_eq!(
            region.iter().copied().collect::<Vec<_>>(),
            vec![r(0, 0, 10, 12)]
        );
    }

    #[test]
    fn rects_sharing_only_part_of_an_edge_stay_apart() {
        let mut region = Region::EMPTY;
        region.add(r(0, 0, 10, 10));
        region.add(r(0, 10, 4, 10));
        assert_eq!(region.iter().count(), 2);
    }
}
