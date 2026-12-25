//! A window that takes the scale of another screen goes where the system suggests, and changes
//! size once.
//!
//! winit places the window by reckonings of its own, which can leave most of it on the screen it
//! came from: its scale then changes back, and again, and the window does not cross. The size
//! stays the one winit sets, that of the content in logical pixels, with the sizing frame of a
//! window without decorations (see `frame`) added as it is set. A maximized window takes the
//! suggested rectangle whole, which fits the screen.

use std::cell::Cell;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsZoomed, SWP_NOSIZE, WINDOWPOS, WM_DPICHANGED, WM_NCDESTROY, WM_WINDOWPOSCHANGING,
};
use winit::window::Window;

use super::{frame, hwnd};

/// Tells this subclass of a window from others.
const SUBCLASS: usize = 0x6370_7573;

thread_local! {
    /// The window whose scale is changing and the rectangle the system suggests for it, until
    /// winit sizes the window.
    static SUGGESTED: Cell<Option<(usize, RECT)>> = const { Cell::new(None) };
}

/// Places `window` where the system suggests when its scale changes.
pub(crate) fn follow(window: &Window) {
    if let Some(hwnd) = hwnd(window) {
        attach(hwnd);
    }
}

fn attach(hwnd: HWND) {
    // SAFETY: `hwnd` is a live window of this thread; the subclass keeps no data of its own.
    unsafe { SetWindowSubclass(hwnd, Some(subclass), SUBCLASS, 0) };
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: passes a message on down the subclass chain of `hwnd`, to winit's window procedure.
    let next = || unsafe { DefSubclassProc(hwnd, message, wparam, lparam) };
    match message {
        WM_DPICHANGED => {
            // SAFETY: `lparam` is the rectangle the system suggests.
            let suggested = unsafe { *(lparam as *const RECT) };
            // winit sizes the window once as it handles this, and nothing else does meanwhile.
            SUGGESTED.set(Some((hwnd as usize, suggested)));
            let result = next();
            SUGGESTED.set(None);
            result
        }
        WM_WINDOWPOSCHANGING => {
            // SAFETY: `lparam` is the position and size this message proposes.
            let pos = unsafe { &mut *(lparam as *mut WINDOWPOS) };
            let suggested = SUGGESTED.get().filter(|&(window, _)| window == hwnd as usize);
            if let Some((_, r)) = suggested.filter(|_| pos.flags & SWP_NOSIZE == 0) {
                SUGGESTED.set(None);
                (pos.x, pos.y) = (r.left, r.top);
                // SAFETY: a query of a live window.
                if unsafe { IsZoomed(hwnd) } != 0 {
                    (pos.cx, pos.cy) = (r.right - r.left, r.bottom - r.top);
                } else {
                    let (w, h) = frame::added_now(hwnd);
                    (pos.cx, pos.cy) = (pos.cx + w, pos.cy + h);
                }
            }
            next()
        }
        WM_NCDESTROY => {
            // SAFETY: removes this subclass from `hwnd`.
            unsafe { RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS) };
            next()
        }
        _ => next(),
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GWL_STYLE, GetClientRect, GetWindowRect, SendMessageW,
        SetWindowLongW, WM_SIZE, WS_MAXIMIZE, WS_POPUP, WS_THICKFRAME,
    };
    use windows_sys::w;

    use super::*;

    thread_local! {
        static SIZED: Cell<u32> = const { Cell::new(0) };
    }

    /// Stands for winit under the subclasses: counts the sizes the window takes, and for a new
    /// scale gives it the size of its content, at a place of its own.
    unsafe extern "system" fn stand_in(
        hwnd: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        match message {
            WM_SIZE => SIZED.set(SIZED.get() + 1),
            WM_DPICHANGED => {
                let content = RECT {
                    left: 70,
                    top: 80,
                    right: 370,
                    bottom: 280,
                };
                frame::set_pos(hwnd, content, 0);
                return 0;
            }
            _ => {}
        }
        // SAFETY: passes the message on to the window's own procedure.
        unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
    }

    #[test]
    fn a_new_scale_places_and_sizes_the_window_once() {
        let style = WS_POPUP | WS_THICKFRAME;
        // SAFETY: a top-level window of a system class, never shown and destroyed below.
        let window = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                std::ptr::null(),
                style,
                0,
                0,
                120,
                90,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        // SAFETY: `window` is a live window of this thread; the subclass keeps no data.
        unsafe { SetWindowSubclass(window, Some(stand_in), 1, 0) };
        frame::keep(window);
        attach(window);
        let suggested = RECT {
            left: 10,
            top: 20,
            right: 650,
            bottom: 500,
        };
        let rescale = || {
            let (mut outer, mut client) = (suggested, suggested);
            SIZED.set(0);
            // SAFETY: `suggested` lives through the call, and the rest are valid out parameters
            // for a live window.
            unsafe {
                SendMessageW(window, WM_DPICHANGED, 0, (&raw const suggested) as LPARAM);
                GetWindowRect(window, &mut outer);
                GetClientRect(window, &mut client);
            }
            let outer = (outer.left, outer.top, outer.right, outer.bottom);
            (SIZED.get(), outer, (client.right, client.bottom))
        };

        // At the suggested place, with the frame around the content winit sized.
        let (sized, outer, content) = rescale();
        assert_eq!((sized, outer.0, outer.1, content), (1, 10, 20, (300, 200)));
        // Maximized, it takes the rectangle the system suggests.
        // SAFETY: sets the style of a live window.
        unsafe { SetWindowLongW(window, GWL_STYLE, (style | WS_MAXIMIZE) as i32) };
        let (sized, outer, _) = rescale();
        assert_eq!((sized, outer), (1, (10, 20, 650, 500)));
        // SAFETY: the window was created above and is not used again.
        unsafe { DestroyWindow(window) };
    }
}
