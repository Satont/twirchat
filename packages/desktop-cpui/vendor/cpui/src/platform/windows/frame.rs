//! The sizing frame of a window without decorations: the system's, at its left, right and bottom,
//! outside what the window shows, so that content reaches those edges and takes presses there.
//!
//! winit gives all of such a window to its content and takes the size of the content for the
//! window's, so this puts the frame back and adds it to the sizes winit sets. The size winit sets
//! for a new scale takes it in `rescale`.

use std::cell::RefCell;
use std::collections::HashMap;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GWL_STYLE, GetWindowLongW, GetWindowRect, IsIconic, IsZoomed, MINMAXINFO,
    NCCALCSIZE_PARAMS, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowPos, WM_GETMINMAXINFO, WM_NCCALCSIZE, WM_NCDESTROY, WS_THICKFRAME,
};
use winit::dpi::{LogicalSize, PhysicalSize};
use winit::window::Window;

use super::hwnd;

/// Tells this subclass of a window from others.
const SUBCLASS: usize = 0x6370_7566;

thread_local! {
    /// The windows that keep a frame, and its thickness in physical pixels.
    static FRAMES: RefCell<HashMap<usize, i32>> = RefCell::new(HashMap::new());
}

/// What the frame adds to the size of a window's content, unless maximized: nothing for a window
/// that keeps none, or fills the screen.
fn added(hwnd: HWND) -> (i32, i32) {
    let border = FRAMES.with(|f| f.borrow().get(&(hwnd as usize)).copied());
    // SAFETY: reads the style of a live window.
    let framed = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32 & WS_THICKFRAME != 0;
    border.filter(|_| framed).map_or((0, 0), |border| (2 * border, border))
}

/// What the frame adds to the size of a window's content at the scale the window has now, which
/// the system has not laid it out at yet: nothing for a window that keeps none.
pub(super) fn added_now(hwnd: HWND) -> (i32, i32) {
    if added(hwnd) == (0, 0) {
        return (0, 0);
    }
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: a valid out parameter for a live window.
    unsafe { GetWindowRect(hwnd, &mut r) };
    let left = r.left;
    // SAFETY: without `wparam`, `lparam` is the rectangle of the window, which the system makes
    // that of its client area; nothing of the window changes.
    unsafe { DefWindowProcW(hwnd, WM_NCCALCSIZE, 0, (&raw mut r) as LPARAM) };
    let border = r.left - left;
    (2 * border, border)
}

/// The size of the window, frame included.
fn size(hwnd: HWND) -> (i32, i32) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: a valid out parameter for a live window.
    unsafe { GetWindowRect(hwnd, &mut r) };
    (r.right - r.left, r.bottom - r.top)
}

pub(super) fn set_pos(hwnd: HWND, r: RECT, flags: u32) {
    let (width, height) = (r.right - r.left, r.bottom - r.top);
    let flags = flags | SWP_NOZORDER | SWP_NOACTIVATE;
    // SAFETY: moves or sizes a live window of this thread.
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            r.left,
            r.top,
            width,
            height,
            flags,
        )
    };
}

/// Grows a window that winit sized as if it had no frame, so that its content is as large as
/// winit meant.
fn grow(hwnd: HWND) {
    let ((width, height), (w, h)) = (size(hwnd), added(hwnd));
    let r = RECT {
        left: 0,
        top: 0,
        right: width + w,
        bottom: height + h,
    };
    set_pos(hwnd, r, SWP_NOMOVE);
}

/// Keeps the system's sizing frame around the content of `window`, which has no decorations,
/// leaving the content its size. Not while the window fills the screen.
pub(crate) fn keep_sizing_frame(window: &Window) {
    if let Some(hwnd) = hwnd(window) {
        keep(hwnd);
    }
}

/// winit recalculates the frame as it switches decorations. Install or remove our handler
/// first, without growing the window on every switch.
pub(crate) fn set_sizing_frame(window: &Window, keep: bool) {
    if let Some(hwnd) = hwnd(window) {
        if keep {
            install(hwnd);
        } else {
            remove(hwnd);
        }
    }
}

fn remove(hwnd: HWND) {
    FRAMES.with(|f| f.borrow_mut().remove(&(hwnd as usize)));
    // SAFETY: removes this subclass from a live window on its thread.
    unsafe { RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS) };
}

fn install(hwnd: HWND) -> bool {
    // SAFETY: `hwnd` is a live window of this thread; the subclass keeps no data of its own.
    if unsafe { SetWindowSubclass(hwnd, Some(subclass), SUBCLASS, 0) } == 0 {
        return false;
    }
    FRAMES.with(|f| f.borrow_mut().insert(hwnd as usize, 0));
    true
}

pub(super) fn keep(hwnd: HWND) {
    if !install(hwnd) {
        return;
    }
    // The system measures the frame as it lays it out.
    let r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    set_pos(hwnd, r, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE);
    grow(hwnd);
}

/// [`Window::request_inner_size`], with the frame winit leaves out.
pub(crate) fn request_inner_size(window: &Window, size: LogicalSize<f32>) -> bool {
    let (w, h) = hwnd(window).map_or((0, 0), added);
    let size: PhysicalSize<u32> = size.to_physical(window.scale_factor());
    let size = PhysicalSize::new(size.width + w as u32, size.height + h as u32);
    window.request_inner_size(size).is_some()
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
    // SAFETY: reads the style of the window the message is for.
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
    match message {
        WM_NCCALCSIZE if wparam != 0 && style & WS_THICKFRAME != 0 => {
            // SAFETY: with `wparam` set, `lparam` is the parameters of this call.
            let params = unsafe { &mut *(lparam as *mut NCCALCSIZE_PARAMS) };
            let outer = params.rgrc[0];
            // SAFETY: the system takes its frame and title bar off the rectangle in `params`,
            // and winit, which would take neither off, is passed over.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) };
            let border = params.rgrc[0].left - outer.left;
            // SAFETY: queries of a live window.
            let (zoomed, minimized) = unsafe { (IsZoomed(hwnd) != 0, IsIconic(hwnd) != 0) };
            // No title bar. A maximized window reaches past the screen's edges by the frame.
            params.rgrc[0].top = outer.top + if zoomed { border } else { 0 };
            if !minimized {
                FRAMES.with(|f| f.borrow_mut().insert(hwnd as usize, border));
            }
            0
        }
        WM_GETMINMAXINFO => {
            let result = next();
            let (w, h) = added(hwnd);
            // SAFETY: `lparam` is the limits this message asks for.
            let limits = unsafe { &mut *(lparam as *mut MINMAXINFO) };
            for limit in [&mut limits.ptMinTrackSize, &mut limits.ptMaxTrackSize] {
                limit.x = limit.x.saturating_add(w);
                limit.y = limit.y.saturating_add(h);
            }
            result
        }
        WM_NCDESTROY => {
            remove(hwnd);
            next()
        }
        _ => next(),
    }
}

#[cfg(test)]
mod tests {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetClientRect, WS_CAPTION,
    };
    use windows_sys::w;

    use super::*;

    #[test]
    fn switching_the_frame_restores_the_caption_without_growing_the_window() {
        // SAFETY: a hidden top-level window of a system class, destroyed below.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                w!("STATIC"),
                std::ptr::null(),
                WS_CAPTION | WS_THICKFRAME,
                0,
                0,
                640,
                480,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        let outer = size(hwnd);
        let height = || {
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            set_pos(hwnd, r, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE);
            // SAFETY: a valid out parameter for a live window.
            unsafe { GetClientRect(hwnd, &mut r) };
            r.bottom
        };
        let decorated = height();
        for _ in 0..2 {
            assert!(install(hwnd));
            assert!(height() > decorated);
            assert_ne!(added(hwnd), (0, 0));
            remove(hwnd);
            assert_eq!(height(), decorated);
            assert_eq!(added(hwnd), (0, 0));
            assert_eq!(size(hwnd), outer);
        }
        // SAFETY: this thread created the window and no longer uses it.
        unsafe { DestroyWindow(hwnd) };
    }
}
