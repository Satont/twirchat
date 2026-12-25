//! The maximize button of a title bar of the app's own, which Windows 11 shows Snap Layouts on.
//!
//! The flyout opens over what hit testing calls the maximize button, so the window answers
//! `HTMAXBUTTON` there. The pointer over it is then outside the client area to the system, which
//! sends non-client messages and a mouse leave instead: they go on to winit as the client messages
//! they stand for, so that the button the interface draws there is hovered, pressed and clicked as
//! any other.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem;

use cpui_render::Rect;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::Controls::{HOVER_DEFAULT, WM_MOUSELEAVE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetCursorPos, HTCLIENT, HTMAXBUTTON, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK,
    WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_NCMBUTTONDBLCLK, WM_NCMBUTTONDOWN, WM_NCMBUTTONUP,
    WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_NCRBUTTONDBLCLK, WM_NCRBUTTONDOWN, WM_NCRBUTTONUP,
    WM_RBUTTONDOWN, WM_RBUTTONUP,
};
use winit::window::Window;

use super::hwnd;

/// Tells this subclass of a window from others.
const SUBCLASS: usize = 0x6370_7563;

thread_local! {
    /// The `Caption` each subclassed window was set with, keyed by its handle; the entry goes
    /// in `WM_NCDESTROY`, where the subclass procedure frees the data, so a handle the system
    /// reuses never names a freed one. Kept here rather than read back with
    /// `GetWindowSubclass`: unlike `SetWindowSubclass`, `RemoveWindowSubclass` and
    /// `DefSubclassProc`, it is not exported by the comctl32 of the system directory, only by
    /// the version 6 assembly, so importing it ties every application to a manifest naming
    /// that assembly — without one the process does not reach `main`.
    static CAPTIONS: RefCell<HashMap<usize, *mut Caption>> = RefCell::new(HashMap::new());
}

/// The client message a press or release on the button stands for, with the `MK_*` flag of the
/// button a press holds down.
fn client_button(message: u32) -> Option<(u32, WPARAM)> {
    Some(match message {
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => (WM_LBUTTONDOWN, 0x0001),
        WM_NCRBUTTONDOWN | WM_NCRBUTTONDBLCLK => (WM_RBUTTONDOWN, 0x0002),
        WM_NCMBUTTONDOWN | WM_NCMBUTTONDBLCLK => (WM_MBUTTONDOWN, 0x0010),
        WM_NCLBUTTONUP => (WM_LBUTTONUP, 0),
        WM_NCRBUTTONUP => (WM_RBUTTONUP, 0),
        WM_NCMBUTTONUP => (WM_MBUTTONUP, 0),
        _ => return None,
    })
}

/// Kept by the subclass of a window, which runs on the window's thread as the interface does.
#[derive(Default)]
struct Caption {
    /// The maximize button, in physical pixels of the client area.
    button: Cell<Option<RECT>>,
    /// winit was last told the pointer is on the button.
    hovered: Cell<bool>,
    /// The client area's mouse leave was kept from winit as the pointer went onto the button:
    /// track it again once the pointer is back.
    rearm: Cell<bool>,
}

impl Caption {
    /// Whether the point `(x, y)`, on the screen, is on the button.
    fn over(&self, hwnd: HWND, (x, y): (i32, i32)) -> bool {
        let Some(button) = self.button.get() else {
            return false;
        };
        let (x, y) = client(hwnd, (x, y));
        (button.left..button.right).contains(&x) && (button.top..button.bottom).contains(&y)
    }
}

/// `(x, y)` on the screen, in the client area of `hwnd`.
fn client(hwnd: HWND, (x, y): (i32, i32)) -> (i32, i32) {
    let mut point = POINT { x, y };
    // SAFETY: `hwnd` is a live window and `point` a valid out parameter.
    unsafe { ScreenToClient(hwnd, &mut point) };
    (point.x, point.y)
}

/// The screen point in the `lparam` of a non-client mouse message.
fn screen_point(lparam: LPARAM) -> (i32, i32) {
    (i32::from(lparam as i16), i32::from((lparam >> 16) as i16))
}

/// The `lparam` of a client mouse message at `(x, y)` in the client area.
fn client_lparam((x, y): (i32, i32)) -> LPARAM {
    ((x as u16 as u32) | ((y as u16 as u32) << 16)) as LPARAM
}

/// Asks for a mouse leave message, of the client area or, with `TME_NONCLIENT`, the rest.
fn track(hwnd: HWND, flags: u32) {
    let mut track = TRACKMOUSEEVENT {
        cbSize: mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: flags,
        hwndTrack: hwnd,
        dwHoverTime: HOVER_DEFAULT,
    };
    // SAFETY: a valid structure for a live window.
    unsafe { TrackMouseEvent(&mut track) };
}

/// Whether the pointer is in the client area of `hwnd`, the button there among it.
fn in_client(hwnd: HWND) -> bool {
    let mut at = POINT { x: 0, y: 0 };
    let mut area = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: valid out parameters for a live window.
    let known = unsafe { GetCursorPos(&mut at) != 0 && GetClientRect(hwnd, &mut area) != 0 };
    let (x, y) = client(hwnd, (at.x, at.y));
    known && (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y)
}

/// Marks `button`, in physical pixels of the client area of `window`, as its maximize button, or
/// with `None` no longer.
pub(crate) fn set_maximize_button(window: &Window, button: Option<Rect>) {
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    let button = button.map(|r| RECT {
        left: r.x.round() as i32,
        top: r.y.round() as i32,
        right: r.right().round() as i32,
        bottom: r.bottom().round() as i32,
    });
    // SAFETY: `hwnd` is a live window of this thread; the data of our subclass is a `Caption`
    // it owns, freed in `WM_NCDESTROY` as the subclass is removed, when its entry here goes.
    unsafe {
        if let Some(data) = CAPTIONS.with(|c| c.borrow().get(&(hwnd as usize)).copied()) {
            (*data).button.set(button);
        } else if button.is_some() {
            let caption = Box::new(Caption::default());
            caption.button.set(button);
            let data = Box::into_raw(caption);
            if SetWindowSubclass(hwnd, Some(subclass), SUBCLASS, data as usize) != 0 {
                CAPTIONS.with(|c| c.borrow_mut().insert(hwnd as usize, data));
            } else {
                drop(Box::from_raw(data));
            }
        }
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: the data is the `Caption` the subclass was set with, alive until `WM_NCDESTROY`.
    let caption = unsafe { &*(data as *const Caption) };
    // SAFETY: passes a message on down the subclass chain of `hwnd`, to winit's window procedure.
    let next = |message: u32, wparam: WPARAM, lparam: LPARAM| unsafe {
        DefSubclassProc(hwnd, message, wparam, lparam)
    };
    let on_button = wparam == HTMAXBUTTON as WPARAM;
    // The system would handle presses on its own button, maximizing on release; the interface
    // handles them as on any other button.
    if let Some((message, held)) = client_button(message).filter(|_| on_button) {
        next(
            message,
            held,
            client_lparam(client(hwnd, screen_point(lparam))),
        );
        return 0;
    }
    match message {
        WM_NCHITTEST => {
            let hit = next(message, wparam, lparam);
            match hit == HTCLIENT as LRESULT && caption.over(hwnd, screen_point(lparam)) {
                true => HTMAXBUTTON as LRESULT,
                false => hit,
            }
        }
        WM_NCMOUSEMOVE if on_button => {
            // A leave when the pointer goes on outside the window, or back into the client area.
            track(hwnd, TME_LEAVE | TME_NONCLIENT);
            caption.hovered.set(true);
            next(
                WM_MOUSEMOVE,
                0,
                client_lparam(client(hwnd, screen_point(lparam))),
            );
            next(message, wparam, lparam)
        }
        // Off the button onto the rest of the frame, which the client area's leave doesn't see.
        WM_NCMOUSEMOVE => {
            if caption.hovered.take() {
                next(WM_MOUSELEAVE, 0, 0);
            }
            next(message, wparam, lparam)
        }
        // The pointer went onto the button: still in the window for the interface.
        WM_MOUSELEAVE => {
            let mut at = POINT { x: 0, y: 0 };
            // SAFETY: a valid out parameter.
            let known = unsafe { GetCursorPos(&mut at) } != 0;
            if known && caption.over(hwnd, (at.x, at.y)) {
                caption.rearm.set(true);
                return 0;
            }
            next(message, wparam, lparam)
        }
        // The pointer left the button for outside the window, not for the rest of it: it left
        // the window.
        WM_NCMOUSELEAVE => {
            if caption.hovered.get() && !in_client(hwnd) {
                caption.hovered.set(false);
                next(WM_MOUSELEAVE, 0, 0);
            }
            next(message, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            caption.hovered.set(false);
            if caption.rearm.take() {
                track(hwnd, TME_LEAVE);
            }
            next(message, wparam, lparam)
        }
        WM_NCDESTROY => {
            // SAFETY: removes this subclass from `hwnd`, then frees its data, which nothing uses
            // after this message.
            unsafe {
                RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS);
                drop(Box::from_raw(data as *mut Caption));
            }
            CAPTIONS.with(|c| c.borrow_mut().remove(&(hwnd as usize)));
            next(message, wparam, lparam)
        }
        _ => next(message, wparam, lparam),
    }
}
