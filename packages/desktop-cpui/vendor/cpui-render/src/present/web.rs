//! Presentation to a browser canvas with `putImageData`, sending only the painted rectangles.
//!
//! `softbuffer` converts and uploads the whole buffer on every frame, which costs more than the
//! drawing itself.

use std::sync::Arc;

use wasm_bindgen::{Clamped, JsCast};
use web_sys::{CanvasRenderingContext2d, ImageData};
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::platform::web::WindowExtWebSys;
use winit::window::Window;

use crate::Instant;
use crate::draw::canvas::{Canvas, IRect};
use crate::region::Region;

/// Largest conversion buffer kept between frames; small repaints reuse it.
const KEPT_BYTES: usize = 256 << 10;

/// Keep winit's device-pixel content box through normal pixel rounding. Device emulation can
/// report that box at the host display's density while pointer events use a different ratio.
pub(super) fn surface_size(window: &Window) -> Option<PhysicalSize<u32>> {
    let canvas = window.canvas()?;
    let style = web_sys::window()?.get_computed_style(&canvas).ok()??;
    let pixels = |property| {
        let value = style.get_property_value(property).ok()?;
        value.strip_suffix("px")?.parse::<f64>().ok()
    };
    let (mut width, mut height) = (pixels("width")?, pixels("height")?);
    if style.get_property_value("box-sizing").ok()?.trim() == "border-box" {
        width -= pixels("padding-left")?
            + pixels("padding-right")?
            + pixels("border-left-width")?
            + pixels("border-right-width")?;
        height -= pixels("padding-top")?
            + pixels("padding-bottom")?
            + pixels("border-top-width")?
            + pixels("border-bottom-width")?;
    }
    if !(width.is_finite() && height.is_finite() && width > 0.0 && height > 0.0) {
        return None;
    }
    let actual = window.inner_size();
    let expected = LogicalSize::new(width, height).to_physical::<u32>(window.scale_factor());
    let dimension = |actual: u32, expected: u32| {
        if actual.abs_diff(expected) > 1 {
            expected
        } else {
            actual
        }
    };
    Some(PhysicalSize::new(
        dimension(actual.width, expected.width),
        dimension(actual.height, expected.height),
    ))
}

pub(crate) struct Presenter {
    canvas: web_sys::HtmlCanvasElement,
    context: CanvasRenderingContext2d,
    /// `0xAARRGGBB` pixels, kept between frames.
    pixels: Vec<u32>,
    /// A painted rectangle as the RGBA bytes `ImageData` takes.
    rgba: Vec<u8>,
    /// At least 1, in physical pixels.
    width: u32,
    /// At least 1, in physical pixels.
    height: u32,
    /// Whether `pixels` holds the previous frame.
    presented: bool,
}

impl Presenter {
    /// # Errors
    ///
    /// Fails if the window has no canvas or the canvas gives no 2D context.
    pub(crate) fn new(window: &Arc<Window>) -> Result<Self, String> {
        let canvas = window.canvas().ok_or("the window has no canvas")?;
        let context = canvas
            .get_context("2d")
            .ok()
            .flatten()
            .and_then(|context| context.dyn_into::<CanvasRenderingContext2d>().ok())
            .ok_or("the canvas has no 2D context")?;
        let mut presenter = Self {
            canvas,
            context,
            pixels: Vec::new(),
            rgba: Vec::new(),
            width: 0,
            height: 0,
            presented: false,
        };
        let size = super::surface_size(window);
        presenter.resize(size.width, size.height, window.scale_factor());
        Ok(presenter)
    }

    /// Sizes below 1 become 1.
    pub(crate) fn resize(&mut self, width: u32, height: u32, _scale: f64) {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) == (self.width, self.height) {
            return;
        }
        (self.width, self.height) = (width, height);
        // Setting the size clears the canvas.
        self.canvas.set_width(width);
        self.canvas.set_height(height);
        self.pixels.clear();
        self.pixels.resize(width as usize * height as usize, 0);
        self.presented = false;
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Draws into the kept buffer and sends what `paint` reports as painted to the canvas.
    ///
    /// The second argument of `paint` is the buffer's age, `None` if unknown. Always returns
    /// `true`.
    pub(crate) fn frame(
        &mut self,
        paint: impl FnOnce(Canvas<'_>, Option<u32>) -> Option<Region>,
    ) -> bool {
        let (width, height) = (self.width as usize, self.height as usize);
        let all = IRect::new(0, 0, width as i32, height as i32);
        let age = self.presented.then_some(1);
        let painted = paint(Canvas::new(&mut self.pixels, width, height, width), age);
        let mut whole = Region::EMPTY;
        whole.add(all);
        for &rect in painted.as_ref().unwrap_or(&whole).iter() {
            self.send(rect.intersect(all));
        }
        // A whole frame's bytes would double what each canvas holds on to.
        if self.rgba.capacity() > KEPT_BYTES {
            self.rgba = Vec::new();
        }
        true
    }

    /// Sends one painted rectangle of the buffer to the canvas.
    fn send(&mut self, rect: IRect) {
        if rect.is_empty() {
            return;
        }
        let width = self.width as usize;
        let (w, h) = (rect.width(), rect.height());
        self.rgba.clear();
        self.rgba.resize(w * h * 4, 0);
        let rows = self.pixels.chunks_exact(width).skip(rect.y0 as usize);
        for (out, row) in self.rgba.chunks_exact_mut(w * 4).zip(rows) {
            let row = &row[rect.x0 as usize..rect.x1 as usize];
            for (out, &pixel) in out.as_chunks_mut::<4>().0.iter_mut().zip(row) {
                // Opaque: the canvas would otherwise blend with the page.
                let rgba = pixel.rotate_left(8).swap_bytes() | 0xff00_0000;
                *out = rgba.to_le_bytes();
            }
        }
        // The image is a view of `rgba`, read by `putImageData` before anything can move it.
        let image =
            ImageData::new_with_u8_clamped_array_and_sh(Clamped(&self.rgba), w as u32, h as u32);
        if let Ok(image) = image {
            let _ = self.context.put_image_data(&image, f64::from(rect.x0), f64::from(rect.y0));
            self.presented = true;
        }
    }

    /// Never: the buffer holds the previous frame, which partial redraws need.
    pub(crate) fn purgeable_at(&self) -> Option<Instant> {
        None
    }

    pub(crate) fn make_idle_purgeable(&mut self) {}

    pub(crate) fn set_foreground(&mut self, _foreground: bool) {}

    /// Always 0: the browser never reclaims the buffer.
    pub(crate) fn take_reclaimed(&mut self) -> u32 {
        0
    }

    /// Always false: a repaint request must present again.
    pub(crate) fn retains(&self) -> bool {
        false
    }

    /// Always false: the canvas is drawn opaque.
    pub(crate) fn set_transparent(&mut self, _transparent: bool) -> bool {
        false
    }

    pub(crate) fn restore(&mut self) {}

    pub(crate) fn set_occluded(&mut self, _occluded: bool) -> bool {
        false
    }
}
