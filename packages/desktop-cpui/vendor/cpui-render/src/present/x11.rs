//! Presents a frame to an X11 window over the wire, in bands the server accepts.
//!
//! Without MIT-SHM, `softbuffer` sends the whole frame in one `PutImage` request. A server that
//! allows small requests only, as an X11 connection forwarded over `ssh` does, truncates it: at
//! 4K that request is 32 MiB. Bands of whole rows stay under the server's limit, so the whole
//! window draws.
//!
//! Only a window whose server cannot share memory takes this path. With shared memory the pixels
//! travel in the segment and the request is small, so the surface presents as usual.

use std::os::fd::{FromRawFd, OwnedFd};

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::shm::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{
    ConnectionExt as _, CreateGCAux, Gcontext, ImageFormat, ImageOrder, Window as XWindow,
};
use x11rb::rust_connection::RustConnection;

/// Bytes a `PutImage` request takes besides the image, a whole number of four-byte words.
const HEADER: usize = 24;

/// A connection that draws the presented pixels into the window itself.
pub(crate) struct Wire {
    connection: RustConnection,
    window: XWindow,
    gc: Gcontext,
    /// Depth of the window, which every `PutImage` names.
    depth: u8,
    /// The most bytes one request may take, image included.
    limit: usize,
    /// False once drawing failed, which leaves the surface to present.
    enabled: bool,
    /// Whether the window shows the pixels of the buffer as it was last handed over.
    shows: bool,
}

impl Wire {
    /// `None` for a window that is not X11, whose server shares memory, or that cannot be drawn
    /// to over the wire.
    pub(crate) fn new(window: &Window) -> Option<Self> {
        let id = match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Xlib(handle) => XWindow::try_from(handle.window).ok()?,
            RawWindowHandle::Xcb(handle) => handle.window.get(),
            _ => return None,
        };
        let (connection, _) = RustConnection::connect(None).ok()?;
        if shares_memory(&connection) {
            return None;
        }
        let setup = connection.setup();
        // A pixel travels as a `u32` of the host's byte order, which the server has to read.
        let lsb_first = setup.image_byte_order == ImageOrder::LSB_FIRST;
        if lsb_first != cfg!(target_endian = "little") {
            return None;
        }
        let depth = connection.get_geometry(id).ok()?.reply().ok()?.depth;
        // A pixel travels as a `u32`; the window's depth must have a format the server reads so.
        let pixel = setup
            .pixmap_formats
            .iter()
            .any(|format| format.depth == depth && format.bits_per_pixel == 32);
        if !pixel {
            return None;
        }
        let gc = connection.generate_id().ok()?;
        let aux = CreateGCAux::new().graphics_exposures(0);
        connection.create_gc(gc, id, &aux).ok()?;
        Some(Self {
            limit: connection.maximum_request_bytes(),
            connection,
            window: id,
            gc,
            depth,
            enabled: true,
            shows: false,
        })
    }

    /// Whether the window shows the buffer's pixels as this last drew them, which lets the next
    /// frame paint only what changed.
    pub(crate) fn holds(&self) -> bool {
        self.shows
    }

    /// Forgets the frame it drew, for a buffer whose pixels were replaced.
    pub(crate) fn forget(&mut self) {
        self.shows = false;
    }

    /// Draws `pixels`, a `width` by `height` frame, into the window; false when the surface
    /// should present instead, either because the frame fits in one request or because drawing
    /// failed, which stops this path for good.
    pub(crate) fn present(&mut self, pixels: &[u32], width: u32, height: u32) -> bool {
        self.shows = false;
        // A `PutImage` names the width in a `u16` and the row of a band in an `i16`.
        if !self.enabled || width == 0 || width > u16::MAX.into() || height > i16::MAX as u32 {
            return false;
        }
        let (width_u16, width) = (width as u16, width as usize);
        let height = height as usize;
        let stride = width * 4;
        let rows = band_rows(self.limit, stride);
        if rows == 0 {
            self.enabled = false;
            return false;
        }
        if rows >= height {
            return false;
        }
        let data = bytes(pixels);
        for top in (0..height).step_by(rows) {
            let band = rows.min(height - top);
            let sent = self.connection.put_image(
                ImageFormat::Z_PIXMAP,
                self.window,
                self.gc,
                width_u16,
                band as u16,
                0,
                top as i16,
                0,
                self.depth,
                &data[top * stride..(top + band) * stride],
            );
            // Flushing a band as it goes keeps a slow link from buffering the whole frame, and lets
            // the server draw the top of it while the rest still travels.
            if sent.is_err() || self.connection.flush().is_err() {
                self.enabled = false;
                return false;
            }
        }
        self.shows = true;
        true
    }
}

impl Drop for Wire {
    fn drop(&mut self) {
        let _ = self.connection.free_gc(self.gc);
        let _ = self.connection.flush();
    }
}

/// Whole rows of `stride` bytes that fit in one request of up to `limit` bytes, header included;
/// 0 when not even one does.
fn band_rows(limit: usize, stride: usize) -> usize {
    limit.saturating_sub(HEADER) / stride
}

/// `pixels` as the bytes the server reads, [`Wire::new`] having checked the order.
#[allow(unsafe_code)]
fn bytes(pixels: &[u32]) -> &[u8] {
    // SAFETY: every byte of a `u32` is a valid `u8`, and the slice borrows `pixels`.
    unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast(), pixels.len() * 4) }
}

/// Whether the server shares memory, which `softbuffer` needs to hand over a request holding no
/// pixels.
///
/// Some servers advertise `MIT-SHM` and fail to attach a segment, as forwarded X11 does, so one
/// is attached and detached to tell. Without a way to tell, the surface keeps presenting.
fn shares_memory(connection: &RustConnection) -> bool {
    let known = connection.extension_information(shm::X11_EXTENSION_NAME).ok().flatten();
    if known.is_none() {
        return false;
    }
    let Some(fd) = memfd() else {
        return true;
    };
    let Ok(segment) = connection.generate_id() else {
        return true;
    };
    let Ok(attach) = connection.shm_attach_fd(segment, fd, false) else {
        return true;
    };
    let detach = connection.shm_detach(segment);
    attach.check().is_ok_and(|()| detach.is_ok_and(|detach| detach.check().is_ok()))
}

/// A 4 KiB empty file to attach: a segment of no length cannot be mapped.
fn memfd() -> Option<OwnedFd> {
    #[allow(unsafe_code)]
    // SAFETY: the name is NUL-terminated, and `MFD_CLOEXEC` is a valid flag.
    let fd = unsafe { libc::memfd_create(c"cpui-shm-check".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    #[allow(unsafe_code)]
    // SAFETY: `memfd_create` returned a descriptor that this call now owns.
    let file = unsafe { std::fs::File::from_raw_fd(fd) };
    file.set_len(4096).ok()?;
    Some(file.into())
}

#[cfg(test)]
mod tests {
    use super::{HEADER, band_rows};

    #[test]
    fn a_4k_frame_is_split_into_bands_that_fit_one_request() {
        let (limit, stride, height) = (16_777_212, 3840 * 4, 2106_usize);
        let rows = band_rows(limit, stride);
        assert_eq!(rows, 1092);
        assert!(HEADER + rows * stride <= limit, "a band fits the request");
        assert_eq!(height.div_ceil(rows), 2, "a 4K frame goes in two bands");
        assert_eq!(
            band_rows(HEADER, stride),
            0,
            "a limit under one row fits none"
        );
    }
}
