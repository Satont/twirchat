//! Frame pacing with `CADisplayLink` on macOS and iOS.

use std::sync::{Arc, Mutex, OnceLock};

use objc2::encode::{Encode, Encoding};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use winit::window::Window;

#[cfg(target_os = "macos")]
use super::ns_view;

type Tick = Arc<dyn Fn() + Send + Sync>;

/// Callbacks by target object address.
static TICKS: Mutex<Vec<(usize, Tick)>> = Mutex::new(Vec::new());

/// Implements `- (void)cpuiFrame:(CADisplayLink *)link`.
extern "C-unwind" fn frame(this: *mut AnyObject, _cmd: Sel, _link: *mut AnyObject) {
    let tick = TICKS.lock().ok().and_then(|ticks| {
        let found = ticks.iter().find(|(target, _)| *target == this as usize);
        found.map(|(_, tick)| Arc::clone(tick))
    });
    if let Some(tick) = tick {
        tick();
    }
}

/// `CAFrameRateRange`, in Hz.
#[repr(C)]
#[derive(Clone, Copy)]
struct FrameRateRange {
    minimum: f32,
    maximum: f32,
    preferred: f32,
}

// SAFETY: matches QuartzCore's `CAFrameRateRange`: three `float`s, `#[repr(C)]`.
unsafe impl Encode for FrameRateRange {
    const ENCODING: Encoding = Encoding::Struct(
        "CAFrameRateRange",
        &[Encoding::Float, Encoding::Float, Encoding::Float],
    );
}

/// Wakes the interface on each refresh; paused unless animating.
pub(crate) struct DisplayLink {
    link: Retained<AnyObject>,
    target: usize,
    running: bool,
}

impl DisplayLink {
    /// Creates a paused link calling `tick`; `None` before macOS 14.
    pub(crate) fn new(
        window: &Window,
        tick: impl Fn() + Send + Sync + 'static,
    ) -> Option<DisplayLink> {
        // On macOS the view creates it, so it follows the view's screen.
        #[cfg(target_os = "macos")]
        let source: &AnyObject = {
            let view = ns_view(window)?;
            let selector = sel!(displayLinkWithTarget:selector:);
            // SAFETY: `view` is a valid NSView; `respondsToSelector:` is public NSObject API.
            let available: bool = unsafe { msg_send![view, respondsToSelector: selector] };
            if !available {
                return None;
            }
            view
        };
        #[cfg(not(target_os = "macos"))]
        let source: &AnyClass = {
            let _ = window;
            class!(CADisplayLink)
        };
        // SAFETY: public API on the main thread. The target has one method matching its type
        // encoding. `Retained` takes the `new` reference; the link is autoreleased, so it is
        // retained once.
        unsafe {
            let target: Retained<AnyObject> = msg_send![target_class()?, new];
            let link: *mut AnyObject =
                msg_send![source, displayLinkWithTarget: &*target, selector: sel!(cpuiFrame:)];
            let link = Retained::retain(link)?;
            let key = Retained::as_ptr(&target) as usize;
            TICKS.lock().ok()?.push((key, Arc::new(tick)));
            let range = FrameRateRange {
                minimum: 60.0,
                maximum: 120.0,
                preferred: 120.0,
            };
            let _: () = msg_send![&*link, setPreferredFrameRateRange: range];
            let _: () = msg_send![&*link, setPaused: Bool::YES];
            let run_loop: *mut AnyObject = msg_send![class!(NSRunLoop), mainRunLoop];
            let _: () = msg_send![&*link, addToRunLoop: run_loop, forMode: NSRunLoopCommonModes];
            Some(DisplayLink {
                link,
                target: key,
                running: false,
            })
        }
    }

    pub(crate) fn set_running(&mut self, running: bool) {
        if running != self.running {
            self.running = running;
            // SAFETY: `self.link` is a valid `CADisplayLink`; public method on the main thread.
            unsafe {
                let _: () = msg_send![&*self.link, setPaused: Bool::new(!running)];
            }
        }
    }
}

impl Drop for DisplayLink {
    fn drop(&mut self) {
        // SAFETY: `self.link` is valid; `invalidate` removes it from the run loop.
        unsafe {
            let _: () = msg_send![&*self.link, invalidate];
        }
        if let Ok(mut ticks) = TICKS.lock() {
            ticks.retain(|(target, _)| *target != self.target);
        }
    }
}

fn target_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"CpuiFrameTarget", class!(NSObject))?;
        type Frame = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);
        // SAFETY: the signature matches `Frame` (void; self, _cmd, link).
        unsafe { builder.add_method(sel!(cpuiFrame:), frame as Frame) };
        Some(builder.register())
    })
}

#[link(name = "Foundation", kind = "framework")]
// SAFETY: matches Foundation's symbol, a global NSString pointer valid for the whole process.
unsafe extern "C" {
    static NSRunLoopCommonModes: &'static AnyObject;
}
