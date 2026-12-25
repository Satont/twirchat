//! Presentation of Wayland windows through `wl_shm` buffers.
//!
//! This presenter attaches opaque `Xrgb8888` or premultiplied `Argb8888` buffers directly to the
//! window's `wl_surface` on a private Wayland event queue. Rows are padded to a multiple of 256
//! bytes: some compositor and driver paths, such as `KWin` with nouveau, read shared-memory
//! buffers at an aligned pitch and shear frames whose stride is not. It also owns buffer creation
//! and ages, so a resize never reuses an age from a buffer of a different size.
//!
//! [`softbuffer`](softbuffer) 0.4.8 presents opaque Wayland buffers with a tight row stride and
//! keeps the buffer age across a resize; this module replaces it on Wayland until an upstream
//! release does both.

// Scope: this module. Every `unsafe` block has a `// SAFETY:` comment.
#![allow(unsafe_code)]

use std::fs::File;
use std::os::fd::{AsFd, AsRawFd, FromRawFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use memmap2::MmapMut;
use wayland_backend::client::{Backend, ObjectId};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_buffer::{self, WlBuffer};
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_region::WlRegion;
use wayland_client::protocol::wl_registry::WlRegistry;
use wayland_client::protocol::wl_shm::{self, WlShm};
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use winit::window::Window;

use crate::draw::canvas::{Canvas, IRect};
use crate::region::Region;

/// Maximum number of `wl_shm` slots kept at once (triple-buffering headroom for compositors that
/// hold two buffers during resize or animation).
const MAX_SLOTS: usize = 3;

/// Row alignment in bytes. 256 covers 64-byte cache lines and is what Firefox uses for its
/// Wayland shared-memory buffers.
const STRIDE_ALIGN: usize = 256;

/// Bytes per row, rounded up to a multiple of [`STRIDE_ALIGN`].
fn row_stride(width: u32) -> Option<u32> {
    let bytes = (width as usize).checked_mul(4)?;
    let aligned = (bytes.checked_add(STRIDE_ALIGN - 1)? / STRIDE_ALIGN) * STRIDE_ALIGN;
    u32::try_from(aligned).ok()
}

/// One `wl_shm` buffer and its memory mapping.
struct Slot {
    buffer: WlBuffer,
    pool: WlShmPool,
    mmap: MmapMut,
    _file: File,
    width: u32,
    height: u32,
    /// Bytes per row, padded to [`STRIDE_ALIGN`].
    stride: u32,
    format: wl_shm::Format,
    /// `true` between `wl_surface.commit` and `wl_buffer.release`.
    busy: Arc<AtomicBool>,
    /// Frames elapsed since this slot was last presented (`0` = fresh / unknown).
    age: u32,
}

impl Slot {
    fn new(
        shm: &WlShm,
        qh: &QueueHandle<State>,
        width: u32,
        height: u32,
        format: wl_shm::Format,
    ) -> Option<Self> {
        let stride = row_stride(width)?;
        let size = (stride as usize).checked_mul(height as usize)?;
        let size_i32 = i32::try_from(size).ok()?;
        let width_i32 = i32::try_from(width).ok()?;
        let height_i32 = i32::try_from(height).ok()?;
        let stride_i32 = i32::try_from(stride).ok()?;

        let file = create_shm_file(size as u64)?;
        // SAFETY: `file` is a newly created private anonymous memfd sized to `size` bytes; no
        // other process mutates it while we write, and the Wayland compositor only reads it after
        // `wl_surface.commit` until `wl_buffer.release` clears `busy`.
        let mmap = unsafe { MmapMut::map_mut(&file) }.ok()?;
        let pool = shm.create_pool(file.as_fd(), size_i32, qh, ());
        let busy = Arc::new(AtomicBool::new(false));
        let buffer = pool.create_buffer(
            0,
            width_i32,
            height_i32,
            stride_i32,
            format,
            qh,
            busy.clone(),
        );
        Some(Self {
            buffer,
            pool,
            mmap,
            _file: file,
            width,
            height,
            stride,
            format,
            busy,
            age: 0,
        })
    }

    fn fits(&self, width: u32, height: u32, format: wl_shm::Format) -> bool {
        self.width == width && self.height == height && self.format == format
    }

    fn stride_pixels(&self) -> usize {
        self.stride as usize / 4
    }

    fn pixels_mut(&mut self) -> &mut [u32] {
        let len = self.stride_pixels() * (self.height as usize);
        let ptr = self.mmap.as_mut_ptr().cast::<u32>();
        debug_assert!(ptr.is_aligned());
        debug_assert!(self.mmap.len() >= len * size_of::<u32>());
        // SAFETY: `mmap` is page-aligned (thus 4-byte aligned for `u32`), has length at least
        // `stride * height`, and is exclusively borrowed through `&mut self` while `!busy`. The
        // padding between rows is left untouched by the canvas.
        unsafe { std::slice::from_raw_parts_mut(ptr, len) }
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.buffer.destroy();
        self.pool.destroy();
    }
}

/// Cached opaque region state sent to `wl_surface.set_opaque_region`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OpaqueState {
    width: u32,
    height: u32,
    format: wl_shm::Format,
}

/// Presents opaque `Xrgb8888` or premultiplied `Argb8888` frames through `wl_shm`.
pub(crate) struct WaylandShm {
    slots: Vec<Slot>,
    shm: WlShm,
    compositor: Option<WlCompositor>,
    surface: WlSurface,
    queue: EventQueue<State>,
    connection: Connection,
    width: u32,
    height: u32,
    format: wl_shm::Format,
    opaque_state: Option<OpaqueState>,
    /// Kept last so every Wayland proxy and buffer drops while the foreign `wl_display` and
    /// `wl_surface` are still alive.
    _window: Arc<Window>,
}

impl WaylandShm {
    /// Connects to `window`'s Wayland display and binds `wl_shm`. Returns `None` if `window` is
    /// not a Wayland window or `wl_shm` is unavailable.
    pub(crate) fn new(window: &Arc<Window>, width: u32, height: u32) -> Option<Self> {
        let (Ok(RawWindowHandle::Wayland(surface)), Ok(RawDisplayHandle::Wayland(display))) = (
            window.window_handle().map(|h| h.as_raw()),
            window.display_handle().map(|h| h.as_raw()),
        ) else {
            return None;
        };
        // SAFETY: `self._window` keeps `window` alive until after `connection` drops.
        // `from_foreign_display` borrows winit's `wl_display` without taking ownership or closing it.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<State>(&connection).ok()?;
        let shm: WlShm = globals.bind(&queue.handle(), 1..=2, ()).ok()?;
        let compositor: Option<WlCompositor> = globals.bind(&queue.handle(), 1..=6, ()).ok();
        // SAFETY: the live window's `wl_surface` pointer is valid while `self._window` is alive.
        let id =
            unsafe { ObjectId::from_ptr(WlSurface::interface(), surface.surface.as_ptr().cast()) }
                .ok()?;
        let surface = WlSurface::from_id(&connection, id).ok()?;
        Some(Self {
            slots: Vec::with_capacity(2),
            shm,
            compositor,
            surface,
            queue,
            connection,
            width: width.max(1),
            height: height.max(1),
            format: wl_shm::Format::Xrgb8888,
            opaque_state: None,
            _window: window.clone(),
        })
    }

    /// Updates the presentation size in physical pixels.
    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        if (self.width, self.height) != (width, height) {
            self.width = width;
            self.height = height;
            // Drop any idle buffers from the previous size immediately; busy ones are dropped
            // once released on a later frame.
            self.slots.retain(|slot| slot.busy.load(Ordering::Acquire));
        }
    }

    /// Chooses `Argb8888` for a window that keeps alpha and `Xrgb8888` otherwise.
    pub(crate) fn set_transparent(&mut self, transparent: bool) {
        let format = if transparent {
            wl_shm::Format::Argb8888
        } else {
            wl_shm::Format::Xrgb8888
        };
        if self.format != format {
            self.format = format;
            // Idle buffers keep the old format; busy ones are dropped once released.
            self.slots.retain(|slot| slot.busy.load(Ordering::Acquire));
        }
    }

    /// Draws into an idle buffer and commits it to the Wayland surface.
    pub(crate) fn frame(
        &mut self,
        paint: impl FnOnce(Canvas<'_>, Option<u32>) -> Option<Region>,
    ) -> bool {
        let _ = self.queue.dispatch_pending(&mut State);
        self.reclaim();

        let Some(index) = self.pick_slot() else {
            return false;
        };
        let (width, height) = (self.width, self.height);

        let age = self.slots[index].age;
        let stride = self.slots[index].stride_pixels();
        let painted = paint(
            Canvas::new(
                self.slots[index].pixels_mut(),
                width as usize,
                height as usize,
                stride,
            ),
            (age > 0).then_some(age),
        );

        let desired_opaque = OpaqueState {
            width,
            height,
            format: self.format,
        };
        if self.opaque_state != Some(desired_opaque) {
            if self.format == wl_shm::Format::Xrgb8888
                && let Some(compositor) = &self.compositor
            {
                let region = compositor.create_region(&self.queue.handle(), ());
                region.add(
                    0,
                    0,
                    i32::try_from(width).unwrap_or(i32::MAX),
                    i32::try_from(height).unwrap_or(i32::MAX),
                );
                self.surface.set_opaque_region(Some(&region));
                region.destroy();
            } else {
                self.surface.set_opaque_region(None);
            }
            self.opaque_state = Some(desired_opaque);
        }
        let slot = &self.slots[index];
        slot.busy.store(true, Ordering::Release);
        self.surface.attach(Some(&slot.buffer), 0, 0);
        if self.surface.version() >= 4 {
            let all = IRect::new(0, 0, width as i32, height as i32);
            let mut damaged = false;
            if let Some(region) = painted {
                for rect in region.iter().map(|r| r.intersect(all)) {
                    if !rect.is_empty() {
                        self.surface.damage_buffer(
                            rect.x0,
                            rect.y0,
                            rect.width() as i32,
                            rect.height() as i32,
                        );
                        damaged = true;
                    }
                }
            }
            if !damaged {
                self.surface.damage_buffer(0, 0, width as i32, height as i32);
            }
        } else {
            self.surface.damage(0, 0, i32::MAX, i32::MAX);
        }
        self.surface.commit();
        let _ = self.connection.flush();

        for (i, slot) in self.slots.iter_mut().enumerate() {
            if i == index {
                slot.age = 1;
            } else if slot.age > 0 {
                slot.age = slot.age.saturating_add(1);
            }
        }
        true
    }

    /// Drops idle buffers that no longer match the current size or format; busy ones are dropped
    /// once released on a later frame.
    fn reclaim(&mut self) {
        let (width, height, format) = (self.width, self.height, self.format);
        self.slots
            .retain(|slot| slot.fits(width, height, format) || slot.busy.load(Ordering::Acquire));
    }

    /// Finds an idle slot for the current size and format, allocating a new one up to
    /// [`MAX_SLOTS`].
    fn pick_slot(&mut self) -> Option<usize> {
        let (width, height, format) = (self.width, self.height, self.format);
        for again in [false, true] {
            if again {
                // All slots are still held by the compositor: dispatch once to see if any
                // `wl_buffer.release` has arrived, then reclaim released old buffers.
                let _ = self.queue.roundtrip(&mut State);
                self.reclaim();
            }
            let idle = |s: &Slot| s.fits(width, height, format) && !s.busy.load(Ordering::Acquire);
            if let Some(i) = self.slots.iter().position(idle) {
                return Some(i);
            }
            if self.slots.len() < MAX_SLOTS {
                let slot = Slot::new(&self.shm, &self.queue.handle(), width, height, format)?;
                self.slots.push(slot);
                return Some(self.slots.len() - 1);
            }
        }
        None
    }
}

impl Drop for WaylandShm {
    fn drop(&mut self) {
        self.slots.clear();
        if self.shm.version() >= 2 {
            self.shm.release();
        }
        let _ = self.connection.flush();
    }
}

/// Creates a private anonymous shared-memory file of `size` bytes via `memfd_create`, sealed
/// against shrinking: a compositor that maps it is not left to fault on a file the client cut short.
fn create_shm_file(size: u64) -> Option<File> {
    // SAFETY: valid NUL-terminated static C string and flags.
    let fd = unsafe {
        libc::memfd_create(
            c"cpui-wayland-shm".as_ptr(),
            libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
        )
    };
    if fd < 0 {
        return None;
    }
    // SAFETY: `fd` is a newly created owned file descriptor from `memfd_create`.
    let file = unsafe { File::from_raw_fd(fd) };
    file.set_len(size).ok()?;
    // SAFETY: `file` owns the valid descriptor. Sealing only hardens the file, so a failure is
    // ignored.
    unsafe {
        libc::fcntl(
            file.as_raw_fd(),
            libc::F_ADD_SEALS,
            libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL,
        )
    };
    Some(file)
}

struct State;

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlCompositor, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlCompositor,
        _: <WlCompositor as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlRegion, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlRegion,
        _: <WlRegion as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlShm, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlShm,
        _: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlShmPool, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlShmPool,
        _: <WlShmPool as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlBuffer, Arc<AtomicBool>> for State {
    fn event(
        _: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        busy: &Arc<AtomicBool>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_buffer::Event::Release) {
            busy.store(false, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::row_stride;

    #[test]
    fn rows_align_to_256_bytes() {
        assert_eq!(row_stride(1), Some(256));
        assert_eq!(row_stride(64), Some(256));
        assert_eq!(row_stride(65), Some(512));
        assert_eq!(row_stride(1366), Some(5632));
        assert_eq!(row_stride(u32::MAX), None);
    }
}
