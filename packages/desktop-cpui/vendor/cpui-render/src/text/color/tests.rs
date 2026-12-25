use super::glyph;

/// The straight RGBA of the pixel in column `x` and row `y`, counted down from the top.
fn pixel(image: &crate::text::glyphs::Glyph, x: usize, y: usize) -> [u8; 4] {
    let i = (y * usize::from(image.width) + x) * 4;
    [
        image.data[i],
        image.data[i + 1],
        image.data[i + 2],
        image.data[i + 3],
    ]
}

/// Layers are filled in order with their palette colors, onto a clear image as large as all of
/// them.
#[test]
fn layered_glyphs_paint_each_layer_in_its_color() {
    let font = skrifa::Font::new(crate::text::test_font::color_font(), 0).unwrap();
    // 1000 units per em at 10 pixels: B covers 0–6, C 3–9 pixels.
    let image = glyph(&font, 1, 10.0, 0.0, 0.0).expect("A is a color glyph");
    assert_eq!(
        (image.left, image.top, image.width, image.height),
        (0, 9, 9, 9)
    );
    // Rows count down from the top, 9 pixels above the baseline.
    assert_eq!(pixel(&image, 1, 7), [255, 0, 0, 255], "red alone");
    assert_eq!(pixel(&image, 7, 1), [0, 0, 255, 128], "blue alone");
    assert_eq!(pixel(&image, 4, 4), [127, 0, 128, 255], "blue over red");
    assert_eq!(pixel(&image, 1, 1), [0; 4], "clear outside the layers");
    // Glyphs without layers have no color form.
    assert!(glyph(&font, 2, 10.0, 0.0, 0.0).is_none());
}

/// A gradient fills a glyph with its first stop at one end and its last at the other, colors
/// blending in between as premultiplied.
#[test]
fn a_linear_gradient_runs_from_its_first_stop_to_its_last() {
    let font = skrifa::Font::new(crate::text::test_font::gradient_font(), 0).unwrap();
    let image = glyph(&font, 1, 10.0, 0.0, 0.0).expect("A is a version 1 glyph");
    assert_eq!((image.width, image.height), (6, 6));
    let (left, right) = (pixel(&image, 0, 3), pixel(&image, 5, 3));
    assert!(
        left[0] > 200 && left[2] < 60 && left[3] > 230,
        "red at the left: {left:?}"
    );
    assert!(
        right[2] > 180 && right[0] < 80,
        "blue at the right: {right:?}"
    );
    assert!(
        (120..160).contains(&right[3]),
        "half transparent at the right: {right:?}"
    );
}

/// A layer is put onto the one below by its mode: `SrcIn` keeps the source only where the
/// backdrop is.
#[test]
fn a_layer_takes_the_mode_it_is_composited_with() {
    let font = skrifa::Font::new(crate::text::test_font::composite_font(), 0).unwrap();
    // B covers 0–6 pixels and C 3–9, so the image is 9 across.
    let image = glyph(&font, 1, 10.0, 0.0, 0.0).expect("A is a version 1 glyph");
    assert_eq!((image.width, image.height), (9, 9));
    assert_eq!(pixel(&image, 4, 4), [0, 0, 255, 128], "blue where both are");
    assert_eq!(pixel(&image, 1, 7)[3], 0, "nothing of the backdrop alone");
    assert_eq!(pixel(&image, 7, 1)[3], 0, "nothing of the source alone");
}

/// The shapes a color line is laid along: concentric circles grow with the distance, and a repeat
/// or reflection beyond the line starts over or turns back.
#[test]
fn gradients_place_the_color_line_by_their_shape() {
    use super::gradient::{Gradient, Shape};
    use skrifa::font::glyph::color::Extend;
    use skrifa::raw::types::{Matrix, Point};

    let at = |shape, extend, x: f32, y: f32| {
        let gradient = Gradient {
            shape,
            // Black, then white.
            stops: vec![(0.0, [0.0, 0.0, 0.0, 1.0]), (1.0, [1.0, 1.0, 1.0, 1.0])],
            extend,
            inverse: Matrix {
                xx: 1.0,
                yx: 0.0,
                xy: 0.0,
                yy: 1.0,
                dx: 0.0,
                dy: 0.0,
            },
        };
        gradient.at(x, y)[0]
    };
    let origin = Point::new(0.0, 0.0);
    let radial = || Shape::Radial {
        c0: origin,
        r0: 0.0,
        c1: origin,
        r1: 10.0,
    };
    assert!((at(radial(), Extend::Pad, 5.0, 0.0) - 0.5).abs() < 1e-5);
    assert_eq!(
        at(radial(), Extend::Pad, 30.0, 0.0),
        1.0,
        "padded past the outer circle"
    );
    let line = || Shape::Linear {
        from: Point::new(0.0, 0.0),
        to: Point::new(10.0, 0.0),
    };
    assert!((at(line(), Extend::Repeat, 12.0, 0.0) - 0.2).abs() < 1e-5);
    assert!((at(line(), Extend::Reflect, 12.0, 0.0) - 0.8).abs() < 1e-5);
}

/// A sweep starts at the right and turns counterclockwise, as the font's own axes run: just above
/// the line to the right is the first stop, just below it the last.
#[test]
fn a_sweep_gradient_turns_counterclockwise_from_the_right() {
    let font = skrifa::Font::new(crate::text::test_font::sweep_font(), 0).unwrap();
    let image = glyph(&font, 1, 60.0, 0.0, 0.0).expect("A is a version 1 glyph");
    assert_eq!((image.width, image.height), (36, 36));
    let (above, below) = (pixel(&image, 30, 17), pixel(&image, 30, 19));
    assert!(
        above[0] > 200 && above[3] > 230,
        "opaque red above: {above:?}"
    );
    assert!(
        below[2] > 150 && below[3] < 160,
        "half transparent blue below: {below:?}"
    );
}
