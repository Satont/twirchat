use super::*;
use crate::style::Edges;

fn fixed(w: f32, h: f32) -> Style {
    Style::default().w(Sizing::Fixed(w)).h(Sizing::Fixed(h))
}

fn rect(tree: &Tree, i: u32) -> (f32, f32, f32, f32) {
    let r = tree.nodes[i as usize].rect;
    (r.x, r.y, r.w, r.h)
}

#[test]
fn row_places_children_with_padding_and_gap() {
    let mut t = Tree::default();
    let root = t.open(Style::row().p(10.0).gap(5.0).justify_start().items_start());
    let a = t.leaf(fixed(20.0, 10.0), (0.0, 0.0));
    let b = t.leaf(fixed(30.0, 40.0), (0.0, 0.0));
    t.close();
    t.layout();
    assert_eq!(rect(&t, root), (0.0, 0.0, 75.0, 60.0));
    assert_eq!(rect(&t, a), (10.0, 10.0, 20.0, 10.0));
    assert_eq!(rect(&t, b), (35.0, 10.0, 30.0, 40.0));
}

#[test]
fn leaf_fits_content_plus_padding() {
    let mut t = Tree::default();
    t.open(Style::column());
    let label = t.leaf(Style::default().padding(Edges::xy(8.0, 4.0)), (50.0, 16.0));
    t.layout();
    assert_eq!(rect(&t, label), (0.0, 0.0, 66.0, 24.0));
}

#[test]
fn grow_children_share_space_by_weight() {
    let mut t = Tree::default();
    t.open(Style::row().w(100).gap(10));
    let a = t.leaf(Style::default().w(Sizing::Grow(1.0)), (0.0, 0.0));
    let b = t.leaf(Style::default().w(Sizing::Grow(3.0)), (10.0, 0.0));
    t.layout();
    // 90 after gaps, split 1:3; b's content width does not affect shares.
    assert_eq!(t.nodes[a as usize].rect.w, 22.5);
    assert_eq!(t.nodes[b as usize].rect.w, 67.5);
    assert_eq!(t.nodes[b as usize].rect.x, 32.5);
}

#[test]
fn equal_grow_columns_ignore_different_content() {
    let mut t = Tree::default();
    t.open(Style::row().w(420).gap(20));
    let a = t.leaf(Style::default().w(Sizing::FILL), (300.0, 0.0));
    let b = t.leaf(Style::default().w(Sizing::FILL), (50.0, 0.0));
    t.layout();
    assert_eq!(
        t.nodes[a as usize].rect.w, 300.0,
        "content wider than its share keeps its width"
    );
    assert_eq!(
        t.nodes[b as usize].rect.w, 100.0,
        "the other gets the remaining space"
    );

    let mut t = Tree::default();
    t.open(Style::row().w(820).gap(20));
    let a = t.leaf(Style::default().w(Sizing::FILL), (300.0, 0.0));
    let b = t.leaf(Style::default().w(Sizing::FILL), (50.0, 0.0));
    t.layout();
    assert_eq!(
        (t.nodes[a as usize].rect.w, t.nodes[b as usize].rect.w),
        (400.0, 400.0),
        "equal widths when there is room"
    );
}

#[test]
fn grow_on_cross_axis_fills_parent() {
    let mut t = Tree::default();
    t.open(Style::column().w(Sizing::Fixed(200.0)).p(10.0));
    let a = t.leaf(Style::default().w(Sizing::Grow(1.0)), (5.0, 5.0));
    t.layout();
    assert_eq!(rect(&t, a), (10.0, 10.0, 180.0, 5.0));
}

#[test]
fn percent_takes_share_of_inner_size() {
    let mut t = Tree::default();
    t.open(Style::row().w(Sizing::Fixed(220.0)).p(10.0));
    let a = t.leaf(Style::default().w(Sizing::Percent(0.25)), (0.0, 0.0));
    t.layout();
    assert_eq!(t.nodes[a as usize].rect.w, 50.0);
}

#[test]
fn center_and_end_alignment() {
    let mut t = Tree::default();
    t.open(fixed(100.0, 100.0).justify_center().items_end());
    let a = t.leaf(fixed(20.0, 10.0), (0.0, 0.0));
    t.layout();
    assert_eq!(rect(&t, a), (80.0, 45.0, 20.0, 10.0));
}

#[test]
fn nested_grow_resolves_top_down() {
    let mut t = Tree::default();
    t.open(fixed(300.0, 100.0).justify_start().items_start());
    t.open(Style::row().fill());
    let inner = t.leaf(Style::default().w(Sizing::Grow(1.0)), (0.0, 0.0));
    t.layout();
    assert_eq!(t.nodes[1].rect.w, 300.0);
    assert_eq!(t.nodes[1].rect.h, 100.0);
    assert_eq!(t.nodes[inner as usize].rect.w, 300.0);
}

#[test]
fn scroll_offsets_children_and_records_extent() {
    let mut t = Tree::default();
    let list = t.open(fixed(100.0, 50.0).gap(2.0));
    for _ in 0..10 {
        t.leaf(fixed(100.0, 20.0), (0.0, 0.0));
    }
    t.close();
    t.nodes[list as usize].scroll = (0, 30);
    t.layout();
    assert_eq!(t.nodes[list as usize].extent, (100.0, 218.0));
    assert_eq!(t.nodes[1].rect.y, -30.0);
    assert_eq!(t.nodes[2].rect.y, -8.0);
}

#[test]
fn content_far_down_a_scroll_area_keeps_its_fractions() {
    let mut t = Tree::default();
    let list = t.open(fixed(100.0, 50.0).gap(0.3));
    t.leaf(fixed(100.0, 3_000_000.0), (0.0, 0.0));
    let a = t.leaf(fixed(100.0, 1.1), (0.0, 0.0));
    let b = t.leaf(fixed(100.0, 1.0), (0.0, 0.0));
    t.close();
    t.nodes[list as usize].scroll = (0, 3_000_000);
    t.layout();
    let gap = t.nodes[b as usize].rect.y - t.nodes[a as usize].rect.y;
    assert!((gap - 1.4).abs() < 0.01, "{gap}");
}

#[test]
fn clipped_container_does_not_grow_with_content() {
    let mut t = Tree::default();
    t.open(fixed(100.0, 300.0));
    t.leaf(fixed(100.0, 40.0), (0.0, 0.0));
    let list = t.open(Style::column().fill().overflow_hidden());
    for _ in 0..1000 {
        t.leaf(fixed(100.0, 20.0), (0.0, 0.0));
    }
    t.layout();
    assert_eq!(t.nodes[list as usize].rect.h, 260.0);
    assert_eq!(t.nodes[list as usize].rect.w, 100.0);
    assert_eq!(t.nodes[list as usize].extent.1, 20_000.0);
}

#[test]
fn subtree_end_marks_contiguous_range() {
    let mut t = Tree::default();
    let root = t.open(Style::column());
    let a = t.open(Style::row());
    t.leaf(Style::default(), (1.0, 1.0));
    t.close();
    let b = t.leaf(Style::default(), (1.0, 1.0));
    t.layout();
    assert_eq!(t.nodes[a as usize].end, b);
    assert_eq!(t.nodes[root as usize].end, 4);
}

#[test]
fn a_size_that_is_not_a_number_counts_as_none() {
    for size in [f32::NAN, f32::INFINITY] {
        let mut t = Tree::default();
        t.open(Style::column().w(200));
        let bar = t.open(Style::row().w(size));
        let fill = t.leaf(Style::default().w(Sizing::Grow(1.0)).h(4), (0.0, 0.0));
        t.close();
        let part = t.leaf(Style::default().w(Sizing::Percent(size)).h(4), (0.0, 0.0));
        t.layout();
        for node in [bar, fill, part] {
            assert_eq!(t.nodes[node as usize].rect.w, 0.0, "{size}");
        }
    }
}

#[test]
fn wrapping_text_shrinks_to_its_column() {
    let mut t = Tree::default();
    t.open(Style::column().w(100));
    let text = t.wrap_leaf(Style::default(), (300.0, 20.0), 50.0);
    t.layout();
    assert_eq!(t.nodes[text as usize].rect.w, 100.0);
}

#[test]
fn fit_containers_shrink_with_their_text() {
    let mut t = Tree::default();
    t.open(Style::column().w(200).p(10));
    let row = t.open(Style::row().gap(10));
    let fixed = t.leaf(Style::default().w(60), (0.0, 0.0));
    let text = t.wrap_leaf(Style::default(), (400.0, 20.0), 40.0);
    t.close();
    t.layout();
    assert_eq!(
        t.nodes[row as usize].rect.w, 180.0,
        "the row stays within the parent's content box"
    );
    assert_eq!(
        t.nodes[fixed as usize].rect.w, 60.0,
        "fixed width unchanged"
    );
    assert_eq!(
        t.nodes[text as usize].rect.w, 110.0,
        "the text gives up the overflow"
    );
}

#[test]
fn text_never_shrinks_below_its_widest_word() {
    let mut t = Tree::default();
    t.open(Style::row().w(100));
    t.leaf(Style::default().w(80), (0.0, 0.0));
    let text = t.wrap_leaf(Style::default(), (300.0, 20.0), 50.0);
    t.layout();
    assert_eq!(t.nodes[text as usize].rect.w, 50.0);
}

#[test]
fn fill_columns_with_long_text_still_share_equally() {
    let mut t = Tree::default();
    t.open(Style::row().w(420).gap(20));
    let a = t.open(Style::column().w_fill());
    t.wrap_leaf(Style::default(), (900.0, 20.0), 30.0);
    t.close();
    let b = t.open(Style::column().w_fill());
    t.wrap_leaf(Style::default(), (50.0, 20.0), 30.0);
    t.close();
    t.layout();
    assert_eq!(t.nodes[a as usize].rect.w, 200.0);
    assert_eq!(t.nodes[b as usize].rect.w, 200.0);
}

#[test]
fn floats_take_no_space_and_open_below_their_anchor() {
    let mut t = Tree::default();
    t.open(fixed(200.0, 100.0).justify_start().items_start());
    let a = t.leaf(fixed(50.0, 20.0), (0.0, 0.0));
    let anchor = Rect::new(10.0, 20.0, 50.0, 20.0);
    let menu = t.open_float(Style::default(), Place::Below(anchor));
    t.leaf(fixed(80.0, 30.0), (0.0, 0.0));
    t.close();
    let b = t.leaf(fixed(50.0, 20.0), (0.0, 0.0));
    t.layout();
    // Floats take no space.
    assert_eq!(rect(&t, a), (0.0, 0.0, 50.0, 20.0));
    assert_eq!(rect(&t, b), (0.0, 20.0, 50.0, 20.0));
    assert_eq!(rect(&t, menu), (10.0, 44.0, 80.0, 30.0));
}

#[test]
fn floats_flip_above_and_stay_inside_the_window() {
    let place = |anchor: Rect| {
        let mut t = Tree::default();
        t.open(fixed(200.0, 100.0));
        let menu = t.open_float(Style::default(), Place::Below(anchor));
        t.leaf(fixed(80.0, 30.0), (0.0, 0.0));
        t.close();
        t.layout();
        rect(&t, menu)
    };
    // No room below, so above.
    assert_eq!(
        place(Rect::new(10.0, 70.0, 50.0, 20.0)),
        (10.0, 36.0, 80.0, 30.0)
    );
    // Overflows right: moved inside, 4 from the edge.
    assert_eq!(place(Rect::new(180.0, 0.0, 20.0, 20.0)).0, 116.0);
}

#[test]
fn a_menu_at_a_point_opens_up_and_left_when_it_does_not_fit() {
    let place = |(x, y): (f32, f32), (w, h): (f32, f32)| {
        let mut t = Tree::default();
        t.open(fixed(400.0, 300.0));
        let menu = t.open_pointer_float(Style::default(), Place::At(x, y));
        t.leaf(fixed(w, h), (0.0, 0.0));
        t.close();
        t.layout();
        rect(&t, menu)
    };
    // Room on both sides: down and right of the point.
    assert_eq!(
        place((20.0, 20.0), (100.0, 80.0)),
        (20.0, 20.0, 100.0, 80.0)
    );
    // Near the bottom right, up and left of it, so the pointer stays on its corner.
    assert_eq!(
        place((380.0, 280.0), (100.0, 80.0)),
        (280.0, 200.0, 100.0, 80.0)
    );
    // Cramped on one axis only: that axis flips, the other stays.
    assert_eq!(
        place((380.0, 20.0), (100.0, 80.0)),
        (280.0, 20.0, 100.0, 80.0)
    );
    assert_eq!(
        place((20.0, 280.0), (100.0, 80.0)),
        (20.0, 200.0, 100.0, 80.0)
    );
    // Too large for either side: kept inside the window.
    assert_eq!(
        place((10.0, 10.0), (500.0, 400.0)),
        (4.0, 4.0, 500.0, 400.0)
    );
}

#[test]
fn a_float_too_tall_for_either_side_opens_on_the_roomier_one() {
    let place = |side: Side| {
        let mut t = Tree::default();
        t.open(fixed(200.0, 300.0));
        let anchor = Rect::new(10.0, 200.0, 60.0, 20.0);
        let place = Place::Anchored {
            anchor,
            side,
            align: Align::Start,
        };
        let panel = t.open_float(Style::default(), place);
        t.leaf(fixed(60.0, 197.0), (0.0, 0.0));
        t.close();
        t.layout();
        rect(&t, panel).1
    };
    // 80 below the anchor, 200 above: the panel fits neither, so it opens above, roomier.
    assert_eq!(place(Side::Bottom), 4.0);
    // The roomier side wins whichever side was asked for.
    assert_eq!(place(Side::Top), 4.0);
}

#[test]
fn a_panel_takes_the_room_on_the_roomier_side() {
    let window = Rect::new(0.0, 0.0, 300.0, 200.0);
    // 120 above the anchor, 60 below it.
    let anchor = Rect::new(10.0, 120.0, 80.0, 20.0);
    let below = Place::Below(anchor);
    assert_eq!(float_room(below, window), 120.0);
    let above = Place::Anchored {
        anchor,
        side: Side::Top,
        align: Align::Start,
    };
    assert_eq!(float_room(above, window), 120.0);
    // An anchor near the top takes the room below it.
    let anchor = Rect::new(10.0, 20.0, 80.0, 20.0);
    assert_eq!(float_room(Place::Below(anchor), window), 160.0);
    // A dialog in the middle takes all of the window.
    assert_eq!(float_room(Place::Center, window), 200.0);
}

#[test]
fn fill_and_center_floats_use_the_window() {
    let mut t = Tree::default();
    t.open(fixed(200.0, 100.0));
    let scrim = t.open_float(Style::default(), Place::Fill);
    t.close();
    let dialog = t.open_float(Style::default(), Place::Center);
    t.leaf(fixed(80.0, 40.0), (0.0, 0.0));
    t.close();
    t.layout();
    assert_eq!(rect(&t, scrim), (0.0, 0.0, 200.0, 100.0));
    assert_eq!(rect(&t, dialog), (60.0, 30.0, 80.0, 40.0));
}

#[test]
fn a_float_moves_by_its_offset() {
    let mut t = Tree::default();
    t.open(fixed(200.0, 100.0));
    let dialog = t.open_float(Style::default().offset(0.0, 8.0), Place::Center);
    t.leaf(fixed(80.0, 40.0), (0.0, 0.0));
    t.close();
    t.layout();
    assert_eq!(rect(&t, dialog), (60.0, 38.0, 80.0, 40.0));
}

#[test]
fn wrapping_row_breaks_lines_and_grows_in_height() {
    let mut t = Tree::default();
    t.open(Style::column().w(100.0));
    let row = t.open(Style::row().flex_wrap().gap(10.0).justify_start().items_start());
    let a = t.leaf(fixed(40.0, 10.0), (0.0, 0.0));
    let b = t.leaf(fixed(40.0, 20.0), (0.0, 0.0));
    let c = t.leaf(fixed(40.0, 10.0), (0.0, 0.0));
    t.close();
    let after = t.leaf(fixed(10.0, 10.0), (0.0, 0.0));
    t.close();
    t.layout();
    // Two fit (40 + 10 + 40); lines are as high as their tallest child.
    assert_eq!(rect(&t, a), (0.0, 0.0, 40.0, 10.0));
    assert_eq!(rect(&t, b), (50.0, 0.0, 40.0, 20.0));
    assert_eq!(rect(&t, c), (0.0, 30.0, 40.0, 10.0));
    assert_eq!(rect(&t, row), (0.0, 0.0, 100.0, 40.0));
    assert_eq!(rect(&t, after), (0.0, 40.0, 10.0, 10.0));
}

#[test]
fn wrapping_row_shares_free_space_within_each_line() {
    let mut t = Tree::default();
    t.open(Style::column().w(100.0));
    t.open(Style::row().flex_wrap().w_fill().justify_start().items_start());
    let a = t.leaf(fixed(60.0, 10.0), (0.0, 0.0));
    let b = t.leaf(Style::default().w_fill().h(10.0), (20.0, 0.0));
    let c = t.leaf(Style::default().w_fill().h(10.0), (50.0, 0.0));
    t.layout();
    // The second takes the line's remaining 40; the third wraps.
    assert_eq!(rect(&t, a), (0.0, 0.0, 60.0, 10.0));
    assert_eq!(rect(&t, b), (60.0, 0.0, 40.0, 10.0));
    assert_eq!(rect(&t, c), (0.0, 10.0, 100.0, 10.0));
}

#[test]
fn grid_fits_as_many_equal_columns_as_possible() {
    let cells = |width: f32| {
        let mut t = Tree::default();
        t.open(Style::column().w(width));
        t.open(Style::grid(100.0).gap(20.0));
        let cells: Vec<u32> =
            (0..3).map(|_| t.leaf(Style::default().h(10.0), (30.0, 0.0))).collect();
        t.layout();
        cells.iter().map(|&c| rect(&t, c)).collect::<Vec<_>>()
    };
    // Three columns fit 340 (3 × 100 + 2 × 20).
    assert_eq!(
        cells(340.0),
        [
            (0.0, 0.0, 100.0, 10.0),
            (120.0, 0.0, 100.0, 10.0),
            (240.0, 0.0, 100.0, 10.0)
        ]
    );
    // Two columns of 120 fit 260.
    assert_eq!(
        cells(260.0),
        [
            (0.0, 0.0, 120.0, 10.0),
            (140.0, 0.0, 120.0, 10.0),
            (0.0, 30.0, 120.0, 10.0)
        ]
    );
    // Narrower than a column: one full-width column.
    assert_eq!(cells(80.0)[2], (0.0, 60.0, 80.0, 10.0));
}

#[test]
fn max_width_caps_a_filling_child_and_gives_the_rest_to_others() {
    let mut t = Tree::default();
    t.open(Style::row().w(300));
    let a = t.leaf(Style::default().w_fill().max_w(50), (0.0, 0.0));
    let b = t.leaf(Style::default().w_fill(), (0.0, 0.0));
    t.layout();
    assert_eq!(rect(&t, a).2, 50.0);
    assert_eq!(rect(&t, b), (50.0, 0.0, 250.0, 0.0));
}

#[test]
fn min_width_raises_content_and_wins_over_max() {
    let mut t = Tree::default();
    t.open(Style::row());
    let small = t.leaf(Style::default().min_w(40), (10.0, 10.0));
    let both = t.leaf(Style::default().min_w(60).max_w(40), (10.0, 10.0));
    let fixed = t.leaf(Style::default().w(500).max_w(200), (0.0, 0.0));
    t.layout();
    assert_eq!(rect(&t, small).2, 40.0);
    assert_eq!(rect(&t, both).2, 60.0, "the minimum wins");
    assert_eq!(
        rect(&t, fixed).2,
        200.0,
        "a fixed width is also capped by the maximum"
    );
}

#[test]
fn text_wraps_inside_a_capped_container() {
    let mut t = Tree::default();
    t.open(Style::column().w(400));
    let bubble = t.open(Style::column().max_w(120).p(10));
    let text = t.wrap_leaf(Style::default(), (300.0, 20.0), 40.0);
    t.close();
    t.layout();
    assert_eq!(rect(&t, bubble).2, 120.0);
    assert_eq!(rect(&t, text).2, 100.0, "text wraps within the maximum");
}

#[test]
fn heights_respect_their_limits() {
    let mut t = Tree::default();
    t.open(Style::column().h(300));
    let short = t.leaf(Style::default().min_h(48), (10.0, 20.0));
    let tall = t.leaf(Style::default().h_fill().max_h(100), (10.0, 20.0));
    t.layout();
    assert_eq!(rect(&t, short).3, 48.0);
    assert_eq!(rect(&t, tall).3, 100.0);
}

#[test]
fn floats_respect_their_limits() {
    let mut t = Tree::default();
    t.open(Style::column().w(800).h(600));
    let panel = t.open_float(Style::column().max_w(200), Place::Center);
    t.leaf(Style::default(), (500.0, 20.0));
    t.close();
    t.layout();
    assert_eq!(rect(&t, panel).2, 200.0);
}

#[test]
fn space_freed_by_a_capped_child_goes_to_a_child_held_at_its_content() {
    // A exceeds its 150 share and B is capped at 10, so A gets all B frees.
    let mut t = Tree::default();
    t.open(Style::row().w(300));
    let a = t.leaf(Style::default().w_fill(), (200.0, 10.0));
    let b = t.leaf(Style::default().w_fill().max_w(10), (0.0, 10.0));
    t.layout();
    assert_eq!(rect(&t, a).2, 290.0);
    assert_eq!(rect(&t, b).2, 10.0);
}

#[test]
fn the_same_holds_vertically() {
    let mut t = Tree::default();
    t.open(Style::column().h(300));
    let a = t.leaf(Style::default().h_fill(), (10.0, 200.0));
    let b = t.leaf(Style::default().h_fill().max_h(10), (10.0, 0.0));
    t.layout();
    assert_eq!((rect(&t, a).3, rect(&t, b).3), (290.0, 10.0));
}

#[test]
fn a_scroll_container_with_a_maximum_fits_its_content_up_to_it() {
    let mut t = Tree::default();
    t.open(Style::column());
    let short = t.open(Style {
        clip: true,
        ..Style::column().max_h(100)
    });
    t.leaf(fixed(20.0, 40.0), (0.0, 0.0));
    t.close();
    let tall = t.open(Style {
        clip: true,
        ..Style::column().max_h(100)
    });
    for _ in 0..5 {
        t.leaf(fixed(20.0, 40.0), (0.0, 0.0));
    }
    t.close();
    let plain = t.open(Style {
        clip: true,
        ..Style::column()
    });
    t.leaf(fixed(20.0, 40.0), (0.0, 0.0));
    t.close();
    t.layout();
    assert_eq!(
        rect(&t, short).3,
        40.0,
        "content below the maximum: sized by content"
    );
    assert_eq!(
        rect(&t, tall).3,
        100.0,
        "above the maximum: capped, the rest scrolls"
    );
    assert_eq!(
        rect(&t, plain).3,
        0.0,
        "no maximum: still set by stretch or fixed size"
    );
}

/// A text leaf of size `(w, h)` with the given baseline.
fn text(t: &mut Tree, w: f32, h: f32, baseline: f32) -> u32 {
    let leaf = t.leaf(Style::default(), (w, h));
    t.set_baseline(leaf, baseline);
    leaf
}

#[test]
fn a_stack_overlaps_its_children_and_aligns_each_by_itself() {
    let mut t = Tree::default();
    let root = t.open(Style::stack().p(10.0));
    let big = t.leaf(fixed(100.0, 60.0), (0.0, 0.0));
    let corner = t.leaf(
        fixed(20.0, 10.0).self_start().justify_self_end(),
        (0.0, 0.0),
    );
    let middle = t.leaf(
        fixed(40.0, 20.0).self_center().justify_self_center(),
        (0.0, 0.0),
    );
    let bottom = t.leaf(fixed(30.0, 10.0).self_end(), (0.0, 0.0));
    let filling = t.leaf(Style::default().fill(), (0.0, 0.0));
    t.close();
    t.layout();
    // As large as the largest child plus padding.
    assert_eq!(rect(&t, root), (0.0, 0.0, 120.0, 80.0));
    assert_eq!(rect(&t, big), (10.0, 10.0, 100.0, 60.0));
    assert_eq!(rect(&t, corner), (90.0, 10.0, 20.0, 10.0));
    assert_eq!(rect(&t, middle), (40.0, 30.0, 40.0, 20.0));
    assert_eq!(rect(&t, bottom), (10.0, 60.0, 30.0, 10.0));
    assert_eq!(rect(&t, filling), (10.0, 10.0, 100.0, 60.0));
}

#[test]
fn a_stack_aligns_children_by_its_own_alignment_unless_they_set_theirs() {
    let mut t = Tree::default();
    t.open(Style::stack().w(100.0).h(100.0).center());
    let centered = t.leaf(fixed(20.0, 20.0), (0.0, 0.0));
    let own = t.leaf(
        fixed(20.0, 20.0).self_end().justify_self_start(),
        (0.0, 0.0),
    );
    t.close();
    t.layout();
    assert_eq!(rect(&t, centered), (40.0, 40.0, 20.0, 20.0));
    assert_eq!(rect(&t, own), (0.0, 80.0, 20.0, 20.0));
}

#[test]
fn a_child_overrides_the_cross_alignment_of_its_container() {
    let mut t = Tree::default();
    t.open(Style::row().h(60.0).items_start());
    let top = t.leaf(fixed(10.0, 20.0), (0.0, 0.0));
    let middle = t.leaf(fixed(10.0, 20.0).self_center(), (0.0, 0.0));
    let bottom = t.leaf(fixed(10.0, 20.0).self_end(), (0.0, 0.0));
    let tall = t.leaf(Style::default().w(10.0).self_stretch(), (0.0, 5.0));
    t.close();
    t.open(Style::column().w(80.0));
    let left = t.leaf(fixed(10.0, 10.0), (0.0, 0.0));
    let right = t.leaf(fixed(10.0, 10.0).self_end(), (0.0, 0.0));
    let wide = t.leaf(Style::default().h(10.0).self_stretch(), (5.0, 0.0));
    t.close();
    t.layout();
    assert_eq!(
        (rect(&t, top).1, rect(&t, middle).1, rect(&t, bottom).1),
        (0.0, 20.0, 40.0)
    );
    assert_eq!(rect(&t, tall), (30.0, 0.0, 10.0, 60.0));
    assert_eq!((rect(&t, left).0, rect(&t, right).0), (0.0, 70.0));
    assert_eq!(rect(&t, wide).2, 80.0);
}

#[test]
fn baselines_of_text_in_a_row_meet_on_one_line() {
    let mut t = Tree::default();
    let row = t.open(Style::row().items_baseline().gap(4.0));
    // Heights 30 and 15, baselines 24 and 12.
    let big = text(&mut t, 40.0, 30.0, 24.0);
    let small = text(&mut t, 20.0, 15.0, 12.0);
    // Padding pushes the baseline down.
    let boxed = t.open(Style::row().p(5.0));
    text(&mut t, 20.0, 15.0, 12.0);
    t.close();
    // Textless: bottom on the baseline.
    let icon = t.leaf(fixed(10.0, 10.0), (0.0, 0.0));
    // Own alignment still applies.
    let top = t.leaf(fixed(10.0, 10.0).self_start(), (0.0, 0.0));
    t.close();
    t.layout();
    assert_eq!(rect(&t, big).1, 0.0);
    assert_eq!(rect(&t, small).1, 12.0, "24 - 12");
    assert_eq!(rect(&t, boxed).1, 7.0, "24 - (5 + 12)");
    assert_eq!(rect(&t, icon).1, 14.0, "24 - 10");
    assert_eq!(rect(&t, top).1, 0.0);
    // 24 above the baseline plus the deepest below (boxed: 25 - 17 = 8).
    assert_eq!(rect(&t, row).3, 32.0);
}

#[test]
fn a_column_inside_a_baseline_row_uses_its_first_line() {
    let mut t = Tree::default();
    t.open(Style::row().items_baseline());
    let label = text(&mut t, 30.0, 20.0, 16.0);
    let lines = t.open(Style::column().gap(2.0));
    text(&mut t, 30.0, 30.0, 24.0);
    text(&mut t, 30.0, 30.0, 24.0);
    t.close();
    t.close();
    t.layout();
    assert_eq!((rect(&t, label).1, rect(&t, lines).1), (8.0, 0.0));
}

#[test]
fn free_space_is_spread_around_or_evenly() {
    let mut t = Tree::default();
    t.open(Style::row().w(100.0).justify_around());
    let a: Vec<u32> = (0..2).map(|_| t.leaf(fixed(20.0, 10.0), (0.0, 0.0))).collect();
    t.close();
    t.open(Style::row().w(100.0).justify_evenly());
    let e: Vec<u32> = (0..2).map(|_| t.leaf(fixed(20.0, 10.0), (0.0, 0.0))).collect();
    t.close();
    t.layout();
    // 60 free: 15 on each side.
    assert_eq!((rect(&t, a[0]).0, rect(&t, a[1]).0), (15.0, 65.0));
    // 60 free: three gaps of 20.
    assert_eq!((rect(&t, e[0]).0, rect(&t, e[1]).0), (20.0, 60.0));
}

#[test]
fn an_aspect_ratio_sets_the_height_from_the_width_or_the_width_from_a_fixed_height() {
    let mut t = Tree::default();
    t.open(Style::column().w(160.0));
    let video = t.leaf(
        Style::default().w_fill().aspect_ratio(16.0 / 9.0),
        (0.0, 0.0),
    );
    let square = t.leaf(Style::default().w(40.0).aspect_ratio(1.0), (0.0, 0.0));
    let by_height = t.leaf(Style::default().h(30.0).aspect_ratio(2.0), (0.0, 0.0));
    // Ignored with a fixed height or a ratio that is not positive.
    let fixed_both = t.leaf(fixed(50.0, 10.0).aspect_ratio(1.0), (0.0, 0.0));
    let ignored = t.leaf(Style::default().w(40.0).aspect_ratio(0.0), (0.0, 7.0));
    t.close();
    t.layout();
    assert_eq!(rect(&t, video), (0.0, 0.0, 160.0, 90.0));
    assert_eq!(rect(&t, square), (0.0, 90.0, 40.0, 40.0));
    assert_eq!(rect(&t, by_height), (0.0, 130.0, 60.0, 30.0));
    assert_eq!(rect(&t, fixed_both), (0.0, 160.0, 50.0, 10.0));
    assert_eq!(rect(&t, ignored).3, 7.0);
}

#[test]
fn horizontal_and_vertical_gaps_can_differ() {
    let mut t = Tree::default();
    // Column gap 4, line gap 10.
    t.open(Style::row().flex_wrap().w(50.0).gap(4.0).gap_y(10.0).items_start());
    let cells: Vec<u32> = (0..3).map(|_| t.leaf(fixed(20.0, 10.0), (0.0, 0.0))).collect();
    t.close();
    // Columns use the vertical gap, rows the horizontal.
    let column = t.open(Style::column().gap(2.0).gap_y(6.0));
    t.leaf(fixed(10.0, 10.0), (0.0, 0.0));
    t.leaf(fixed(10.0, 10.0), (0.0, 0.0));
    t.close();
    let row = t.open(Style::row().gap(2.0).gap_x(7.0).gap_y(99.0));
    t.leaf(fixed(10.0, 10.0), (0.0, 0.0));
    t.leaf(fixed(10.0, 10.0), (0.0, 0.0));
    t.close();
    t.layout();
    assert_eq!(rect(&t, cells[1]).0, 24.0);
    assert_eq!((rect(&t, cells[2]).0, rect(&t, cells[2]).1), (0.0, 20.0));
    assert_eq!(rect(&t, column).3, 26.0);
    assert_eq!(rect(&t, row).2, 27.0);
}

#[test]
fn a_line_break_ends_the_line_and_what_grows_takes_only_its_rest() {
    let mut t = Tree::default();
    t.open(Style::row().flex_wrap().w(100.0).gap(8.0).justify_start().items_start());
    t.leaf(fixed(40.0, 10.0), (0.0, 0.0));
    let grow = t.leaf(
        Style::default().w(Sizing::Grow(1.0)).h(Sizing::Fixed(10.0)),
        (0.0, 0.0),
    );
    let line_break = t.leaf(Style::default().absolute(), (0.0, 0.0));
    t.nodes[line_break as usize].breaks = true;
    let next = t.leaf(
        Style::default().w(Sizing::Grow(1.0)).h(Sizing::Fixed(10.0)),
        (0.0, 0.0),
    );
    t.close();
    t.layout();
    assert_eq!(rect(&t, grow).2, 52.0);
    // The next line is a height and a gap down, as when a line wraps by itself, and has its own room.
    assert_eq!(rect(&t, next), (0.0, 18.0, 100.0, 10.0));
}

#[test]
fn lower_priorities_give_way_first_when_a_row_does_not_fit() {
    // Three texts of width 100 and minimum 20 in 200: 100 to give up.
    let build = |priorities: [f32; 3]| {
        let mut t = Tree::default();
        t.open(Style::row().w(200.0));
        let leaves: Vec<u32> = priorities
            .iter()
            .map(|&p| t.wrap_leaf(Style::default().layout_priority(p), (100.0, 10.0), 20.0))
            .collect();
        t.close();
        t.layout();
        leaves.iter().map(|&l| rect(&t, l).2).collect::<Vec<f32>>()
    };
    // Equal priorities shrink together.
    let equal = build([0.0, 0.0, 0.0]);
    assert!(
        equal.iter().all(|w| (w - 200.0 / 3.0).abs() < 0.01),
        "{equal:?}"
    );
    // The others give 50 each.
    assert_eq!(build([1.0, 0.0, 0.0]), [100.0, 50.0, 50.0]);
    // The higher level shrinks only after the lower is at its minimum.
    assert_eq!(build([1.0, 1.0, 0.0]), [90.0, 90.0, 20.0]);
    // The negative one gives 80 first; the others split 20.
    assert_eq!(build([0.0, -1.0, 0.0]), [90.0, 20.0, 90.0]);
}

#[test]
fn a_grid_with_fixed_columns_places_spans_and_wraps_them() {
    let mut t = Tree::default();
    // Width 320, 3 columns, gap 10: columns of 100.
    let grid = t.open(Style::grid_cols(3).w(320.0).gap(10.0));
    let wide = t.leaf(Style::default().col_span(2), (10.0, 20.0));
    let one = t.leaf(Style::default(), (10.0, 20.0));
    // One column left is too few for a span of two.
    let a = t.leaf(Style::default(), (10.0, 20.0));
    let b = t.leaf(Style::default(), (10.0, 20.0));
    let wrapped = t.leaf(Style::default().col_span(2), (10.0, 30.0));
    // The span is capped at the column count.
    let whole = t.leaf(Style::default().col_span(9), (10.0, 20.0));
    t.close();
    t.layout();
    assert_eq!(rect(&t, wide), (0.0, 0.0, 210.0, 20.0));
    assert_eq!(rect(&t, one), (220.0, 0.0, 100.0, 20.0));
    assert_eq!(
        (rect(&t, a), rect(&t, b).0),
        ((0.0, 30.0, 100.0, 20.0), 110.0)
    );
    assert_eq!(rect(&t, wrapped), (0.0, 60.0, 210.0, 30.0));
    assert_eq!(rect(&t, whole), (0.0, 100.0, 320.0, 20.0));
    assert_eq!(rect(&t, grid).3, 120.0);
}

#[test]
fn an_offset_moves_an_element_without_moving_its_neighbors() {
    let mut t = Tree::default();
    let row = t.open(Style::row().items_start());
    let a = t.leaf(fixed(20.0, 10.0), (0.0, 0.0));
    let moved = t.open(fixed(20.0, 10.0).offset(5.0, -3.0));
    let inside = t.leaf(fixed(4.0, 4.0), (0.0, 0.0));
    t.close();
    let c = t.leaf(fixed(20.0, 10.0), (0.0, 0.0));
    t.close();
    t.layout();
    assert_eq!(rect(&t, row), (0.0, 0.0, 60.0, 10.0));
    assert_eq!((rect(&t, a).0, rect(&t, c).0), (0.0, 40.0));
    assert_eq!(rect(&t, moved), (25.0, -3.0, 20.0, 10.0));
    // Content moves along.
    assert_eq!((rect(&t, inside).0, rect(&t, inside).1), (25.0, -3.0));
}

#[test]
fn stretch_fills_the_height_of_each_line_in_wrapping_rows_and_grids() {
    for container in [
        Style::row().flex_wrap().w(100.0).gap(10.0),
        Style::grid_cols(2).w(100.0).gap(10.0),
    ] {
        let mut t = Tree::default();
        t.open(container.items_stretch());
        let tall = t.leaf(Style::default().w(45.0), (45.0, 30.0));
        let short = t.leaf(Style::default().w(45.0), (45.0, 10.0));
        // The second line has its own height; a stretched container passes it to its children.
        let own = t.leaf(Style::default().w(45.0).self_start(), (45.0, 25.0));
        let boxed = t.open(Style::column().w(45.0).items_start());
        let inside = t.leaf(Style::default().h_fill(), (10.0, 5.0));
        t.close();
        t.close();
        t.layout();
        assert_eq!((rect(&t, tall).3, rect(&t, short).3), (30.0, 30.0));
        assert_eq!(rect(&t, own).3, 25.0);
        assert_eq!((rect(&t, boxed).3, rect(&t, inside).3), (25.0, 25.0));
    }
    // self_stretch alone, and a fixed height is kept.
    let mut t = Tree::default();
    t.open(Style::grid_cols(3).w(300.0).items_start());
    let tall = t.leaf(Style::default(), (10.0, 40.0));
    let stretched = t.leaf(Style::default().self_stretch(), (10.0, 10.0));
    let fixed_height = t.leaf(Style::default().h(15.0).self_stretch(), (10.0, 10.0));
    t.close();
    t.layout();
    assert_eq!(rect(&t, tall).3, 40.0);
    assert_eq!(rect(&t, stretched).3, 40.0);
    assert_eq!(rect(&t, fixed_height).3, 15.0);
}

#[test]
fn margins_add_space_around_a_child() {
    let mut t = Tree::default();
    t.open(Style::column().w(100.0).items_start());
    let row = t.open(Style::row().items_start());
    let a = t.leaf(fixed(20.0, 10.0).m(5.0), (0.0, 0.0));
    let b = t.leaf(fixed(10.0, 10.0).mx(3.0), (0.0, 0.0));
    t.close();
    let fill = t.leaf(
        Style::default().w_fill().h(Sizing::Fixed(5.0)).mx(10.0),
        (0.0, 0.0),
    );
    t.layout();
    assert_eq!(rect(&t, row), (0.0, 0.0, 46.0, 20.0));
    assert_eq!(rect(&t, a), (5.0, 5.0, 20.0, 10.0));
    assert_eq!(rect(&t, b), (33.0, 0.0, 10.0, 10.0));
    // A filling child fills what its margins leave.
    assert_eq!(rect(&t, fill), (10.0, 20.0, 80.0, 5.0));
}

#[test]
fn absolute_children_take_no_space_and_sit_by_their_insets() {
    let mut t = Tree::default();
    let root = t.open(Style::row().p(10.0).items_start());
    let a = t.leaf(fixed(20.0, 20.0), (0.0, 0.0));
    let badge = t.leaf(
        fixed(10.0, 10.0).absolute().top(-4.0).right(-4.0),
        (0.0, 0.0),
    );
    let cover = t.leaf(Style::default().absolute().inset(0.0), (0.0, 0.0));
    let centered = t.leaf(
        fixed(10.0, 10.0).absolute().justify_self_center().self_center(),
        (0.0, 0.0),
    );
    let b = t.leaf(fixed(20.0, 20.0), (0.0, 0.0));
    t.layout();
    assert_eq!(rect(&t, root), (0.0, 0.0, 60.0, 40.0));
    assert_eq!(rect(&t, a), (10.0, 10.0, 20.0, 20.0));
    assert_eq!(rect(&t, b), (30.0, 10.0, 20.0, 20.0));
    assert_eq!(rect(&t, badge), (54.0, -4.0, 10.0, 10.0));
    // Set against both edges, it stretches between them; set against none, it aligns.
    assert_eq!(rect(&t, cover), (0.0, 0.0, 60.0, 40.0));
    assert_eq!(rect(&t, centered), (25.0, 15.0, 10.0, 10.0));
}

#[test]
fn scaled_and_translated_containers_size_and_transform_their_children() {
    let mut t = Tree::default();
    let root = t.open(Style::column().w(400.0).h(300.0).items_start());
    // Content-sized scaled row: two 40x20 children with gap 10 -> 90x20 local, 45x10 in parent.
    let fit_box = t.open(Style::row().gap(10.0).p(5.0));
    t.set_child_transform(
        fit_box,
        Transform {
            scale: 0.5,
            x: 12.0,
            y: -4.0,
        },
    );
    let a = t.leaf(fixed(40.0, 20.0), (0.0, 0.0));
    let b = t.leaf(fixed(40.0, 20.0), (0.0, 0.0));
    // Absolute children are placed against the container's own box, padding excluded and
    // `translate` included, although the box itself is not transformed.
    let badge = t.leaf(
        fixed(10.0, 10.0).absolute().right(0.0).bottom(0.0),
        (0.0, 0.0),
    );
    t.close();

    // Fixed viewport scaled by 0.5 gives its children 2x the local room.
    let view = t.open(Style::row().w(200.0).h(100.0));
    t.set_child_transform(
        view,
        Transform {
            scale: 0.5,
            x: 20.0,
            y: 10.0,
        },
    );
    let fill = t.leaf(Style::default().w_fill().h_fill(), (0.0, 0.0));
    let abs = t.leaf(
        fixed(60.0, 30.0).absolute().left(100.0).top(40.0),
        (0.0, 0.0),
    );
    // A float inside escapes the transform and stays in window space.
    let float = t.open_float(fixed(50.0, 20.0), Place::At(10.0, 15.0));
    t.close();
    t.close();
    t.close();
    t.layout();

    assert_eq!(rect(&t, root), (0.0, 0.0, 400.0, 300.0));
    // Padding stays unscaled: 90 * 0.5 + 10 = 55 wide, 20 * 0.5 + 10 = 20 tall.
    assert_eq!(rect(&t, fit_box), (0.0, 0.0, 55.0, 20.0));
    assert_eq!(
        t.window_rect(a as usize),
        Rect::new(17.0, 1.0, 20.0, 10.0),
        "content origin (5, 5) + translate (12, -4) + local (0, 0) * 0.5"
    );
    assert_eq!(
        t.window_rect(b as usize),
        Rect::new(42.0, 1.0, 20.0, 10.0),
        "second child at local x=50 -> 17 + 25 = 42"
    );
    assert_eq!(
        t.window_rect(badge as usize),
        Rect::new(62.0, 11.0, 5.0, 5.0),
        "pinned to the box's bottom-right corner, moved by its translate"
    );

    // Viewport sits below fit_box at y=20.
    assert_eq!(rect(&t, view), (0.0, 20.0, 200.0, 100.0));
    // Filling child gets 400x200 local room, which maps back to 200x100 on screen.
    assert_eq!(rect(&t, fill), (0.0, 0.0, 400.0, 200.0));
    assert_eq!(
        t.window_rect(fill as usize),
        Rect::new(20.0, 30.0, 200.0, 100.0)
    );
    assert_eq!(
        t.window_rect(abs as usize),
        Rect::new(70.0, 50.0, 30.0, 15.0)
    );
    // Float escapes to identity transform at window coordinates.
    assert_eq!(t.transform_of(float as usize), Transform::IDENTITY);
    assert_eq!(
        t.window_rect(float as usize),
        Rect::new(10.0, 15.0, 50.0, 20.0)
    );
}

#[test]
fn nested_child_transforms_compose_and_sanitize_inputs() {
    assert_eq!(sanitize_scale(0.0), 1.0);
    assert_eq!(sanitize_scale(-2.0), 1.0);
    assert_eq!(sanitize_scale(f32::NAN), 1.0);
    assert_eq!(sanitize_scale(f32::INFINITY), 1.0);
    assert_eq!(sanitize_scale(0.001), MIN_SCALE);
    assert_eq!(sanitize_scale(100.0), MAX_SCALE);
    assert_eq!(sanitize_translate(f32::NAN), 0.0);
    assert_eq!(sanitize_translate(f32::NEG_INFINITY), 0.0);

    let mut t = Tree::default();
    t.open(Style::column().w(400.0).h(300.0).items_start());
    let outer = t.open(Style::stack().w(200.0).h(200.0));
    t.set_child_transform(
        outer,
        Transform {
            scale: 0.5,
            x: 40.0,
            y: 20.0,
        },
    );
    let inner = t.open(Style::column().absolute().left(20.0).top(10.0));
    t.set_child_transform(
        inner,
        Transform {
            scale: 2.0,
            x: 6.0,
            y: 4.0,
        },
    );
    let leaf = t.leaf(fixed(30.0, 12.0), (0.0, 0.0));
    t.close();
    t.close();
    t.close();
    t.layout();

    // Inner sits at local (20, 10) -> window (40 + 10, 20 + 5) = (50, 25).
    // Inner's translate (6, 4) in outer-local space -> window +(3, 2) -> (53, 27).
    // Effective scale is 0.5 * 2.0 = 1.0, so leaf is 30x12 at (53, 27).
    assert_eq!(
        t.window_rect(leaf as usize),
        Rect::new(53.0, 27.0, 30.0, 12.0)
    );
}
