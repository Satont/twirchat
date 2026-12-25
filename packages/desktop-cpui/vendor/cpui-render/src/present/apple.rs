//! Presentation on Apple platforms: the CPU draws into an `IOSurface` shown by a `CALayer`
//! sublayer, without another copy.

#![allow(unsafe_code)] // IOSurface raw pointers and Objective-C messages

use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{MainThreadMarker, msg_send};
use objc2_core_foundation::{
    CFDictionary, CFNumber, CFRetained, CFString, CFType, CGPoint, CGRect,
};
use objc2_core_graphics::kCGColorSpaceSRGB;
use objc2_io_surface::{
    IOSurfaceLockOptions, IOSurfacePurgeabilityState, IOSurfaceRef, kIOSurfaceBytesPerElement,
    kIOSurfaceColorSpace, kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
};
use objc2_quartz_core::{CALayer, CATransaction, kCAGravityTopLeft};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::draw::canvas::Canvas;
use crate::region::Region;

/// `kCVPixelFormatType_32BGRA`, matching a little-endian `0xAARRGGBB`.
const PIXEL_FORMAT_BGRA: u32 = u32::from_be_bytes(*b"BGRA");

/// The compositor may hold the displayed and the queued surface; the third is drawn.
const MAX_SURFACES: usize = 3;

/// Longest wait for a free surface before skipping the frame.
const SURFACE_WAIT: Duration = Duration::from_millis(4);

/// Idle time before surfaces off screen become purgeable: they stop counting as process memory
/// and may be reclaimed. Longer than a frame, shorter than the caret blink.
const PURGEABLE_IDLE: Duration = Duration::from_millis(100);

/// Idle time before the spare becomes purgeable; longer than the caret blink.
const SPARE_IDLE: Duration = Duration::from_secs(2);

struct Surface {
    surface: CFRetained<IOSurfaceRef>,
    /// Pixels per row; alignment may pad beyond the width.
    stride: usize,
    purgeable: bool,
    /// Frame serial last drawn; 0 means never.
    drawn: u64,
}

impl Surface {
    /// `None` if the system cannot allocate it.
    fn new(width: u32, height: u32) -> Option<Self> {
        let values =
            [width as i32, height as i32, 4, PIXEL_FORMAT_BGRA as i32].map(CFNumber::new_i32);
        // SAFETY: constant strings exported by IOSurface.framework, valid for the whole process.
        let keys: [&CFString; 4] = unsafe {
            [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfacePixelFormat,
            ]
        };
        let values: [&CFType; 4] = [&values[0], &values[1], &values[2], &values[3]];
        let properties = CFDictionary::from_slices(&keys, &values);
        // SAFETY: `CFString` keys and `CFNumber` values give width, height, element size and
        // pixel format, as `IOSurfaceCreate` requires. The dictionary outlives the call.
        let surface = unsafe { IOSurfaceRef::new(properties.as_opaque()) }?;
        // Tag as sRGB, or wide-gamut displays oversaturate it.

        // SAFETY: both are framework constant `CFString`s, as `IOSurfaceSetValue` requires.
        unsafe { surface.set_value(kIOSurfaceColorSpace, kCGColorSpaceSRGB) };
        let stride = surface.bytes_per_row() / 4;
        Some(Self {
            surface,
            stride,
            purgeable: false,
            drawn: 0,
        })
    }

    /// Returns whether the content was lost when becoming non-purgeable.
    fn set_purgeable(&mut self, purgeable: bool) -> bool {
        if self.purgeable == purgeable {
            return false;
        }
        let state = if purgeable {
            IOSurfacePurgeabilityState::PurgeableVolatile
        } else {
            IOSurfacePurgeabilityState::PurgeableNonVolatile
        };
        let mut old = 0u32;
        // SAFETY: the surface is valid, and `old` points to a `u32` used only during the call.
        unsafe { self.surface.set_purgeable(state.0, &mut old) };
        self.purgeable = purgeable;
        !purgeable && old == IOSurfacePurgeabilityState::PurgeableEmpty.0
    }

    fn in_use(&self) -> bool {
        self.surface.is_in_use()
    }
}

pub(crate) struct Presenter {
    layer: Retained<CALayer>,
    /// Cleared on resize. Idle ones are kept, purgeable, to avoid recreating them.
    surfaces: Vec<Surface>,
    /// Where the search starts next.
    next: usize,
    width: u32,
    height: u32,
    /// The displayed surface, purgeable only while invisible.
    shown: Option<usize>,
    /// The previously displayed surface, preferred next.
    spare: Option<usize>,
    /// Start of the idle period (last draw, or a postponed marking); `None` if nothing is pending.
    idle_since: Option<Instant>,
    /// Frames drawn, for buffer ages.
    serial: u64,
    /// Surfaces whose content the system reclaimed, since [`Self::take_reclaimed`].
    reclaimed: u32,
}

impl Presenter {
    /// Adds a dedicated sublayer to the window's view.
    ///
    /// # Errors
    ///
    /// Fails off the main thread, for a handle other than `AppKit` or `UIKit`, or without a view
    /// layer.
    pub(crate) fn new(window: &Window) -> Result<Self, String> {
        MainThreadMarker::new().ok_or("must be created on the main thread")?;

        let root: Retained<CALayer> =
            match window.window_handle().map_err(|e| e.to_string())?.as_raw() {
                // SAFETY: `ns_view` is a valid `NSView` of a live window on the main thread, and
                // the `setWantsLayer:` and `layer` signatures match AppKit.
                RawWindowHandle::AppKit(handle) => unsafe {
                    let view: &AnyObject = handle.ns_view.cast().as_ref();
                    let _: () = msg_send![view, setWantsLayer: Bool::YES];
                    let layer: Option<Retained<CALayer>> = msg_send![view, layer];
                    layer.ok_or("the view has no layer")?
                },
                // SAFETY: `ui_view` is a live `UIView` on the main thread; it always has a `layer`.
                RawWindowHandle::UiKit(handle) => unsafe {
                    let view: &AnyObject = handle.ui_view.cast().as_ref();
                    let layer: Option<Retained<CALayer>> = msg_send![view, layer];
                    layer.ok_or("the view has no layer")?
                },
                _ => return Err("an AppKit or UIKit window handle is required".into()),
            };

        let layer = CALayer::new();
        layer.setAnchorPoint(CGPoint::new(0.0, 0.0));
        // macOS layers have a bottom-left origin: flip it.
        layer.setGeometryFlipped(cfg!(target_os = "macos"));
        // SAFETY: a constant exported by QuartzCore.
        layer.setContentsGravity(unsafe { kCAGravityTopLeft });
        layer.setOpaque(true);
        root.addSublayer(&layer);

        let mut presenter = Self {
            layer,
            surfaces: Vec::new(),
            next: 0,
            width: 0,
            height: 0,
            shown: None,
            idle_since: None,
            spare: None,
            serial: 0,
            reclaimed: 0,
        };
        let size = super::surface_size(window);
        presenter.resize(size.width, size.height, window.scale_factor());
        Ok(presenter)
    }

    /// Matches the sublayer to the root; a new size discards the surfaces.
    pub(crate) fn resize(&mut self, width: u32, height: u32, scale: f64) {
        // Disable implicit animations.
        CATransaction::begin();
        CATransaction::setDisableActions(true);

        if let Some(root) = self.layer.superlayer() {
            self.layer.setFrame(CGRect {
                origin: CGPoint::new(0.0, 0.0),
                size: root.bounds().size,
            });
        }

        self.layer.setContentsScale(scale);
        CATransaction::commit();

        let size = (width.max(1), height.max(1));

        if size != (self.width, self.height) {
            (self.width, self.height) = size;
            self.surfaces.clear();
            self.next = 0;
            (self.shown, self.spare) = (None, None);
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Draws a free surface with `paint` and shows it.
    ///
    /// The second argument of `paint` is the buffer's age, `None` if unknown; what it returns is
    /// unused here. Returns `false`
    /// without calling `paint` when no surface can be had (all busy, or allocation or locking
    /// fails). Retry at the next refresh.
    ///
    /// # Panics
    ///
    /// Panics if the `IOSurface` base address is not aligned for `u32`, which should not happen.
    pub(crate) fn frame(
        &mut self,
        paint: impl FnOnce(Canvas<'_>, Option<u32>) -> Option<Region>,
    ) -> bool {
        let Some(index) = self.acquire() else {
            return false;
        };
        let lost = self.surfaces[index].set_purgeable(false);
        self.reclaimed += u32::from(lost);
        let drawn = self.surfaces[index].drawn;
        let age = (!lost && drawn != 0).then(|| (self.serial + 1 - drawn) as u32);
        let surface = &self.surfaces[index];
        // SAFETY: the surface is valid and `seed` may be null. Until unlocked below, only the
        // canvas given to `paint` writes it.
        let locked =
            unsafe { surface.surface.lock(IOSurfaceLockOptions::empty(), std::ptr::null_mut()) };
        /// From `<mach/kern_return.h>`.
        const KERN_SUCCESS: i32 = 0;
        // The base address is unusable: drop this surface and skip the frame.
        if locked != KERN_SUCCESS {
            self.surfaces.remove(index);
            let after = |at: Option<usize>| match at {
                Some(k) if k == index => None,
                Some(k) if k > index => Some(k - 1),
                at => at,
            };
            (self.shown, self.spare) = (after(self.shown), after(self.spare));
            self.next = 0;
            return false;
        }

        let len = surface.stride * self.height as usize;
        let base = surface.surface.base_address().as_ptr().cast::<u32>();
        assert!(
            base.is_aligned(),
            "the IOSurface base address is not aligned for `u32`"
        );
        // SAFETY: the surface is locked, so the base is valid, and aligned as asserted. `len` comes
        // from its row bytes and height, within the mapping. `paint` accepts any lifetime, so it
        // cannot keep the slice past the unlock.
        let px = unsafe { std::slice::from_raw_parts_mut(base, len) };
        let _ = paint(
            Canvas::new(
                px,
                self.width as usize,
                self.height as usize,
                surface.stride,
            ),
            age,
        );

        let surface = &surface.surface;
        // SAFETY: locked above, not yet unlocked; `seed` may be null.
        unsafe { surface.unlock(IOSurfaceLockOptions::empty(), std::ptr::null_mut()) };

        CATransaction::begin();
        CATransaction::setDisableActions(true);
        // Setting the same `contents` object does not refresh, so clear it first.
        // SAFETY: `IOSurfaceRef` is toll-free bridged to `IOSurface`, which `CALayer` accepts, and
        // `surface` is alive here.
        unsafe {
            let contents: &AnyObject = &*CFRetained::as_ptr(surface).as_ptr().cast::<AnyObject>();
            self.layer.setContents(None);
            self.layer.setContents(Some(contents));
        }
        CATransaction::commit();
        self.serial += 1;
        self.surfaces[index].drawn = self.serial;
        self.spare = self.shown.filter(|&k| k != index);
        self.shown = Some(index);
        self.idle_since = Some(Instant::now());
        true
    }

    /// Picks a surface, creating or waiting for one; `None` if none can be had.
    fn acquire(&mut self) -> Option<usize> {
        if self.surfaces.iter().all(Surface::in_use) {
            if self.surfaces.len() < MAX_SURFACES {
                // If allocation fails, wait for an existing surface.
                match Surface::new(self.width, self.height) {
                    Some(surface) => self.surfaces.push(surface),
                    None if self.surfaces.is_empty() => return None,
                    None => self.wait_for_free(),
                }
            } else {
                self.wait_for_free();
            }
        }

        let count = self.surfaces.len();
        let spare = self.spare.filter(|&k| k < count && !self.surfaces[k].in_use());
        let mut others = (0..count).map(|k| (self.next + k) % count);
        let index = spare.or_else(|| others.find(|&k| !self.surfaces[k].in_use()))?;
        self.next = (index + 1) % count;
        Some(index)
    }

    fn wait_for_free(&self) {
        let deadline = Instant::now() + SURFACE_WAIT;
        while self.surfaces.iter().all(Surface::in_use) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_micros(100));
        }
    }

    /// Going to the background marks idle surfaces purgeable at once.
    pub(crate) fn set_foreground(&mut self, foreground: bool) {
        if !foreground {
            self.idle_since = None;
            self.make_idle_purgeable();
        }
    }

    /// While invisible, the displayed surface is purgeable too; redraw once visible. Returns
    /// whether its content was lost.
    pub(crate) fn set_occluded(&mut self, occluded: bool) -> bool {
        if occluded {
            self.idle_since = None;
            self.make_idle_purgeable();
        }
        let shown = self.shown.and_then(|k| self.surfaces.get_mut(k));
        shown.is_some_and(|surface| surface.set_purgeable(occluded))
    }

    /// Returns and resets the count of surfaces whose content the system reclaimed.
    pub(crate) fn take_reclaimed(&mut self) -> u32 {
        std::mem::take(&mut self.reclaimed)
    }

    /// Shows the alpha of the frames, which are premultiplied, or covers what is behind the
    /// layer; returns `transparent`. The window shows through only if it is not opaque either.
    pub(crate) fn set_transparent(&mut self, transparent: bool) -> bool {
        self.layer.setOpaque(!transparent);
        transparent
    }

    /// Nothing to do: the layer keeps showing its surface whatever the window's state.
    pub(crate) fn restore(&mut self) {}

    /// Whether the last frame is still shown, so an unchanged one can be skipped.
    pub(crate) fn retains(&self) -> bool {
        self.shown.is_some()
    }

    /// When to mark idle surfaces purgeable; `None` once all are.
    ///
    /// Drawing may stop, so schedule a call to [`Self::make_idle_purgeable`] then.
    pub(crate) fn purgeable_at(&self) -> Option<Instant> {
        let pending = |k: usize| Some(k) != self.shown && !self.surfaces[k].purgeable;
        let spare = self.spare.filter(|&k| k < self.surfaces.len() && pending(k));
        let others = (0..self.surfaces.len()).any(|k| Some(k) != spare && pending(k));
        let wait = match (others, spare) {
            (true, _) => PURGEABLE_IDLE,
            (false, Some(_)) => SPARE_IDLE,
            (false, None) => return None,
        };
        Some(self.idle_since.map_or_else(Instant::now, |t| t + wait))
    }

    /// Marks idle surfaces purgeable: the spare after [`SPARE_IDLE`], others after
    /// [`PURGEABLE_IDLE`], all at once without an idle start. Busy ones are retried.
    pub(crate) fn make_idle_purgeable(&mut self) {
        let now = Instant::now();
        let idle = self.idle_since.map(|t| now.duration_since(t));
        if idle.is_some_and(|idle| idle < PURGEABLE_IDLE) {
            return;
        }
        let (mut retry, mut kept) = (false, false);
        for (k, surface) in self.surfaces.iter_mut().enumerate() {
            if Some(k) == self.shown || surface.purgeable {
                continue;
            }
            if Some(k) == self.spare && idle.is_some_and(|idle| idle < SPARE_IDLE) {
                kept = true;
            } else if surface.in_use() {
                retry = true;
            } else {
                surface.set_purgeable(true);
            }
        }
        if retry {
            self.idle_since = Some(now);
        } else if !kept {
            self.idle_since = None;
        }
    }
}
