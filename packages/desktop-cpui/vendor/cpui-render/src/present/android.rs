//! Presentation through the window's `ANativeWindow`, from a buffer kept between frames so that
//! only what changed is painted and copied. The buffer is released after [`RELEASE_IDLE`].
//!
//! Locking the window with the painted bounds lets the system copy the rest from the frame it
//! shows; it enlarges the bounds when it cannot, and what it returns is copied. A frame that paints
//! nothing, such as one the system asks for, copies the whole window, which the system waits for.

use std::mem::MaybeUninit;
use std::sync::Arc;
use std::time::Duration;

use ndk::hardware_buffer_format::HardwareBufferFormat as Format;
use ndk::native_window::{NativeWindow, Rect};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::Instant;
use crate::draw::canvas::{Canvas, IRect};
use crate::region::Region;

/// Idle time before releasing the buffer; longer than the caret blink.
const RELEASE_IDLE: Duration = Duration::from_secs(2);

pub(crate) struct Presenter {
    window: NativeWindow,
    /// `0xAARRGGBB` pixels of the last frame; empty once released.
    pixels: Vec<u32>,
    /// `pixels` holds the frame the window shows, so a frame paints only what changed.
    current: bool,
    /// At least 1, in physical pixels.
    width: u32,
    /// At least 1, in physical pixels.
    height: u32,
    /// `None` when released or never presented.
    presented: Option<Instant>,
}

impl Presenter {
    /// # Errors
    ///
    /// Fails if the window is not an Android one.
    #[allow(unsafe_code)]
    pub(crate) fn new(window: &Arc<Window>) -> Result<Self, String> {
        let raw = window.window_handle().map_err(|e| e.to_string())?.as_raw();
        let RawWindowHandle::AndroidNdk(handle) = raw else {
            return Err("not an Android window".to_owned());
        };
        // SAFETY: winit's handle points to the window's live `ANativeWindow`; this holds a
        // reference of its own, released on drop.
        let native = unsafe { NativeWindow::clone_from_ptr(handle.a_native_window.cast()) };
        let mut presenter = Self {
            window: native,
            pixels: Vec::new(),
            current: false,
            width: 1,
            height: 1,
            presented: None,
        };
        let size = super::surface_size(window);
        presenter.resize(size.width, size.height, window.scale_factor());
        Ok(presenter)
    }

    /// Sizes below 1 become 1.
    pub(crate) fn resize(&mut self, width: u32, height: u32, _scale: f64) {
        (self.width, self.height) = (width.max(1), height.max(1));
        self.current = false;
        self.configure();
    }

    /// Asks for buffers of the window's size, without alpha, or with it where that fails.
    fn configure(&self) {
        let (width, height) = (self.width as i32, self.height as i32);
        let opaque = Some(Format::R8G8B8X8_UNORM);
        if self.window.set_buffers_geometry(width, height, opaque).is_err() {
            let format = Some(Format::R8G8B8A8_UNORM);
            let _ = self.window.set_buffers_geometry(width, height, format);
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Draws into the kept buffer and copies what changed into the window.
    ///
    /// The second argument of `paint` is the buffer's age, `None` when it holds no frame; it
    /// returns the painted region, `None` for all of it. Always returns `true`, even when the
    /// window could not be locked, as retrying would not help.
    pub(crate) fn frame(
        &mut self,
        paint: impl FnOnce(Canvas<'_>, Option<u32>) -> Option<Region>,
    ) -> bool {
        let (width, height) = (self.width as usize, self.height as usize);
        if self.pixels.len() != width * height {
            self.pixels = vec![0; width * height];
            self.current = false;
        }
        let canvas = Canvas::new(&mut self.pixels, width, height, width);
        let painted = paint(canvas, self.current.then_some(1));
        let all = IRect::new(0, 0, width as i32, height as i32);
        let bounds = painted.filter(|_| self.current).and_then(|region| {
            let mut rects = region.iter().map(|r| r.intersect(all)).filter(|r| !r.is_empty());
            let first = rects.next()?;
            Some(rects.fold(first, IRect::union))
        });
        let bounds = bounds.unwrap_or(all);
        self.current = true;
        let mut dirty = Rect {
            left: bounds.x0,
            top: bounds.y0,
            right: bounds.x1,
            bottom: bounds.y1,
        };
        // Unlocked and posted when dropped.
        let Ok(mut buffer) = self.window.lock(Some(&mut dirty)) else {
            return true;
        };
        let fits = matches!(
            buffer.format(),
            Format::R8G8B8X8_UNORM | Format::R8G8B8A8_UNORM
        );
        let shown = (buffer.width(), buffer.height());
        if !fits || shown != (width, height) {
            // A buffer of the old size until the new one takes effect, or of another format:
            // the next frame paints everything.
            self.current = false;
        }
        let clamp = |v: i32, max: usize| usize::try_from(v).unwrap_or(0).min(max);
        let (copy_w, copy_h) = (width.min(shown.0), height.min(shown.1));
        let (x0, x1) = (clamp(dirty.left, copy_w), clamp(dirty.right, copy_w));
        let (y0, y1) = (clamp(dirty.top, copy_h), clamp(dirty.bottom, copy_h));
        if let Some(lines) = buffer.lines().filter(|_| fits && x0 < x1) {
            for (y, line) in lines.enumerate().take(y1).skip(y0) {
                let from = &self.pixels[y * width + x0..y * width + x1];
                let (to, _) = line[x0 * 4..x1 * 4].as_chunks_mut::<4>();
                for (to, &pixel) in to.iter_mut().zip(from) {
                    *to = rgba(pixel).map(MaybeUninit::new);
                }
            }
        }
        drop(buffer);
        if !fits {
            self.configure();
        }
        self.presented = Some(Instant::now());
        true
    }

    /// When to release the idle buffer; `None` if released or never presented.
    pub(crate) fn purgeable_at(&self) -> Option<Instant> {
        let held = !self.pixels.is_empty();
        self.presented.filter(|_| held).map(|at| at + RELEASE_IDLE)
    }

    /// Releases the buffer after [`RELEASE_IDLE`]; the next frame paints everything.
    pub(crate) fn make_idle_purgeable(&mut self) {
        if self.purgeable_at().is_some_and(|at| Instant::now() >= at) {
            (self.pixels, self.current, self.presented) = (Vec::new(), false, None);
        }
    }

    pub(crate) fn set_foreground(&mut self, _foreground: bool) {}

    /// Always 0: the system never reclaims this buffer.
    pub(crate) fn take_reclaimed(&mut self) -> u32 {
        0
    }

    /// False: a repaint request must present again, for the system to show the window.
    pub(crate) fn retains(&self) -> bool {
        false
    }

    /// False: Android windows here have no alpha.
    pub(crate) fn set_transparent(&mut self, _transparent: bool) -> bool {
        false
    }

    pub(crate) fn restore(&mut self) {}

    /// Nothing to do; [`Self::make_idle_purgeable`] releases the idle buffer.
    pub(crate) fn set_occluded(&mut self, _occluded: bool) -> bool {
        false
    }
}

/// An opaque `0xAARRGGBB` pixel as the bytes of an RGBA buffer.
fn rgba(pixel: u32) -> [u8; 4] {
    let [b, g, r, _] = pixel.to_le_bytes();
    [r, g, b, 0xff]
}
