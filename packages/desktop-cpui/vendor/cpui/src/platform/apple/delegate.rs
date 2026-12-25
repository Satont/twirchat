//! Application delegate methods winit does not implement (macOS): quitting asks the application
//! first, as closing a window does, and opening the running application again tells it.

use std::ffi::{CStr, CString};
use std::sync::OnceLock;

use objc2::encode::Encode;
use objc2::ffi;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{class, msg_send, sel};

type Callback = OnceLock<Box<dyn Fn() + Send + Sync>>;

/// Called instead of terminating.
static QUIT: Callback = OnceLock::new();
/// Called when the application is opened again, such as from the Dock.
static REOPEN: Callback = OnceLock::new();
/// Called when the screens or their work areas change.
static SCREENS: Callback = OnceLock::new();

/// `NSApplicationTerminateReply`.
const TERMINATE_CANCEL: usize = 0;
const TERMINATE_NOW: usize = 1;

/// Four-character codes of the quit Apple event and its reason (`kAEQuitReason`).
const CORE_EVENT_CLASS: u32 = u32::from_be_bytes(*b"aevt");
const QUIT_APPLICATION: u32 = u32::from_be_bytes(*b"quit");
const QUIT_REASON: u32 = u32::from_be_bytes(*b"why?");

/// Reasons the system quits applications as a session ends: log out, restart or shut down, with
/// or without its confirmation dialog, and quit all.
const SESSION_END: [u32; 7] = [
    u32::from_be_bytes(*b"logo"),
    u32::from_be_bytes(*b"rlgo"),
    u32::from_be_bytes(*b"rrst"),
    u32::from_be_bytes(*b"rest"),
    u32::from_be_bytes(*b"rsdn"),
    u32::from_be_bytes(*b"shut"),
    u32::from_be_bytes(*b"quia"),
];

type ShouldTerminate = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize;
type ShouldReopen = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Bool) -> Bool;
type Notified = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

/// Adds `applicationShouldTerminate:` and `applicationShouldHandleReopen:hasVisibleWindows:` to
/// the application delegate, so that the Quit menu item, Command + Q and the Dock call `quit`
/// instead of terminating, and opening the running application again, such as from the Dock,
/// calls `reopen`.
///
/// The reply to a quit cannot wait for the application: while it waits, the system runs a run
/// loop mode in which winit dispatches no events. So the quit is cancelled and `quit` decides
/// whether to exit. A logout, restart or shutdown terminates at once, since cancelling it would
/// stop the system's quit, with a message that the application interrupted it, even when the
/// application agrees. Call on the main thread after the event loop is built.
pub(crate) fn handle_app_events(
    quit: impl Fn() + Send + Sync + 'static,
    reopen: impl Fn() + Send + Sync + 'static,
) {
    if QUIT.set(Box::new(quit)).is_err() || REOPEN.set(Box::new(reopen)).is_err() {
        return;
    }
    let reopen_types = CString::new(format!("{}@:@{}", Bool::ENCODING, Bool::ENCODING));
    // SAFETY: on the main thread. The signatures and their encodings (the return type, self,
    // _cmd, then the arguments) match the delegate methods, and `ShouldTerminate` and
    // `ShouldReopen`, like `Imp`, are `extern "C-unwind"` function pointers.
    unsafe {
        let terminate = std::mem::transmute::<ShouldTerminate, Imp>(should_terminate);
        add_to_delegate(sel!(applicationShouldTerminate:), terminate, c"Q@:@");
        let reopen = std::mem::transmute::<ShouldReopen, Imp>(should_reopen);
        let selector = sel!(applicationShouldHandleReopen:hasVisibleWindows:);
        add_to_delegate(selector, reopen, &reopen_types.expect("no interior nul"));
    }
}

/// Calls `changed` when screens are connected, removed or rearranged, or the menu bar or the Dock
/// changes their work areas, as the system tells the application delegate through
/// `applicationDidChangeScreenParameters:`. Call on the main thread after the event loop is built.
pub(crate) fn watch_screens(changed: impl Fn() + Send + Sync + 'static) {
    if SCREENS.set(Box::new(changed)).is_err() {
        return;
    }
    // SAFETY: on the main thread; `Notified`, like `Imp`, is an `extern "C-unwind"` function
    // pointer, matching the method's encoding: no return value, self, _cmd and the notification.
    unsafe {
        let screens = std::mem::transmute::<Notified, Imp>(screens_changed);
        add_to_delegate(
            sel!(applicationDidChangeScreenParameters:),
            screens,
            c"v@:@",
        );
    }
}

/// Adds the method `imp` with the type encoding `types` to the class of the application
/// delegate. Adding fails and changes nothing if the class already implements the method.
///
/// # Safety
///
/// On the main thread, with `imp` matching `types`.
unsafe fn add_to_delegate(selector: Sel, imp: Imp, types: &CStr) {
    // SAFETY: on the main thread, as the caller ensures; the delegate is null-checked and its
    // class is valid.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: *mut AnyObject = msg_send![app, delegate];
        if delegate.is_null() {
            return;
        }
        let class = ffi::object_getClass(delegate);
        ffi::class_addMethod(class.cast_mut(), selector, imp, types.as_ptr());
    }
}

extern "C-unwind" fn screens_changed(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {
    if let Some(changed) = SCREENS.get() {
        changed();
    }
}

/// Lets the system go on as usual: it shows the windows that are open.
extern "C-unwind" fn should_reopen(_: *mut AnyObject, _: Sel, _: *mut AnyObject, _: Bool) -> Bool {
    if let Some(reopen) = REOPEN.get() {
        reopen();
    }
    Bool::YES
}

extern "C-unwind" fn should_terminate(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> usize {
    match QUIT.get() {
        Some(request) if !quit_reason().is_some_and(|reason| SESSION_END.contains(&reason)) => {
            request();
            TERMINATE_CANCEL
        }
        _ => TERMINATE_NOW,
    }
}

/// The reason of the quit Apple event being handled. `None` for Command + Q and the Quit menu item,
/// which send no event, and for the Dock, whose event gives no reason.
///
/// Applications read the reason as an attribute of type `typeType`, though the headers call it a
/// parameter: both are read, and an enumerated value is accepted too.
fn quit_reason() -> Option<u32> {
    // SAFETY: AppKit calls the delegate on the main thread; every returned object is
    // null-checked before use and only read during this call.
    unsafe {
        let manager: *mut AnyObject =
            msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let event: *mut AnyObject = msg_send![manager.as_ref()?, currentAppleEvent];
        let event = event.as_ref()?;
        let class: u32 = msg_send![event, eventClass];
        let id: u32 = msg_send![event, eventID];
        if class != CORE_EVENT_CLASS || id != QUIT_APPLICATION {
            return None;
        }
        let mut reason: *mut AnyObject =
            msg_send![event, attributeDescriptorForKeyword: QUIT_REASON];
        if reason.is_null() {
            reason = msg_send![event, paramDescriptorForKeyword: QUIT_REASON];
        }
        let reason = reason.as_ref()?;
        let code: u32 = msg_send![reason, typeCodeValue];
        let code = if code == 0 {
            msg_send![reason, enumCodeValue]
        } else {
            code
        };
        (code != 0).then_some(code)
    }
}
