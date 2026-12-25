//! The integrated title bar of a macOS window: where its buttons are, and what a double click on
//! it does; and whether a window is zoomed.

use std::ffi::CString;

use objc2::encode::{Encode, Encoding};
use objc2::ffi;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{class, msg_send, sel};
use winit::window::Window;

use super::clipboard::ns_string;
use super::{CGRect, ns_view, rust_string};
use crate::window::TitleBarInsets;

/// `NSWindowStyleMaskTitled`.
const TITLED: usize = 1 << 0;
/// `NSWindowStyleMaskResizable`.
const RESIZABLE: usize = 1 << 3;
/// `NSWindowStyleMaskFullScreen`.
const FULL_SCREEN: usize = 1 << 14;
/// `NSWindowStyleMaskFullSizeContentView`.
const FULL_SIZE_CONTENT_VIEW: usize = 1 << 15;

/// `NSWindowButton`: close, minimize and zoom.
const BUTTONS: [usize; 3] = [0, 1, 2];

/// Leaves moving the window to CPUI. macOS moves a window by a press anywhere under its title
/// bar whose view allows it, as winit's view does, so a button in an integrated title bar would
/// move the window too. The method is added to winit's view class, not to `NSView`.
pub(crate) fn keep_window_drags(window: &Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
    let class: *const AnyClass = view.class();
    let Ok(types) = CString::new(format!("{}@:", Bool::ENCODING)) else {
        return;
    };
    // SAFETY: `class` is winit's view class, valid for the process. `class_addMethod` adds only
    // where the class itself has no such method, so it is added once and `NSView` is unchanged.
    // `cannot_move_window` matches the types given and, like `Imp`, is `extern "C-unwind"`.
    unsafe {
        let imp = std::mem::transmute::<extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool, Imp>(
            cannot_move_window,
        );
        let _ = ffi::class_addMethod(
            class.cast_mut(),
            sel!(mouseDownCanMoveWindow),
            imp,
            types.as_ptr(),
        );
    }
}

extern "C-unwind" fn cannot_move_window(_: *mut AnyObject, _: Sel) -> Bool {
    Bool::NO
}

/// The insets of `window`'s title bar; zero unless the content extends under it, or in full
/// screen.
pub(crate) fn title_bar_insets(window: &Window) -> TitleBarInsets {
    let Some(view) = ns_view(window) else {
        return TitleBarInsets::default();
    };
    // SAFETY: public AppKit methods on a live view's window, on the main thread; each object
    // returned is null-checked before it is messaged.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        let Some(ns_window) = ns_window.as_ref() else {
            return TitleBarInsets::default();
        };
        let mask: usize = msg_send![ns_window, styleMask];
        if mask & TITLED == 0 || mask & FULL_SCREEN != 0 {
            return TitleBarInsets::default();
        }
        // winit replaces the style mask when restoring decorations. Reapply the integrated
        // bar once the window is titled again, including after leaving full screen.
        if mask & FULL_SIZE_CONTENT_VIEW == 0 {
            let _: () = msg_send![ns_window, setStyleMask: mask | FULL_SIZE_CONTENT_VIEW];
            let _: () = msg_send![ns_window, setTitlebarAppearsTransparent: Bool::YES];
            let _: () = msg_send![ns_window, setTitleVisibility: 1_isize]; // NSWindowTitleHidden
            let _: Bool = msg_send![ns_window, makeFirstResponder: view];
        }
        let frame: CGRect = msg_send![ns_window, frame];
        let content: CGRect = msg_send![ns_window, contentLayoutRect];
        let height = (frame.h - content.h).max(0.0) as f32;
        // From the window's edge to past the last button, by as much again as before the first.
        let (mut first, mut last) = (f64::INFINITY, 0.0_f64);
        for kind in BUTTONS {
            let button: *mut AnyObject = msg_send![ns_window, standardWindowButton: kind];
            let Some(button) = button.as_ref() else {
                continue;
            };
            let hidden: bool = msg_send![button, isHidden];
            if !hidden {
                let rect: CGRect = msg_send![button, frame];
                (first, last) = (first.min(rect.x), last.max(rect.x + rect.w));
            }
        }
        let left = if first.is_finite() {
            (last + first.max(0.0)) as f32
        } else {
            0.0
        };
        TitleBarInsets::new(left, 0.0, height)
    }
}

/// What a double click on the title bar does, as set in System Settings.
pub(crate) enum DoubleClick {
    Zoom,
    Minimize,
    Nothing,
}

pub(crate) fn double_click() -> DoubleClick {
    let Some(key) = ns_string("AppleActionOnDoubleClick") else {
        return DoubleClick::Zoom;
    };
    // SAFETY: public Foundation methods; the result is nil or a valid NSString, copied at once.
    let action = unsafe {
        let defaults: *mut AnyObject = msg_send![class!(NSUserDefaults), standardUserDefaults];
        match defaults.as_ref() {
            Some(defaults) => rust_string(msg_send![defaults, stringForKey: &*key]),
            None => String::new(),
        }
    };
    match action.as_str() {
        "Minimize" => DoubleClick::Minimize,
        "None" => DoubleClick::Nothing,
        // Zoom, the default, also stands in for settings that cannot be performed here.
        _ => DoubleClick::Zoom,
    }
}

/// In logical pixels; `CGFloat` is 64-bit. `NSSize` is the same type on 64-bit macOS.
#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    w: f64,
    h: f64,
}

// SAFETY: matches CoreGraphics' 64-bit `CGSize`: two `double`s, `#[repr(C)]`, same order.
unsafe impl Encode for CGSize {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[Encoding::Double, Encoding::Double]);
}

/// Whether `window` is full screen, including while its transition is still running.
pub(crate) fn is_fullscreen(window: &Window) -> bool {
    let Some(view) = ns_view(window) else {
        return false;
    };
    // SAFETY: public AppKit methods on a live view's window, on the main thread.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        let Some(ns_window) = ns_window.as_ref() else {
            return false;
        };
        let mask: usize = msg_send![ns_window, styleMask];
        mask & FULL_SCREEN != 0
    }
}

/// Whether `window` is zoomed. The system tells only for a window with a title bar that may be
/// resized; winit gives any other window those for a moment, which replaces its views and can end
/// a text composition. Such a window is compared with the size zooming gives it instead: the
/// screen's visible frame, within the window's largest size.
pub(crate) fn is_zoomed(window: &Window) -> bool {
    let Some(view) = ns_view(window) else {
        return false;
    };
    // SAFETY: public AppKit methods on a live view's window, on the main thread; each object
    // returned is null-checked before it is messaged.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        let Some(ns_window) = ns_window.as_ref() else {
            return false;
        };
        let mask: usize = msg_send![ns_window, styleMask];
        if mask & (TITLED | RESIZABLE) == TITLED | RESIZABLE {
            return msg_send![ns_window, isZoomed];
        }
        let screen: *mut AnyObject = msg_send![ns_window, screen];
        let Some(screen) = screen.as_ref() else {
            return false;
        };
        let frame: CGRect = msg_send![ns_window, frame];
        let visible: CGRect = msg_send![screen, visibleFrame];
        let max: CGSize = msg_send![ns_window, maxSize];
        let same = |a: f64, b: f64| (a - b).abs() < 0.5;
        same(frame.w, visible.w.min(max.w)) && same(frame.h, visible.h.min(max.h))
    }
}
