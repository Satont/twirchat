//! The badge drawn as an icon, for systems that show the application badge as an image over its
//! taskbar button (Windows).

use cpui_render::{Color, Font, Rect, Renderer};

/// Smallest text, in pixels, before the text is cut instead.
const MIN_TEXT: f32 = 6.0;

/// Draws `text` centered on a disc of `fill` in a `size` × `size` pixel square, in `ink`, bold,
/// as straight-alpha ARGB pixels from the top left. Text too wide for the disc is made smaller.
/// `None` if no font can draw.
pub(crate) fn draw(text: &str, size: u32, fill: Color, ink: Color) -> Option<Vec<u32>> {
    let side = size as f32;
    let mut renderer = Renderer::offscreen(side, side, 1.0, Color::hex(0)).ok()?;
    let white = Color::hex(0xffffff);
    // White on black gives each pixel's coverage in any channel.
    let coverage = |renderer: &Renderer| -> Option<Vec<f32>> {
        let image = renderer.snapshot()?;
        Some(image.pixels.iter().map(|p| (p & 0xff) as f32 / 255.0).collect())
    };
    renderer.draw(|frame| frame.rounded(Rect::new(0.0, 0.0, side, side), side / 2.0, white));
    let disc = coverage(&renderer)?;
    renderer.invalidate();
    renderer.draw(|frame| {
        let bounds = frame.bounds();
        frame.rect(bounds, Color::hex(0));
        // Inside the disc's inscribed square, so corners of wide text stay on it.
        let room = side * 0.8;
        let mut font = Font::ui(side * 0.7).bold();
        let width = frame.measure(font, text);
        if width > room {
            font.size = (font.size * room / width).max(MIN_TEXT);
        }
        let width = frame.measure(font, text).min(room);
        let baseline = (side + frame.metrics(font).cap_height) / 2.0;
        frame.text(font, ((side - width) / 2.0, baseline), text, white, bounds);
    });
    let glyphs = coverage(&renderer)?;
    let channel = |from: f32, to: f32, t: f32| (from + (to - from) * t) * 255.0;
    let pixels = disc.iter().zip(&glyphs).map(|(&alpha, &t)| {
        let [a, r, g, b] = [
            alpha * 255.0,
            channel(fill.r, ink.r, t),
            channel(fill.g, ink.g, t),
            channel(fill.b, ink.b, t),
        ]
        .map(|c| c.round() as u32);
        a << 24 | r << 16 | g << 8 | b
    });
    Some(pixels.collect())
}

#[cfg(test)]
mod tests;
