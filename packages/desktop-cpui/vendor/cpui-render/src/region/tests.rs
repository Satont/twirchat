//! Tests of `region`.

use super::*;

fn r(x: i32, y: i32, w: i32, h: i32) -> IRect {
    IRect::new(x, y, w, h)
}

#[test]
fn keeps_up_to_three_separate_rects() {
    let mut region = Region::EMPTY;
    region.add(r(0, 0, 10, 10));
    region.add(r(100, 0, 10, 10));
    region.add(r(0, 100, 10, 10));
    assert_eq!(region.iter().count(), 3);
}

#[test]
fn fourth_rect_merges_where_area_grows_least() {
    let mut region = Region::EMPTY;
    region.add(r(0, 0, 10, 10));
    region.add(r(500, 0, 10, 10));
    region.add(r(0, 500, 10, 10));
    region.add(r(12, 0, 10, 10));
    let rects: Vec<_> = region.iter().copied().collect();
    assert!(rects.contains(&r(0, 0, 22, 10)), "{rects:?}");
    assert_eq!(rects.len(), 3);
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
