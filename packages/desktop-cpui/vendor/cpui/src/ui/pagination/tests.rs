use super::{
    Item::{self, Gap, Page},
    page_items,
};

fn items(current: usize, pages: usize, siblings: usize) -> Vec<Item> {
    page_items(current, pages, siblings).collect()
}

#[test]
fn the_width_is_fixed_and_a_gap_hides_two_pages_or_more() {
    for pages in 1..40 {
        for siblings in 0..=5 {
            for current in 0..pages {
                let shown = items(current, pages, siblings);
                let note = format!("page {current} of {pages}, {siblings} either side: {shown:?}");
                assert_eq!(shown.len(), pages.min(siblings * 2 + 5), "{note}");
                assert_eq!(shown.first(), Some(&Page(0)), "{note}");
                assert_eq!(shown.last(), Some(&Page(pages - 1)), "{note}");
                assert!(shown.contains(&Page(current)), "{note}");
                for pair in shown.windows(3) {
                    if let [Page(before), Gap, Page(after)] = pair {
                        assert!(after - before >= 3, "{note}");
                    }
                }
                let numbers: Vec<usize> = shown
                    .iter()
                    .filter_map(|item| if let Page(n) = item { Some(*n) } else { None })
                    .collect();
                assert!(numbers.windows(2).all(|pair| pair[0] < pair[1]), "{note}");
            }
        }
    }
}
