use cpui_render::Color;

use super::draw;

const FILL: u32 = 0xdc2626;
const INK: u32 = 0xffffff;

fn icon(text: &str) -> Vec<u32> {
    draw(text, 32, Color::hex(FILL), Color::hex(INK)).unwrap()
}

fn at(pixels: &[u32], x: usize, y: usize) -> u32 {
    pixels[y * 32 + x]
}

#[test]
fn the_badge_is_an_opaque_disc_on_a_clear_square() {
    let pixels = icon("");
    assert_eq!(pixels.len(), 32 * 32);
    for corner in [
        at(&pixels, 0, 0),
        at(&pixels, 31, 0),
        at(&pixels, 0, 31),
        at(&pixels, 31, 31),
    ] {
        assert_eq!(corner >> 24, 0, "corner {corner:08x}");
    }
    assert_eq!(at(&pixels, 16, 16), 0xff00_0000 | FILL);
    // The edge is smoothed: partly covered pixels between clear and opaque.
    assert!(pixels.iter().any(|p| (1..255).contains(&(p >> 24))));
}

#[test]
fn the_text_is_drawn_in_the_ink_color_inside_the_disc() {
    let pixels = icon("8");
    let ink = pixels.iter().filter(|&&p| p & 0x00ff_ffff == INK && p >> 24 == 255).count();
    assert!(ink > 10, "{ink} ink pixels");
    // Left and right of a narrow digit stay the fill color.
    assert_eq!(at(&pixels, 6, 16), 0xff00_0000 | FILL);
    assert_eq!(at(&pixels, 25, 16), 0xff00_0000 | FILL);
}

#[test]
fn wide_text_shrinks_to_stay_on_the_disc() {
    let pixels = icon("999+");
    let inked = |x: usize| (0..32).any(|y| at(&pixels, x, y) & 0x00ff_ffff == INK);
    assert!((8..24).any(inked));
    // Nothing outside the inscribed square: the outer columns show no text.
    assert!(!(0..3).chain(29..32).any(inked));
}
