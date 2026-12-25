//! Requests a redraw on each display refresh while running, from the system's frame callbacks
//! (Android), as `DisplayLink` does on Apple platforms.
#![allow(unsafe_code)] // NDK calls

use std::cell::Cell;
use std::ffi::{c_long, c_void};
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::Arc;

use winit::window::Window;

#[repr(C)]
struct AChoreographer {
    _private: [u8; 0],
}

/// The frame time is unused: the frame reads the clock itself.
type FrameCallback = unsafe extern "C" fn(frame_time_nanos: c_long, data: *mut c_void);

#[link(name = "android")]
// SAFETY: the declarations match `<android/choreographer.h>`, available since API 24.
// `postFrameCallback` is deprecated since API 29 for its 32-bit frame time on 32-bit systems,
// which is unused here, and is still exported.
unsafe extern "C" {
    fn AChoreographer_getInstance() -> *mut AChoreographer;
    fn AChoreographer_postFrameCallback(
        choreographer: *mut AChoreographer,
        callback: FrameCallback,
        data: *mut c_void,
    );
}

/// What a frame callback needs. Each pending callback holds a reference, so it outlives the
/// clock; one that arrives after the clock stopped or was dropped does nothing.
struct Tick {
    choreographer: NonNull<AChoreographer>,
    window: Arc<Window>,
    running: Cell<bool>,
    /// A callback is pending.
    posted: Cell<bool>,
}

pub(crate) struct FrameClock(Rc<Tick>);

impl FrameClock {
    /// Call on the event loop's thread, whose looper delivers the callbacks. `None` without a
    /// choreographer.
    pub(crate) fn new(window: &Arc<Window>) -> Option<FrameClock> {
        // SAFETY: called on the event loop's thread, which has a looper.
        let choreographer = NonNull::new(unsafe { AChoreographer_getInstance() })?;
        Some(FrameClock(Rc::new(Tick {
            choreographer,
            window: Arc::clone(window),
            running: Cell::new(false),
            posted: Cell::new(false),
        })))
    }

    pub(crate) fn set_running(&mut self, running: bool) {
        self.0.running.set(running);
        if running {
            post(&self.0);
        }
    }
}

impl Drop for FrameClock {
    fn drop(&mut self) {
        self.0.running.set(false);
    }
}

/// Asks for a callback on the next frame, unless one is pending, giving it a reference to `tick`.
fn post(tick: &Rc<Tick>) {
    if tick.posted.replace(true) {
        return;
    }
    let data = Rc::into_raw(Rc::clone(tick)).cast_mut().cast::<c_void>();
    // SAFETY: the choreographer belongs to this thread; `frame` matches `FrameCallback` and takes
    // back the reference in `data` exactly once.
    unsafe { AChoreographer_postFrameCallback(tick.choreographer.as_ptr(), frame, data) };
}

/// Requests a redraw and asks for the next frame while running.
unsafe extern "C" fn frame(_: c_long, data: *mut c_void) {
    // SAFETY: `data` is the reference `post` gave away, taken back once here.
    let tick = unsafe { Rc::from_raw(data.cast_const().cast::<Tick>()) };
    tick.posted.set(false);
    if tick.running.get() {
        tick.window.request_redraw();
        post(&tick);
    }
}
