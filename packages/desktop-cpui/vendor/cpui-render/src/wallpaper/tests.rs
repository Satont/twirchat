//! Tests of background images: where they show and how they fit.

use std::sync::Arc;

use crate::{Color, Frame, Rect, Renderer, Wallpaper, WallpaperFit};

fn renderer(side: f32, scale: f32, background: Color) -> Renderer {
    Renderer::offscreen(side, side, scale, background).expect("a font is installed")
}

/// Surfaces show `image × opacity + surface × (1 − opacity)`; other fills draw as usual, in a
/// surface's color too, with or without a base declaration.
#[test]
fn the_wallpaper_shows_under_surfaces_only() {
    let (bg, card, other) = (
        Color::hex(0x202020),
        Color::hex(0x404040),
        Color::hex(0x808080),
    );
    // A 2 × 2 image filling 8 × 8: red, green, blue and white quarters.
    let rgba = [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 0, 255, 255, 255, 255, 255, 255,
    ];
    let draw = |declare: bool| {
        let mut renderer = renderer(8.0, 1.0, bg);
        let image = Wallpaper::new(2, 2, &rgba, 0.5, WallpaperFit::Fill).map(Arc::new);
        renderer.set_wallpaper(image);
        assert_eq!(renderer.wallpaper().map(|w| w.size()), Some((2, 2)));
        let rects = [(Rect::new(0.0, 0.0, 4.0, 8.0), card)];
        if declare {
            renderer.base_next_frame(&rects);
        }
        renderer.draw(|frame| {
            frame.base(&rects);
            frame.rect(Rect::new(6.0, 0.0, 2.0, 2.0), other);
            // A surface in the background color again shows the image.
            frame.surface(Rect::new(4.0, 6.0, 2.0, 2.0), bg);
            // So do corners trimmed as one.
            frame.round_surface_corners(Rect::new(0.0, 0.0, 4.0, 8.0), 2.0, bg);
            // A plain fill hides it, whatever its color.
            frame.rect(Rect::new(6.0, 2.0, 2.0, 2.0), bg);
        });
        renderer.snapshot().unwrap().pixels.clone()
    };
    let image = draw(true);
    assert_eq!(image, draw(false));
    let at = |x: usize, y: usize| image[y * 8 + x] & 0xff_ffff;
    // On the card: half red or blue, half the card color.
    assert_eq!((at(2, 2), at(2, 6)), (0x9f2020, 0x20209f));
    // On the background, the refilled block included: half green or white.
    assert_eq!(
        (at(5, 2), at(7, 7), at(5, 7)),
        (0x108f10, 0x8f8f8f, 0x8f8f8f)
    );
    assert_eq!((at(6, 0), at(7, 3)), (0x808080, 0x202020));
    // The trimmed corner moves toward the image beneath the background.
    let corner = at(0, 0);
    assert!((0x8f1010..0x9f2020).contains(&corner), "{corner:06x}");

    // Opacity 1 leaves the image, 0 the surface; no channel overflows.
    for (opacity, expected) in [(1.0, 0xff0000), (0.0, 0x202020)] {
        let mut renderer = renderer(8.0, 1.0, bg);
        let image = Wallpaper::new(2, 2, &rgba, opacity, WallpaperFit::Fill).map(Arc::new);
        renderer.set_wallpaper(image);
        renderer.draw(|_| {});
        assert_eq!(renderer.snapshot().unwrap().pixels[0] & 0xff_ffff, expected);
    }

    // Removing it restores the plain color.
    let mut renderer = renderer(8.0, 1.0, bg);
    let image = Wallpaper::new(2, 2, &rgba, 0.5, WallpaperFit::Fill).map(Arc::new);
    renderer.set_wallpaper(image);
    renderer.set_wallpaper(None);
    renderer.draw(|_| {});
    let pixels = &renderer.snapshot().unwrap().pixels;
    assert!(pixels.iter().all(|p| p & 0xff_ffff == 0x202020));
}

#[test]
fn the_wallpaper_is_placed_by_its_fit() {
    let (bg, card) = (Color::hex(0x202020), Color::hex(0x404040));
    // 2 × 1, opaque: red, then blue.
    let rgba = [255, 0, 0, 255, 0, 0, 255, 255];
    let draw = |fit, scale: f32, paint: &dyn Fn(&mut Frame<'_>)| {
        let mut renderer = renderer(8.0 / scale, scale, bg);
        let image = Wallpaper::new(2, 1, &rgba, 1.0, fit).map(Arc::new);
        renderer.set_wallpaper(image);
        renderer.draw(|frame| paint(frame));
        let image = renderer.snapshot().unwrap();
        assert_eq!((image.width, image.height), (8, 8));
        image.pixels.iter().map(|p| p & 0xff_ffff).collect::<Vec<_>>()
    };
    let (red, blue) = (0xff0000, 0x0000ff);

    // Fit: scaled to 8 × 4, leaving two rows of surface above and below.
    let left = Rect::new(0.0, 0.0, 4.0, 8.0);
    let image = draw(WallpaperFit::Fit, 1.0, &|frame| {
        frame.base(&[(left, card)]);
        frame.surface(Rect::new(6.0, 0.0, 2.0, 4.0), bg);
    });
    let at = |x: usize, y: usize| image[y * 8 + x];
    assert_eq!(
        (at(0, 1), at(5, 1), at(7, 1)),
        (0x404040, 0x202020, 0x202020)
    );
    assert_eq!(
        (at(0, 2), at(3, 5), at(4, 2), at(7, 3)),
        (red, red, blue, blue)
    );
    assert_eq!((at(0, 6), at(7, 7)), (0x404040, 0x202020));

    // Stretch: fills the canvas, ignoring the aspect ratio.
    let image = draw(WallpaperFit::Stretch, 1.0, &|_| {});
    assert_eq!(
        (image[0], image[3], image[4], image[63]),
        (red, red, blue, blue)
    );

    // Tile: one image pixel per logical pixel, 2 × 2 physical pixels at scale 2.
    let image = draw(WallpaperFit::Tile, 2.0, &|_| {});
    assert_eq!(image[..8], [red, red, blue, blue, red, red, blue, blue]);
    assert_eq!(image[56..], image[..8]);

    // Fill crops the center of a wider image; floating panels never show it.
    let image = draw(WallpaperFit::Fill, 1.0, &|frame| {
        frame.surface(Rect::new(0.0, 0.0, 2.0, 2.0), bg);
        frame.rect(Rect::new(2.0, 0.0, 2.0, 2.0), bg);
    });
    assert_eq!((image[0], image[2], image[4]), (red, 0x202020, blue));
}

#[test]
fn damaged_frames_show_the_wallpaper_like_full_ones() {
    let bg = Color::hex(0x202020);
    let rgba: Vec<u8> = (0..16 * 16).flat_map(|i| [i as u8, 90, 200, 255]).collect();
    let mut renderer = renderer(16.0, 1.0, bg);
    let image = Wallpaper::new(16, 16, &rgba, 0.4, WallpaperFit::Fill).map(Arc::new);
    renderer.set_wallpaper(image);
    let paint = |frame: &mut Frame<'_>, x: f32| {
        frame.rect(Rect::new(x, 4.0, 3.0, 3.0), Color::hex(0xffffff));
    };
    renderer.draw(|frame| paint(frame, 2.0));
    renderer.damage_next_frame(Rect::new(0.0, 0.0, 8.0, 8.0));
    renderer.draw(|frame| paint(frame, 4.0));
    let partial = renderer.snapshot().unwrap().pixels.clone();

    let mut full = renderer_with(&rgba, bg);
    full.draw(|frame| paint(frame, 4.0));
    assert_eq!(partial, full.snapshot().unwrap().pixels);
}

fn renderer_with(rgba: &[u8], bg: Color) -> Renderer {
    let mut renderer = renderer(16.0, 1.0, bg);
    let image = Wallpaper::new(16, 16, rgba, 0.4, WallpaperFit::Fill).map(Arc::new);
    renderer.set_wallpaper(image);
    renderer
}
