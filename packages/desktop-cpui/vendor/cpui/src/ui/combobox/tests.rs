use super::is_han;

#[test]
fn lowercasing_preserves_each_run_of_han_ideographs() {
    for ch in (0..=0x10ffff).filter_map(char::from_u32) {
        let mut lower = ch.to_lowercase();
        let first = lower.next().unwrap();
        if is_han(ch) {
            assert_eq!(first, ch);
            assert_eq!(lower.next(), None);
        } else {
            assert!(!is_han(first) && !lower.any(is_han), "lowercase of {ch:?}");
        }
    }
}
