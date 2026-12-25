//! Fades, captured pixels for transitions, checkerboards and the background image layer.

use crate::draw::canvas::IRect;
use crate::{Color, Frame, Rect};

/// Pixels copied from a frame by [`Frame::capture`], to draw again without repainting them.
///
/// A capture of a whole window is over 10 MB on a 2× display, so it is not `Clone`.
///
/// # Examples
///
/// ```
/// # use cpui_render::{Capture, Color, Rect};
/// # cpui_render::doctest::frame(|frame| {
/// let card = Rect::new(20.0, 20.0, 160.0, 80.0);
/// frame.rounded(card, 8.0, Color::hex(0x2563eb));
/// let mut saved = Capture::default();
/// frame.capture_into(card, &mut saved);
/// assert!(saved.covers(card, frame.scale()));
/// // Later: put the card back at half opacity and 95% size.
/// frame.blend(&saved, 8.0, 0.5, 0.95);
/// # });
/// ```
pub struct Capture {
    area: IRect,
    px: Vec<u32>,
    /// Scale factor when captured; a capture is unusable after the scale changes.
    scale: f32,
}

impl Default for Capture {
    /// Creates an empty capture, to be filled by [`Frame::capture_into`].
    fn default() -> Self {
        Capture {
            area: IRect::new(0, 0, 0, 0),
            px: Vec::new(),
            scale: 0.0,
        }
    }
}

impl Capture {
    /// Returns whether the capture holds exactly `rect` (logical pixels) at scale `scale`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Capture, Rect};
    /// let empty = Capture::default();
    /// assert!(!empty.covers(Rect::new(0.0, 0.0, 10.0, 10.0), 1.0));
    /// ```
    pub fn covers(&self, rect: Rect, scale: f32) -> bool {
        self.scale == scale && self.area == rect.to_pixels(scale)
    }
}

impl std::fmt::Debug for Capture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Capture")
            .field("area", &self.area)
            .field("scale", &self.scale)
            .finish_non_exhaustive()
    }
}

impl Frame<'_> {
    /// Runs `paint` with its colors mixed toward the solid `backdrop`, keeping `amount` (0–1) of
    /// their own.
    ///
    /// Opaque colors stay opaque, so overlapping parts keep hiding each other, unlike
    /// [`Self::with_opacity`]; images fade by opacity. With a background image it falls back to
    /// [`Self::with_opacity`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let page = Color::hex(0xffffff);
    /// // A panel fading in over the page, a quarter of the way.
    /// frame.with_fade(page, 0.25, |frame| {
    ///     frame.rounded(Rect::new(20.0, 20.0, 160.0, 80.0), 8.0, Color::hex(0xf4f4f5));
    ///     frame.rect(Rect::new(20.0, 60.0, 160.0, 1.0), Color::hex(0xe4e4e7));
    /// });
    /// # });
    /// ```
    pub fn with_fade<R>(
        &mut self,
        backdrop: Color,
        amount: f32,
        paint: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if amount >= 1.0 {
            return paint(self);
        }
        if self.wall.is_some() {
            return self.with_opacity(amount, paint);
        }
        let outer = self.toward.replace((backdrop, amount.clamp(0.0, 1.0)));
        let result = paint(self);
        self.toward = outer;
        result
    }

    /// Copies the pixels now in `rect` (logical pixels, cut to the frame).
    ///
    /// Draw them back with [`Self::restore`] or [`Self::blend`]: a transition
    /// paints its content once and reuses it every frame. With damage declared, only the part
    /// inside the rectangle being redrawn is copied.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// frame.rect(Rect::new(0.0, 0.0, 100.0, 50.0), Color::hex(0x2563eb));
    /// let saved = frame.capture(Rect::new(0.0, 0.0, 100.0, 50.0));
    /// frame.restore(&saved, Color::hex(0x000000).alpha(0.3));
    /// # });
    /// ```
    pub fn capture(&mut self, rect: Rect) -> Capture {
        let mut capture = Capture::default();
        self.capture_into(rect, &mut capture);
        capture
    }

    /// Like [`Self::capture`], reusing the buffer of `capture`.
    ///
    /// Use it for captures taken every frame: allocating and freeing several megabytes each frame
    /// leaves the memory with the allocator.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Capture, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let mut saved = Capture::default();
    /// let all = frame.bounds();
    /// frame.capture_into(all, &mut saved);
    /// assert!(saved.covers(all, frame.scale()));
    /// # });
    /// ```
    pub fn capture_into(&mut self, rect: Rect, capture: &mut Capture) {
        self.flush();
        capture.area = self.canvas.copy_into(self.area(rect), &mut capture.px);
        capture.scale = self.scale;
    }

    /// Draws `capture` back where it was taken with `tint` (times the opacity) laid over it, in
    /// one pass.
    ///
    /// Restores the content beneath a dialog and darkens it at once. Does nothing after the scale
    /// factor changed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let all = frame.bounds();
    /// let page = frame.capture(all);
    /// frame.restore(&page, Color::hex(0x000000).alpha(0.4));
    /// # });
    /// ```
    pub fn restore(&mut self, capture: &Capture, tint: Color) {
        if capture.scale == self.scale {
            let tint = self.faded(tint);
            self.settle(capture.area);
            (self.canvas).paste_tinted(capture.area, &capture.px, tint.argb());
        }
    }

    /// Blends `capture` over the frame as a card with corner radius `radius` (logical pixels),
    /// scaled by `scale` about its center, at `opacity`.
    ///
    /// The whole card fades and scales as one, where [`Self::with_opacity`] fades each shape.
    /// Pixels outside its corners stay. Does nothing after the scale factor changed.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let card = Rect::new(40.0, 40.0, 160.0, 80.0);
    /// frame.rounded(card, 8.0, Color::hex(0xffffff));
    /// let saved = frame.capture(card);
    /// frame.rect(card, Color::hex(0xf4f4f5));
    /// // Zoom the card in, halfway through its transition.
    /// frame.blend(&saved, 8.0, 0.5, 0.96);
    /// # });
    /// ```
    pub fn blend(&mut self, capture: &Capture, radius: f32, opacity: f32, scale: f32) {
        if capture.scale == self.scale {
            let radius = radius * self.scale;
            self.settle(capture.area);
            let buffers = &mut self.scratch.layer;
            (self.canvas).blend_layer(capture.area, &capture.px, opacity, scale, radius, buffers);
        }
    }

    /// Fills `rect` with a checkerboard of `cell`-sized squares (logical pixels), `first` at the
    /// top left and `second` beside it, within `clip`; the backdrop of transparent images.
    ///
    /// Only the squares inside `clip` are drawn, so the cost does not grow with the rest of
    /// `rect`. Squares are at least a physical pixel wide.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui_render::{Color, Rect};
    /// # cpui_render::doctest::frame(|frame| {
    /// let squares = (Color::hex(0xffffff), Color::hex(0xe4e4e7));
    /// let clip = frame.bounds();
    /// frame.checker(Rect::new(10.0, 10.0, 120.0, 80.0), 8.0, squares, clip);
    /// # });
    /// ```
    pub fn checker(&mut self, rect: Rect, cell: f32, (first, second): (Color, Color), clip: Rect) {
        let solid = self.opacity >= 1.0 && self.toward.is_none();
        if solid && first.a >= 1.0 && second.a >= 1.0 {
            let area = self.area(rect);
            let cell = (cell * self.scale).round().max(1.0) as usize;
            let clip = self.clip(clip);
            self.settle(area.intersect(clip));
            (self.canvas).checker(area, cell, (first.argb(), second.argb()), clip);
            return;
        }
        let seen = rect.intersect(clip).intersect(self.limit_rect());
        if seen.w <= 0.0 || seen.h <= 0.0 {
            return;
        }
        // As wide as a pixel at least, as on the opaque path: smaller squares blend into one color
        // and come in any number.
        let cell = cell.max(1.0 / self.scale);
        self.rect_clipped(rect, 0.0, second, clip);
        // Rows and columns of the squares meeting `seen`, at least the one it starts in; `first`
        // where their sum is even.
        let span = |from: f32, to: f32| {
            let start = (from / cell).floor().max(0.0) as usize;
            (start, ((to / cell).ceil() as usize).max(start + 1))
        };
        let (left, right) = span(seen.x - rect.x, seen.right() - rect.x);
        let (top, bottom) = span(seen.y - rect.y, seen.bottom() - rect.y);
        for row in top..bottom {
            for col in (left + (left + row) % 2..right).step_by(2) {
                let x = rect.x + col as f32 * cell;
                let square = Rect::new(x, rect.y + row as f32 * cell, cell, cell);
                self.rect_clipped(square.intersect(rect), 0.0, first, clip);
            }
        }
    }
}

#[cfg(test)]
mod tests;
