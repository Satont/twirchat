//! Text the macOS input method commits directly on key press.

use std::cell::RefCell;
use std::ffi::{CStr, c_char};
use std::sync::OnceLock;

use objc2::ffi;
use objc2::runtime::{AnyObject, Bool, Imp, Sel};
use objc2::{class, msg_send, sel};
use winit::event::{ElementState, KeyEvent};
use winit::keyboard::Key;
use winit::window::Window;

use super::ns_view;

#[repr(C)]
#[derive(Clone, Copy)]
struct NSRange {
    location: usize,
    length: usize,
}

type InsertText = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, NSRange);

/// The original `insertText:replacementRange:`.
static ORIGINAL: OnceLock<InsertText> = OnceLock::new();

thread_local! {
    /// Inserted text of the current key press, not yet attached to its event.
    static INSERTED: RefCell<Option<String>> = const { RefCell::new(None) };
}

const KEY_DOWN: usize = 10;

/// Swizzles the content view's `insertText:replacementRange:` to capture text committed without
/// preedit, which winit does not dispatch (such as Chinese punctuation and full-width letters).
/// Call before the window receives keys.
pub(crate) fn capture_inserted_text(window: &Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
    let class = view.class();
    // SAFETY: `class` is valid; a missing method gives null, which is checked. `InsertText` matches
    // the method and, like `Imp`, is an `extern "C-unwind"` function pointer.
    ORIGINAL.get_or_init(|| unsafe {
        let method = ffi::class_getInstanceMethod(class, sel!(insertText:replacementRange:));
        let imp = std::mem::transmute::<InsertText, Imp>(insert_text);
        let original = (!method.is_null())
            .then(|| ffi::method_setImplementation(method, imp))
            .flatten();
        match original {
            Some(original) => std::mem::transmute::<Imp, InsertText>(original),
            None => skip_insert_text,
        }
    });
}

extern "C-unwind" fn skip_insert_text(_: *mut AnyObject, _: Sel, _: *mut AnyObject, _: NSRange) {}

extern "C-unwind" fn insert_text(
    this: *mut AnyObject,
    cmd: Sel,
    text: *mut AnyObject,
    range: NSRange,
) {
    // SAFETY: AppKit calls on the main thread; `this` is a valid content view and `text` an
    // NSString or NSAttributedString; `currentEvent` is null-checked; the string is copied at once.
    unsafe {
        let marked: Bool = msg_send![this, hasMarkedText];
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let event: *mut AnyObject = msg_send![app, currentEvent];
        let key_down = event.as_ref().is_some_and(|event| {
            let kind: usize = msg_send![event, type];
            kind == KEY_DOWN
        });
        if !marked.as_bool()
            && key_down
            && let Some(text) = text.as_ref()
        {
            let attributed: Bool = msg_send![text, isKindOfClass: class!(NSAttributedString)];
            let string: *mut AnyObject = if attributed.as_bool() {
                msg_send![text, string]
            } else {
                (text as *const AnyObject).cast_mut()
            };
            let inserted = string.as_ref().and_then(|s| {
                let utf8: *const c_char = msg_send![s, UTF8String];
                (!utf8.is_null()).then(|| CStr::from_ptr(utf8).to_string_lossy().into_owned())
            });
            INSERTED.with_borrow_mut(|slot| *slot = inserted);
        }
    }
    if let Some(original) = ORIGINAL.get() {
        original(this, cmd, text, range);
    }
}

/// Replaces the event's text with the inserted text.
pub(crate) fn with_inserted_text(mut event: KeyEvent) -> KeyEvent {
    if event.state != ElementState::Pressed {
        return event;
    }
    let inserted = INSERTED.with_borrow_mut(Option::take);
    if let Some(inserted) = inserted
        && let Some(text) = &event.text
        && text.as_str() != inserted
        && !inserted.chars().any(char::is_control)
    {
        let text = winit::keyboard::SmolStr::new(inserted);
        event.logical_key = Key::Character(text.clone());
        event.text = Some(text);
    }
    event
}
