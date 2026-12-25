//! Support for documentation examples.

use crate::{Color, Frame, Renderer};

/// Draws one frame with `paint` on a 300 × 200 offscreen canvas.
///
/// Does nothing when no font can be found.
pub fn frame(paint: impl FnOnce(&mut Frame<'_>)) {
    let Ok(mut renderer) = Renderer::offscreen(300.0, 200.0, 1.0, Color::hex(0xffffff)) else {
        return;
    };
    let mut paint = Some(paint);
    renderer.draw(|frame| {
        if let Some(paint) = paint.take() {
            paint(frame);
        }
    });
}
