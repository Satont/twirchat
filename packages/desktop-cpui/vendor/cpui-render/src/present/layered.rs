//! Presentation of a window that keeps per-pixel alpha on Windows.
//!
//! What a window draws with GDI has no alpha, so such a window is a layered one, which the
//! system shows from a premultiplied bitmap handed to `UpdateLayeredWindow`. The bitmap covers
//! the whole window, so the window has no decorations, and pixels that are fully transparent let
//! the pointer through to what is behind.
//!
//! winit sets the extended styles of a window anew when it is shown or its level, decorations or
//! the like change, which removes `WS_EX_LAYERED`: the style is set again before every
//! presentation and by [`Layered::restore`].

#![allow(unsafe_code)] // Win32 calls and the bitmap's memory

use std::ptr;

use windows_sys::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush,
    HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongW, GetWindowRect, SetWindowLongW, ULW_ALPHA, UpdateLayeredWindow,
    WS_EX_LAYERED,
};

use crate::draw::canvas::Canvas;
use crate::region::Region;

/// A bitmap selected into a memory device context, with its pixels.
struct Bitmap {
    dc: HDC,
    bitmap: HBITMAP,
    /// What `dc` held before, selected back before the bitmap is deleted.
    former: HGDIOBJ,
    /// `width * height` premultiplied `0xAARRGGBB` pixels, top row first, owned by `bitmap`.
    pixels: *mut u32,
    width: u32,
    height: u32,
}

impl Bitmap {
    /// `None` if the system cannot create it.
    fn new(width: u32, height: u32) -> Option<Bitmap> {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: i32::try_from(width).ok()?,
            // Negative: the first row is the top one.
            biHeight: -i32::try_from(height).ok()?,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        // SAFETY: all-zero bytes are a valid `BITMAPINFO`; the header is set next.
        let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
        info.bmiHeader = header;
        let mut pixels = ptr::null_mut();
        // SAFETY: a null device context asks for one compatible with the screen. `info` and
        // `pixels` live through the call, and no file mapping is given. Failures are checked,
        // and what was created before one is released.
        unsafe {
            let dc = CreateCompatibleDC(ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let bitmap =
                CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, ptr::null_mut(), 0);
            if bitmap.is_null() || pixels.is_null() {
                DeleteDC(dc);
                return None;
            }
            let former = SelectObject(dc, bitmap);
            Some(Bitmap {
                dc,
                bitmap,
                former,
                pixels: pixels.cast(),
                width,
                height,
            })
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: the handles were created in `new` and are released once, here; the bitmap is
        // deselected first, as a selected one cannot be deleted.
        unsafe {
            SelectObject(self.dc, self.former);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// Presents frames with alpha to the window `window`.
pub(crate) struct Layered {
    window: HWND,
    /// `None` until the first frame at a size, or when it cannot be created.
    bitmap: Option<Bitmap>,
    /// At least 1, in physical pixels.
    width: u32,
    /// At least 1, in physical pixels.
    height: u32,
    /// Whether the bitmap holds a frame, to present again in [`Self::restore`].
    drawn: bool,
}

impl Layered {
    /// Makes `window`, which must stay alive as long as the value, a layered window. It shows
    /// nothing until the first frame.
    pub(crate) fn new(window: HWND, width: u32, height: u32) -> Layered {
        let layered = Layered {
            window,
            bitmap: None,
            width: width.max(1),
            height: height.max(1),
            drawn: false,
        };
        layered.set_style(true);
        layered
    }

    /// Makes the window an ordinary one again, shown from what it draws with GDI.
    pub(crate) fn release(self) {
        self.set_style(false);
    }

    /// The window's extended styles.
    fn style(&self) -> u32 {
        // SAFETY: the window is alive, as `new` requires.
        unsafe { GetWindowLongW(self.window, GWL_EXSTYLE) as u32 }
    }

    /// Sets or removes `WS_EX_LAYERED`; returns whether that changed the style.
    fn set_style(&self, layered: bool) -> bool {
        let style = self.style();
        let wanted = match layered {
            true => style | WS_EX_LAYERED,
            false => style & !WS_EX_LAYERED,
        };
        if wanted != style {
            // SAFETY: the window is alive, as `new` requires.
            unsafe { SetWindowLongW(self.window, GWL_EXSTYLE, wanted as i32) };
        }
        wanted != style
    }

    /// Whether the system still shows the last frame: it keeps a layered window's bitmap, so
    /// an unchanged frame need not be drawn again.
    pub(crate) fn retains(&self) -> bool {
        self.drawn && self.style() & WS_EX_LAYERED != 0
    }

    /// Sizes below 1 become 1. The bitmap is made anew by the next frame.
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        let size = (width.max(1), height.max(1));
        if size != (self.width, self.height) {
            (self.width, self.height) = size;
            (self.bitmap, self.drawn) = (None, false);
        }
    }

    /// Draws into the bitmap (stride equals width) and shows it. The bitmap keeps the last frame,
    /// so it is one frame old to `paint`, unless it was made anew here. What `paint` returns is
    /// unused: the whole window is presented.
    ///
    /// Always returns `true`, even when the bitmap cannot be created, as retrying would not help.
    pub(crate) fn frame(
        &mut self,
        paint: impl FnOnce(Canvas<'_>, Option<u32>) -> Option<Region>,
    ) -> bool {
        let size = (self.width, self.height);
        let fresh = self.bitmap.as_ref().is_none_or(|bitmap| (bitmap.width, bitmap.height) != size);
        if fresh {
            self.bitmap = Bitmap::new(self.width, self.height);
        }
        let Some(bitmap) = &self.bitmap else {
            return true;
        };
        let (width, height) = (self.width as usize, self.height as usize);
        // SAFETY: the bitmap owns `width * height` pixels at `pixels`, aligned as a DIB section's
        // are, and GDI is not drawing into it: `present` flushes after its only use. `paint`
        // accepts any lifetime, so it cannot keep the slice.
        let pixels = unsafe { std::slice::from_raw_parts_mut(bitmap.pixels, width * height) };
        let age = (!fresh && self.drawn).then_some(1);
        let _ = paint(Canvas::new(pixels, width, height, width), age);
        self.drawn = true;
        self.present();
        true
    }

    /// Presents the last frame again if the window stopped being a layered one.
    pub(crate) fn restore(&mut self) {
        if self.set_style(true) && self.drawn {
            self.present();
        }
    }

    /// Hands the bitmap to the system; returns whether the system took it.
    ///
    /// Skipped while the window has another size than the bitmap, as presenting would resize the
    /// window: the frame drawn for the new size presents.
    fn present(&self) -> bool {
        let Some(bitmap) = &self.bitmap else {
            return false;
        };
        self.set_style(true);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let size = SIZE {
            cx: bitmap.width as i32,
            cy: bitmap.height as i32,
        };
        let origin = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: the window is alive, as `new` requires, and the structures live through the
        // calls. A null destination context and position keep the screen's and the window's.
        // `GdiFlush` lets the copy finish before the pixels are written again.
        unsafe {
            if GetWindowRect(self.window, &mut rect) == 0
                || (rect.right - rect.left, rect.bottom - rect.top) != (size.cx, size.cy)
            {
                return false;
            }
            let shown = UpdateLayeredWindow(
                self.window,
                ptr::null_mut(),
                ptr::null(),
                &size,
                bitmap.dc,
                &origin,
                0,
                &blend,
                ULW_ALPHA,
            );
            GdiFlush();
            shown != 0
        }
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};
    use windows_sys::w;

    use super::*;

    #[test]
    fn a_layered_window_takes_a_frame_and_restores_its_style() {
        // SAFETY: a top-level window of a system class, destroyed below.
        let window = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                ptr::null(),
                WS_POPUP,
                0,
                0,
                64,
                48,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        assert!(!window.is_null());
        let mut layered = Layered::new(window, 64, 48);
        // Half-transparent red, premultiplied.
        layered.frame(|canvas, _| {
            canvas.px.fill(0x8080_0000);
            None
        });
        assert!(layered.present(), "the system takes the bitmap");
        assert!(layered.retains());

        // The style is lost as when winit sets the styles anew, and comes back.
        assert!(layered.set_style(false));
        assert!(!layered.retains());
        layered.restore();
        assert!(!layered.set_style(true));
        // A bitmap of another size than the window is not presented.
        layered.resize(32, 32);
        layered.frame(|_, _| None);
        assert!(!layered.present());
        // SAFETY: the window was created above and is not used again.
        unsafe { DestroyWindow(window) };
    }
}
