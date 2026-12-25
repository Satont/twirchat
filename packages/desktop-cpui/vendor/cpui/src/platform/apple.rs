//! Apple features winit lacks: frame pacing, clipboard, text inserted by the IME on key press, file
//! dialogs, asking before quitting and the Dock (macOS), and system text field input (iOS).

// Scope: this module and its children. Every `unsafe` block has a `// SAFETY:` comment.
#![allow(unsafe_code)] // Objective-C messaging and runtime

mod clipboard;
#[cfg(target_os = "macos")]
mod delegate;
mod display_link;
#[cfg(target_os = "macos")]
pub(crate) mod dock;
#[cfg(target_os = "macos")]
mod drag;
#[cfg(target_os = "macos")]
mod drop;
#[cfg(target_os = "macos")]
mod file_dialog;
#[cfg(target_os = "macos")]
mod inserted;
#[cfg(target_os = "ios")]
mod text_field;
#[cfg(target_os = "macos")]
mod title_bar;

pub(crate) use clipboard::{
    image as clipboard_image, set_image as set_clipboard_image, set_text as set_clipboard_text,
    text as clipboard_text,
};
#[cfg(target_os = "macos")]
pub(crate) use delegate::{handle_app_events, watch_screens};
pub(crate) use display_link::DisplayLink;
#[cfg(target_os = "macos")]
pub(crate) use drag::drag_out;
#[cfg(target_os = "macos")]
pub(crate) use drop::DropTarget;
#[cfg(target_os = "macos")]
pub(crate) use file_dialog::show as show_file_dialog;
#[cfg(target_os = "macos")]
pub(crate) use inserted::{capture_inserted_text, with_inserted_text};
#[cfg(target_os = "ios")]
pub(crate) use text_field::{focus as focus_text_field, take_events as take_text_events};
#[cfg(target_os = "macos")]
pub(crate) use title_bar::{
    DoubleClick, double_click as title_bar_double_click, is_fullscreen, is_zoomed,
    keep_window_drags, title_bar_insets,
};

use std::ffi::{CStr, c_char};

use objc2::encode::{Encode, Encoding};
use objc2::msg_send;
use objc2::runtime::AnyObject;
#[cfg(target_os = "macos")]
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
#[cfg(target_os = "macos")]
use winit::window::Window;

/// In logical pixels; `CGFloat` is 64-bit. `NSRect` is the same type on 64-bit macOS.
#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

// SAFETY: matches CoreGraphics' 64-bit `CGRect`: `CGPoint` and `CGSize` of two `double`s each,
// `#[repr(C)]`, same order.
unsafe impl Encode for CGRect {
    const ENCODING: Encoding = Encoding::Struct(
        "CGRect",
        &[
            Encoding::Struct("CGPoint", &[Encoding::Double, Encoding::Double]),
            Encoding::Struct("CGSize", &[Encoding::Double, Encoding::Double]),
        ],
    );
}

/// In logical pixels.
#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

// SAFETY: matches CoreGraphics' 64-bit `CGPoint`: two `double`s, `#[repr(C)]`, same order.
#[cfg(target_os = "macos")]
unsafe impl Encode for CGPoint {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[Encoding::Double, Encoding::Double]);
}

/// In logical pixels.
#[cfg(target_os = "macos")]
#[repr(C)]
#[derive(Clone, Copy)]
struct CGSize {
    w: f64,
    h: f64,
}

// SAFETY: matches CoreGraphics' 64-bit `CGSize`: two `double`s, `#[repr(C)]`, same order.
#[cfg(target_os = "macos")]
unsafe impl Encode for CGSize {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[Encoding::Double, Encoding::Double]);
}

/// The points a wheel line scrolls, as the system's scroll views do: what the system gives a line
/// of a wheel event, 10 by default. Read once.
#[cfg(target_os = "macos")]
pub(crate) fn wheel_line() -> f32 {
    use std::ffi::c_void;
    use std::sync::OnceLock;
    /// `kCGEventSourceStateHIDSystemState`.
    const HID_SYSTEM_STATE: i32 = 1;
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceCreate(state: i32) -> *mut c_void;
        fn CGEventSourceGetPixelsPerLine(source: *mut c_void) -> f64;
        fn CFRelease(object: *const c_void);
    }
    static LINE: OnceLock<f32> = OnceLock::new();
    *LINE.get_or_init(|| {
        // SAFETY: the source is null-checked, read and released once.
        unsafe {
            let source = CGEventSourceCreate(HID_SYSTEM_STATE);
            if source.is_null() {
                return 10.0;
            }
            let line = CGEventSourceGetPixelsPerLine(source);
            CFRelease(source);
            if line > 0.0 { line as f32 } else { 10.0 }
        }
    })
}

/// The part of `monitor` windows go in, without the menu bar and the Dock, in physical pixels.
#[cfg(target_os = "macos")]
pub(crate) fn work_area(monitor: &winit::monitor::MonitorHandle) -> Option<cpui_render::Rect> {
    use objc2::class;
    use winit::platform::macos::MonitorHandleExtMacOS;
    let key = clipboard::ns_string("NSScreenNumber")?;
    // SAFETY: AppKit's screens on the main thread, where the event loop calls; the array is held
    // for the call, every object is null-checked, and `frame` and `visibleFrame` return NSRects.
    let (frame, visible) = unsafe {
        let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
        let screens = screens.as_ref()?;
        let count: usize = msg_send![screens, count];
        let screen = (0..count).find_map(|i| {
            let screen: *mut AnyObject = msg_send![screens, objectAtIndex: i];
            let screen = screen.as_ref()?;
            let device: *mut AnyObject = msg_send![screen, deviceDescription];
            let number: *mut AnyObject = msg_send![device.as_ref()?, objectForKey: &*key];
            let number: u32 = msg_send![number.as_ref()?, unsignedIntValue];
            (number == monitor.native_id()).then_some(screen)
        })?;
        let frame: CGRect = msg_send![screen, frame];
        let visible: CGRect = msg_send![screen, visibleFrame];
        (frame, visible)
    };
    // The bars' sizes in points; y runs up in AppKit.
    let left = visible.x - frame.x;
    let right = frame.x + frame.w - (visible.x + visible.w);
    let bottom = visible.y - frame.y;
    let top = frame.y + frame.h - (visible.y + visible.h);
    let (position, size, scale) = (monitor.position(), monitor.size(), monitor.scale_factor());
    Some(cpui_render::Rect::new(
        (f64::from(position.x) + left * scale) as f32,
        (f64::from(position.y) + top * scale) as f32,
        (f64::from(size.width) - (left + right) * scale) as f32,
        (f64::from(size.height) - (top + bottom) * scale) as f32,
    ))
}

#[cfg(target_os = "macos")]
fn ns_view(window: &Window) -> Option<&AnyObject> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return None;
    };
    // SAFETY: the handle is from a live winit window, so `ns_view` is a valid NSView, and callers
    // are on the main thread. The reference lives no longer than `window`.
    Some(unsafe { handle.ns_view.cast().as_ref() })
}

/// Shows `window` in front of the others without making it the key window, for one opened without
/// taking the keyboard: winit shows a window by making it key.
#[cfg(target_os = "macos")]
pub(crate) fn order_front(window: &Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
    // SAFETY: a public AppKit method on a live view's window, on the main thread; the window is
    // null-checked before it is messaged.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![view, window];
        if let Some(ns_window) = ns_window.as_ref() {
            let _: () = msg_send![ns_window, orderFront: std::ptr::null::<AnyObject>()];
        }
    }
}

/// Makes `child` a child window of `parent`: above it, hidden while it is minimized, moving with
/// it. A child window leaves its parent when it closes.
#[cfg(target_os = "macos")]
pub(crate) fn add_child(parent: &Window, child: &Window) {
    /// `NSWindowAbove`.
    const ABOVE: isize = 1;
    let (Some(parent), Some(child)) = (ns_view(parent), ns_view(child)) else {
        return;
    };
    // SAFETY: public AppKit methods on live views' windows, on the main thread; both windows are
    // null-checked before they are messaged.
    unsafe {
        let parent: *mut AnyObject = msg_send![parent, window];
        let child: *mut AnyObject = msg_send![child, window];
        if let (Some(parent), Some(child)) = (parent.as_ref(), child.as_ref()) {
            let _: () = msg_send![parent, addChildWindow: child, ordered: ABOVE];
        }
    }
}

/// Takes `window` out of its parent window, if it is a child window, so that it stays hidden when
/// the parent is ordered in.
#[cfg(target_os = "macos")]
pub(crate) fn remove_from_parent(window: &Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
    // SAFETY: public AppKit methods on a live view's window and its parent, on the main thread;
    // both are null-checked before they are messaged.
    unsafe {
        let child: *mut AnyObject = msg_send![view, window];
        let Some(child) = child.as_ref() else {
            return;
        };
        let parent: *mut AnyObject = msg_send![child, parentWindow];
        if let Some(parent) = parent.as_ref() {
            let _: () = msg_send![parent, removeChildWindow: child];
        }
    }
}

/// Copies an `NSString`; null is empty.
///
/// # Safety
///
/// `string` is null or points to a valid `NSString`.
pub(crate) unsafe fn rust_string(string: *mut AnyObject) -> String {
    // SAFETY: guaranteed by the caller; `UTF8String` lives until the string is freed and is copied
    // at once after the null check.
    unsafe {
        let Some(string) = string.as_ref() else {
            return String::new();
        };
        let utf8: *const c_char = msg_send![string, UTF8String];
        if utf8.is_null() {
            String::new()
        } else {
            CStr::from_ptr(utf8).to_string_lossy().into_owned()
        }
    }
}

/// The text size of iOS as a scale: the body text size of the preferred content size category
/// over that of the default, Large.
#[cfg(target_os = "ios")]
pub(crate) fn text_scale() -> f32 {
    use objc2::class;
    // SAFETY: called on the main thread, as UIKit requires; `preferredContentSizeCategory` is an
    // `NSString`, copied at once.
    let category = unsafe {
        let app: *mut AnyObject = msg_send![class!(UIApplication), sharedApplication];
        if app.is_null() {
            return 1.0;
        }
        let category: *mut AnyObject = msg_send![app, preferredContentSizeCategory];
        rust_string(category)
    };
    // Body text in points, as UIKit sets it for each category.
    let body = match category.strip_prefix("UICTContentSizeCategory") {
        Some("XS") => 14.0,
        Some("S") => 15.0,
        Some("M") => 16.0,
        Some("XL") => 19.0,
        Some("XXL") => 21.0,
        Some("XXXL") => 23.0,
        Some("AccessibilityM") => 28.0,
        Some("AccessibilityL") => 33.0,
        Some("AccessibilityXL") => 40.0,
        Some("AccessibilityXXL") => 47.0,
        Some("AccessibilityXXXL") => 53.0,
        _ => 17.0,
    };
    body / 17.0
}
