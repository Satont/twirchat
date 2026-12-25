//! Schedules application frames in step with desktop composition. Both the clock and the app's
//! timers wake the event loop without requesting a system paint.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GUI_INMENUMODE, GUI_INMOVESIZE, GUITHREADINFO, GetGUIThreadInfo, PostThreadMessageW, WM_APP,
};
use winit::window::Window;

/// Ticks closer together than this wait out the rest, should `DwmFlush` return at once.
const SHORTEST: Duration = Duration::from_millis(4);

#[derive(Default)]
struct State {
    running: bool,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    /// `DwmFlush` failed, as without composition: the caller animates on a timer instead.
    failed: AtomicBool,
    /// An application frame is due. The posted message carries no data and only wakes the loop.
    pending: AtomicBool,
    owner: u32,
}

/// The thread holds the window weakly and is not waited for, so that closing a window never waits
/// on a composition: it ends at its next tick.
pub(crate) struct FrameClock {
    shared: Arc<Shared>,
}

impl FrameClock {
    pub(crate) fn new(window: &Arc<Window>) -> FrameClock {
        // SAFETY: this only reads the id of the window's thread, which attaches its clock here.
        let owner = unsafe { GetCurrentThreadId() };
        let shared = Arc::new(Shared {
            owner,
            ..Shared::default()
        });
        let (tick, window) = (Arc::clone(&shared), Arc::downgrade(window));
        if thread::Builder::new()
            .name("cpui frame clock".into())
            .spawn(move || run(&tick, &window))
            .is_err()
        {
            shared.failed.store(true, Ordering::Relaxed);
        }
        FrameClock { shared }
    }

    pub(crate) fn request_frame(&self, window: &Window) {
        self.shared.request_frame(window);
    }

    pub(crate) fn frame_pending(&self) -> bool {
        self.shared.pending.load(Ordering::Acquire)
    }

    /// Any frame that starts serves a pending application frame, including a system redraw.
    pub(crate) fn clear_frame(&self) {
        self.shared.pending.store(false, Ordering::Relaxed);
    }

    pub(crate) fn set_running(&mut self, running: bool) {
        let was_running = std::mem::replace(&mut self.shared.lock().running, running);
        if running && !was_running {
            self.shared.changed.notify_one();
        }
    }

    /// Whether it requests redraws; if not, the caller animates on a timer.
    pub(crate) fn works(&self) -> bool {
        !self.shared.failed.load(Ordering::Acquire)
    }
}

impl Drop for FrameClock {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.changed.notify_one();
    }
}

impl Shared {
    fn request_frame(&self, window: &Window) {
        if self.pending.swap(true, Ordering::Release) {
            return;
        }
        // SAFETY: the owner's message queue is live while it owns the window. This thread message
        // carries no data and is only a wake; it does not dispatch to a window procedure.
        if unsafe { PostThreadMessageW(self.owner, WM_APP, 0, 0) } == 0 {
            // A failed wake must not strand the frame. A native redraw can serve it too.
            window.request_redraw();
        }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Move/size and system menus can dispatch paints inside a nested Windows loop without running
/// winit's `AboutToWait`. Keep using native redraws there if an app wake has not been serviced.
fn in_native_loop(owner: u32) -> bool {
    // SAFETY: the structure contains only integers, rectangles and nullable handles.
    let mut info: GUITHREADINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
    // SAFETY: `info` is writable and its size is set as required by GetGUIThreadInfo.
    (unsafe { GetGUIThreadInfo(owner, &mut info) }) != 0
        && info.flags & (GUI_INMOVESIZE | GUI_INMENUMODE) != 0
}

/// Waits while stopped, then requests a redraw after each composition until closed or the window
/// is gone.
fn run(shared: &Shared, window: &Weak<Window>) {
    let mut last = Instant::now();
    let mut native = false;
    loop {
        {
            let mut state = shared.lock();
            while !state.running && !state.closed {
                state = (shared.changed.wait(state)).unwrap_or_else(PoisonError::into_inner);
            }
            if state.closed {
                return;
            }
        }
        // SAFETY: takes no arguments; blocks this thread until the next composition.
        let failed = unsafe { DwmFlush() } < 0;
        if failed {
            // The last wake starts the fallback timer if the window is still animating.
            shared.failed.store(true, Ordering::Release);
        } else {
            let since = last.elapsed();
            if since < SHORTEST {
                thread::sleep(SHORTEST - since);
            }
            last = Instant::now();
        }
        let (closed, running) = {
            let state = shared.lock();
            (state.closed, state.running)
        };
        if running && !closed {
            let Some(window) = window.upgrade() else {
                return;
            };
            native = !failed
                && (native || shared.pending.load(Ordering::Relaxed))
                && in_native_loop(shared.owner);
            if native {
                window.request_redraw();
            } else {
                shared.request_frame(&window);
            }
        }
        if closed || failed {
            return;
        }
    }
}
