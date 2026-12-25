//! Presentation through a window buffer, released after [`RELEASE_IDLE`].
//!
//! The window system has its own copy after presenting (on Windows once GDI finishes, see
//! `flush_copies`), except on Wayland, which may read the buffer until `wl_buffer.release`.
//!
//! Only the painted rectangles are handed over where the system keeps the rest of the window: on
//! Windows, whose compositor keeps covered parts, and on Wayland. Windows still presents everything
//! when it has marked part of the window for repainting, such as after its compositor restarts.
//! An X server without a compositor drops covered parts and asks for a redraw without saying
//! where, so X11 hands over the whole window. Without shared memory it does so in bands that a
//! server limiting request size accepts, see [`Wire`].
//!
//! A window that keeps alpha is presented as it is on X11, whose buffer has an alpha channel
//! when the window's visual does. On Windows it goes through [`Layered`] instead. On Linux
//! Wayland, [`WaylandShm`] presents both opaque and alpha frames as `wl_shm` buffers with aligned
//! rows, avoiding `softbuffer`'s tight stride and stale buffer age after a resize.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::Instant;
use crate::draw::canvas::{Canvas, IRect};
#[cfg(windows)]
use crate::present::layered::Layered;
#[cfg(target_os = "linux")]
use crate::present::wayland::WaylandShm;
#[cfg(target_os = "linux")]
use crate::present::x11::Wire;
use crate::region::{self, Region};

/// Idle time before releasing the buffer; longer than the caret blink.
const RELEASE_IDLE: Duration = Duration::from_secs(2);

pub(crate) struct Presenter {
    context: softbuffer::Context<Arc<Window>>,
    window: Arc<Window>,
    /// `0xAARRGGBB` pixels; `None` once released.
    surface: Option<softbuffer::Surface<Arc<Window>, Arc<Window>>>,
    /// At least 1, in physical pixels.
    width: u32,
    /// At least 1, in physical pixels.
    height: u32,
    /// `None` when released or never presented.
    presented: Option<Instant>,
    /// False on Wayland.
    releasable: bool,
    /// Whether the system keeps what is not presented; false on X11.
    partial: bool,
    /// Whether a window created for it shows the alpha of its frames: on X11, Wayland and Windows.
    alpha: bool,
    /// True when presenting on Wayland.
    #[cfg(target_os = "linux")]
    is_wayland: bool,
    /// Presents instead of the surface while the window keeps alpha on Windows.
    #[cfg(windows)]
    layered: Option<Layered>,
    /// Presents Wayland frames through `wl_shm` buffers instead of `softbuffer`.
    #[cfg(target_os = "linux")]
    wayland: Option<WaylandShm>,
    /// Draws the frame into an X11 window that shares no memory, in bands of rows.
    #[cfg(target_os = "linux")]
    wire: Option<Wire>,
}

impl Presenter {
    /// # Errors
    ///
    /// Fails if the `softbuffer` context or the surface it presents through cannot be created.
    pub(crate) fn new(window: &Arc<Window>) -> Result<Self, String> {
        let raw = window.window_handle().map(|handle| handle.as_raw());
        let wayland = matches!(raw, Ok(RawWindowHandle::Wayland(_)));
        let x11 = matches!(raw, Ok(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)));
        let context = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
        let surface = if cfg!(target_os = "linux") && wayland {
            None
        } else {
            Some(softbuffer::Surface::new(&context, window.clone()).map_err(|e| e.to_string())?)
        };
        let mut presenter = Self {
            context,
            window: window.clone(),
            surface,
            width: 0,
            height: 0,
            presented: None,
            releasable: !wayland,
            partial: !x11,
            alpha: x11 || (cfg!(target_os = "linux") && wayland) || cfg!(windows),
            #[cfg(target_os = "linux")]
            is_wayland: wayland,
            #[cfg(windows)]
            layered: None,
            #[cfg(target_os = "linux")]
            wayland: None,
            #[cfg(target_os = "linux")]
            wire: Wire::new(window),
        };
        let size = super::surface_size(window);
        presenter.resize(size.width, size.height, window.scale_factor());
        #[cfg(target_os = "linux")]
        if presenter.is_wayland {
            presenter.wayland =
                WaylandShm::new(&presenter.window, presenter.width, presenter.height);
        }
        Ok(presenter)
    }

    /// Sizes below 1 become 1. A released surface picks the size up when rebuilt.
    pub(crate) fn resize(&mut self, width: u32, height: u32, _scale: f64) {
        let (width, height) = (width.max(1), height.max(1));
        if (self.width, self.height) != (width, height) {
            // What the window shows is no longer the frame presented at the old size.
            self.presented = None;
            #[cfg(target_os = "linux")]
            if let Some(wire) = &mut self.wire {
                wire.forget();
            }
        }
        self.width = width;
        self.height = height;
        #[cfg(windows)]
        if let Some(layered) = &mut self.layered {
            layered.resize(self.width, self.height);
        }
        #[cfg(target_os = "linux")]
        if let Some(wayland) = &mut self.wayland {
            wayland.resize(self.width, self.height);
        }
        if let Some(surface) = &mut self.surface {
            let _ = surface.resize(nonzero(self.width), nonzero(self.height));
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Draws into a window buffer and presents it.
    ///
    /// The second argument of `paint` is the buffer's age, `None` if unknown; it returns the
    /// painted region, `None` for all of it. Always returns `true`, except when Wayland has no
    /// buffer free for this frame.
    pub(crate) fn frame(
        &mut self,
        paint: impl FnOnce(Canvas<'_>, Option<u32>) -> Option<Region>,
    ) -> bool {
        #[cfg(windows)]
        if let Some(layered) = &mut self.layered {
            return layered.frame(paint);
        }
        #[cfg(target_os = "linux")]
        if let Some(wayland) = &mut self.wayland {
            let presented = wayland.frame(paint);
            if presented {
                self.presented = Some(Instant::now());
            }
            return presented;
        }
        let (width, height) = (self.width as usize, self.height as usize);
        if self.surface.is_none() {
            let Ok(mut surface) = softbuffer::Surface::new(&self.context, self.window.clone())
            else {
                return true;
            };
            let _ = surface.resize(nonzero(self.width), nonzero(self.height));
            self.surface = Some(surface);
            #[cfg(target_os = "linux")]
            if let Some(wire) = &mut self.wire {
                wire.forget();
            }
        }
        let Some(Ok(mut buffer)) = self.surface.as_mut().map(|s| s.buffer_mut()) else {
            return true;
        };
        // A failed resize keeps the old size, which `width` would misalign: skip.
        if buffer.len() != width * height {
            return true;
        }
        let partial = self.partial && !invalidated(&self.window);
        // Buffer age; 0 means unknown. `softbuffer` does not count the frames [`Wire`] draws,
        // whose pixels stay in the buffer.
        #[cfg(target_os = "linux")]
        let held = self.wire.as_ref().is_some_and(|wire| wire.holds());
        #[cfg(not(target_os = "linux"))]
        let held = false;
        let age = u32::from(buffer.age()).max(u32::from(held));
        let painted = paint(
            Canvas::new(&mut buffer[..], width, height, width),
            (age > 0).then_some(age),
        );
        #[cfg(target_os = "linux")]
        let banded = self
            .wire
            .as_mut()
            .is_some_and(|wire| wire.present(&buffer[..], self.width, self.height));
        #[cfg(not(target_os = "linux"))]
        let banded = false;
        if !banded {
            let mut rects = [UNSET; region::MAX];
            let size = (self.width, self.height);
            let _ = match damage(painted.filter(|_| partial), size, &mut rects) {
                Some(rects) => buffer.present_with_damage(rects),
                None => buffer.present(),
            };
        }
        flush_copies();
        self.presented = Some(Instant::now());
        true
    }

    /// When to release the idle buffer; `None` if released, never presented or not releasable.
    pub(crate) fn purgeable_at(&self) -> Option<Instant> {
        let held = self.releasable && self.surface.is_some();
        self.presented.filter(|_| held).map(|at| at + RELEASE_IDLE)
    }

    /// Releases the buffer after [`RELEASE_IDLE`].
    pub(crate) fn make_idle_purgeable(&mut self) {
        if self.purgeable_at().is_some_and(|at| Instant::now() >= at) {
            self.surface = None;
            self.presented = None;
            #[cfg(target_os = "linux")]
            if let Some(wire) = &mut self.wire {
                wire.forget();
            }
        }
    }

    pub(crate) fn set_foreground(&mut self, _foreground: bool) {}

    /// Always 0: the system never reclaims these buffers.
    pub(crate) fn take_reclaimed(&mut self) -> u32 {
        0
    }

    /// Whether to keep the last frame. A system redraw of a Windows opaque window must present
    /// even if the update rect has already been cleared.
    pub(crate) fn retains(&self, #[cfg(windows)] app_frame: bool) -> bool {
        #[cfg(windows)]
        {
            if let Some(layered) = &self.layered {
                return layered.retains();
            }
            app_frame && !invalidated(&self.window)
        }
        // Where the window keeps what was presented, an unchanged frame need not be drawn again.
        // X11 may drop unmapped or covered pixels and ask for a redraw without saying where, so
        // it presents every redraw, as it did before #490.
        #[cfg(not(windows))]
        return self.partial && self.presented.is_some();
    }

    /// Shows the alpha of the frames, which are premultiplied, or not; returns whether it does.
    /// On X11 the window must have been created with a visual that has alpha.
    pub(crate) fn set_transparent(&mut self, transparent: bool) -> bool {
        let transparent = transparent && self.alpha;
        #[cfg(windows)]
        if transparent != self.layered.is_some() {
            match self.layered.take() {
                Some(layered) => layered.release(),
                None => self.layered = self.layer(),
            }
            // The surface is created again when it presents next.
            (self.surface, self.presented) = (None, None);
        }
        #[cfg(windows)]
        return self.layered.is_some();
        #[cfg(target_os = "linux")]
        if self.is_wayland {
            if let Some(wayland) = &mut self.wayland {
                wayland.set_transparent(transparent);
                return transparent;
            }
            return false;
        }
        #[cfg(not(windows))]
        transparent
    }

    /// Makes the window a layered one; `None` without a Win32 handle.
    #[cfg(windows)]
    fn layer(&self) -> Option<Layered> {
        let Ok(RawWindowHandle::Win32(handle)) = self.window.window_handle().map(|h| h.as_raw())
        else {
            return None;
        };
        Some(Layered::new(
            handle.hwnd.get() as _,
            self.width,
            self.height,
        ))
    }

    /// Presents a window that keeps alpha again after its state changed; see [`Layered`].
    pub(crate) fn restore(&mut self) {
        #[cfg(windows)]
        if let Some(layered) = &mut self.layered {
            layered.restore();
        }
    }

    /// Nothing to do; [`Self::make_idle_purgeable`] releases idle buffers.
    pub(crate) fn set_occluded(&mut self, _occluded: bool) -> bool {
        false
    }
}

/// Flushes queued GDI calls so the presenting `BitBlt` finishes before the buffer is changed.
///
/// GDI batches calls per thread, and a DIB section's pixels may only be touched after `GdiFlush`
/// (see `CreateDIBSection`).
#[cfg(windows)]
#[allow(unsafe_code)]
fn flush_copies() {
    // SAFETY: `GdiFlush` has no arguments or preconditions.
    unsafe { windows_sys::Win32::Graphics::Gdi::GdiFlush() };
}

#[cfg(not(windows))]
fn flush_copies() {}

/// Whether the system currently marks part of the window for repainting. A deferred winit redraw
/// can arrive after that mark is cleared, so an empty rect does not identify the redraw's source.
#[cfg(windows)]
#[allow(unsafe_code)]
fn invalidated(window: &Window) -> bool {
    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return false;
    };
    // SAFETY: the handle is the live window's; a null rectangle only asks whether a mark exists.
    unsafe {
        windows_sys::Win32::Graphics::Gdi::GetUpdateRect(
            handle.hwnd.get() as _,
            std::ptr::null_mut(),
            0,
        ) != 0
    }
}

#[cfg(not(windows))]
fn invalidated(_window: &Window) -> bool {
    false
}

/// A placeholder for [`damage`] to overwrite.
const UNSET: softbuffer::Rect = softbuffer::Rect {
    x: 0,
    y: 0,
    width: NonZeroU32::MIN,
    height: NonZeroU32::MIN,
};

/// The parts of a `size` buffer to present after painting `painted`, written to `out`; `None`
/// for all of it.
///
/// Nothing painted means the system asked for the frame, perhaps to restore covered parts.
fn damage(
    painted: Option<Region>,
    (width, height): (u32, u32),
    out: &mut [softbuffer::Rect; region::MAX],
) -> Option<&[softbuffer::Rect]> {
    let all = IRect::new(0, 0, width as i32, height as i32);
    let mut count = 0;
    for rect in painted?.iter().map(|rect| rect.intersect(all)) {
        if !rect.is_empty() {
            out[count] = softbuffer::Rect {
                x: rect.x0 as u32,
                y: rect.y0 as u32,
                width: nonzero(rect.width() as u32),
                height: nonzero(rect.height() as u32),
            };
            count += 1;
        }
    }
    (count > 0).then(|| &out[..count])
}

fn nonzero(value: u32) -> NonZeroU32 {
    NonZeroU32::new(value).expect("the caller guarantees a nonzero value")
}

#[cfg(test)]
mod tests;
