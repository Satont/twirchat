//! What other programs drag over a window: files, text and links, through the drag destination of
//! the window's view, which also reports where the pointer is.
//!
//! winit registers the window for files alone and tells where nothing. The view is registered
//! too, and takes a drag first.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::CString;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use objc2::encode::{Encode, Encoding};
use objc2::ffi;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{class, msg_send, sel};
use winit::window::Window;

use super::clipboard::ns_string;
use super::{CGPoint, ns_view, rust_string};
use crate::platform::drops::{DropState, Drops, Hover, Kinds};

#[link(name = "AppKit", kind = "framework")]
// SAFETY: matches AppKit's symbols, global NSString pointers valid for the whole process.
unsafe extern "C" {
    static NSPasteboardTypeString: &'static AnyObject;
    static NSPasteboardTypeURL: &'static AnyObject;
    static NSPasteboardTypeFileURL: &'static AnyObject;
    static NSPasteboardURLReadingFileURLsOnlyKey: &'static AnyObject;
}

/// `NSDragOperationNone`, `Copy` and `Generic`: what the window answers, as it takes a copy of
/// what is dragged and never moves it away from its source.
const NONE: usize = 0;
const COPY: usize = 1;
const GENERIC: usize = 4;

struct Shared {
    state: DropState,
    /// Asks the window for a frame.
    redraw: Box<dyn Fn()>,
}

thread_local! {
    /// The drop target of each view that has one, by the view's address.
    static TARGETS: RefCell<HashMap<usize, Rc<Shared>>> = RefCell::default();
}

/// A window's drop target.
pub(crate) struct DropTarget {
    view: usize,
    shared: Rc<Shared>,
}

impl DropTarget {
    /// `None` where the window has no view.
    pub(crate) fn attach(window: &Arc<Window>) -> Option<DropTarget> {
        let view = ns_view(window)?;
        let drawn = Arc::clone(window);
        let shared = Rc::new(Shared {
            state: DropState::default(),
            redraw: Box::new(move || drawn.request_redraw()),
        });
        add_methods(view.class());
        register(view, &shared);
        Some(DropTarget {
            view: std::ptr::from_ref(view) as usize,
            shared,
        })
    }

    /// What was dragged over the window or dropped on it since the last call.
    pub(crate) fn take(&self) -> Option<Drops> {
        self.shared.state.take()
    }
}

impl Drop for DropTarget {
    fn drop(&mut self) {
        TARGETS.with_borrow_mut(|targets| targets.remove(&self.view));
        // SAFETY: the target is dropped with the window's platform features, so the view is
        // alive; unregistering a view that is not registered does nothing.
        unsafe {
            let view = self.view as *mut AnyObject;
            let _: () = msg_send![view, unregisterDraggedTypes];
        }
    }
}

/// Makes `view` take what it is sent: files, text and links.
fn register(view: &AnyObject, shared: &Rc<Shared>) {
    TARGETS.with_borrow_mut(|targets| {
        targets.insert(std::ptr::from_ref(view) as usize, Rc::clone(shared));
    });
    // The older name of files too, which some programs still write.
    let Some(files) = ns_string("NSFilenamesPboardType") else {
        return;
    };
    // SAFETY: public AppKit methods on the main thread, with valid NSStrings and an NSArray made
    // of them.
    unsafe {
        let types: *mut AnyObject = msg_send![class!(NSMutableArray), array];
        let _: () = msg_send![types, addObject: NSPasteboardTypeFileURL];
        let _: () = msg_send![types, addObject: &*files];
        let _: () = msg_send![types, addObject: NSPasteboardTypeString];
        let _: () = msg_send![types, addObject: NSPasteboardTypeURL];
        let _: () = msg_send![view, registerForDraggedTypes: types];
    }
}

/// Adds the drag destination methods to `class`, the view's: winit's, or one made from it for
/// the accessibility tree. `class_addMethod` adds only where the class has no such method itself,
/// so a class gets them once, nothing winit does is replaced and `NSView` is unchanged.
fn add_methods(class: &AnyClass) {
    let class: *mut AnyClass = std::ptr::from_ref(class).cast_mut();
    let signature = |returns: &Encoding| CString::new(format!("{returns}@:@")).ok();
    let (Some(operation), Some(none), Some(performed)) = (
        signature(&usize::ENCODING),
        signature(&Encoding::Void),
        signature(&Bool::ENCODING),
    ) else {
        return;
    };
    // SAFETY: `class` is a view class, valid for the process. Each function matches the types
    // given with its selector and, like `Imp`, is `extern "C-unwind"`.
    unsafe {
        let entered = std::mem::transmute::<
            extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize,
            Imp,
        >(dragging);
        let exited = std::mem::transmute::<
            extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject),
            Imp,
        >(dragging_exited);
        let perform = std::mem::transmute::<
            extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> Bool,
            Imp,
        >(perform_drag);
        let add =
            |name, imp, types: &CString| ffi::class_addMethod(class, name, imp, types.as_ptr());
        add(sel!(draggingEntered:), entered, &operation);
        add(sel!(draggingUpdated:), entered, &operation);
        add(sel!(draggingExited:), exited, &none);
        add(sel!(performDragOperation:), perform, &performed);
    }
}

/// The drop target of `view`.
fn target(view: *mut AnyObject) -> Option<Rc<Shared>> {
    TARGETS.with_borrow(|targets| targets.get(&(view as usize)).cloned())
}

/// The classes `board` is read as to get files: `NSURL`, of file URLs only. It reads what is
/// written as file URLs and as the older list of paths alike.
///
/// # Safety
///
/// Calls public Foundation methods; the result is a valid, autoreleased pair of objects.
unsafe fn file_query() -> (*mut AnyObject, *mut AnyObject) {
    // SAFETY: guaranteed by the caller.
    unsafe {
        let classes: *mut AnyObject = msg_send![class!(NSArray), arrayWithObject: class!(NSURL)];
        let yes: *mut AnyObject = msg_send![class!(NSNumber), numberWithBool: Bool::YES];
        let options: *mut AnyObject = msg_send![
            class!(NSDictionary),
            dictionaryWithObject: yes,
            forKey: NSPasteboardURLReadingFileURLsOnlyKey
        ];
        (classes, options)
    }
}

/// What a drag carries that the window takes. A drag of files may carry their names as text too,
/// which is not text to insert: files are not also text.
fn kinds(board: *mut AnyObject) -> Kinds {
    // SAFETY: a valid pasteboard; the queries are valid objects, the results a `BOOL` and an
    // NSString or nil.
    unsafe {
        let (classes, options) = file_query();
        let files: Bool = msg_send![board, canReadObjectForClasses: classes, options: options];
        let has = |name: &AnyObject| {
            let types: *mut AnyObject = msg_send![class!(NSArray), arrayWithObject: name];
            let found: *mut AnyObject = msg_send![board, availableTypeFromArray: types];
            !found.is_null()
        };
        let text = has(NSPasteboardTypeString) || has(NSPasteboardTypeURL);
        Kinds {
            files: files.as_bool(),
            text: text && !files.as_bool(),
        }
    }
}

/// The files of a drag, by their paths.
fn files(board: *mut AnyObject) -> Vec<PathBuf> {
    // SAFETY: a valid pasteboard; the list is nil or an NSArray of NSURLs, each with a path.
    unsafe {
        let (classes, options) = file_query();
        let list: *mut AnyObject =
            msg_send![board, readObjectsForClasses: classes, options: options];
        let Some(list) = list.as_ref() else {
            return Vec::new();
        };
        let count: usize = msg_send![list, count];
        (0..count)
            .map(|i| {
                let url: *mut AnyObject = msg_send![list, objectAtIndex: i];
                let path: *mut AnyObject = msg_send![url, path];
                PathBuf::from(rust_string(path))
            })
            .collect()
    }
}

/// The text of a drag, or the address of a link, with `\n` for line breaks.
fn text(board: *mut AnyObject) -> Option<String> {
    // SAFETY: a valid pasteboard; each result is an NSString or nil.
    let string = unsafe {
        let text: *mut AnyObject = msg_send![board, stringForType: NSPasteboardTypeString];
        if text.is_null() {
            msg_send![board, stringForType: NSPasteboardTypeURL]
        } else {
            text
        }
    };
    // SAFETY: as above.
    let text = unsafe { rust_string(string) }.replace("\r\n", "\n");
    (!text.is_empty()).then_some(text)
}

/// Where the drag is in `view`, in logical pixels from its top left.
fn place(view: *mut AnyObject, info: *mut AnyObject) -> (f32, f32) {
    // SAFETY: public AppKit methods on live objects; the view is flipped or not, and its height
    // is read for the one that is not.
    unsafe {
        let in_window: CGPoint = msg_send![info, draggingLocation];
        let at: CGPoint =
            msg_send![view, convertPoint: in_window, fromView: std::ptr::null_mut::<AnyObject>()];
        let flipped: Bool = msg_send![view, isFlipped];
        let y = if flipped.as_bool() {
            at.y
        } else {
            let bounds: super::CGRect = msg_send![view, bounds];
            bounds.h - at.y
        };
        (at.x as f32, y as f32)
    }
}

/// What the window answers a drag whose source allows `mask`: a copy, or what the source leaves
/// to the destination. Moving or linking is left to the source's other destinations.
fn operation(info: *mut AnyObject) -> usize {
    // SAFETY: the system passes a live dragging info.
    let mask: usize = unsafe { msg_send![info, draggingSourceOperationMask] };
    match mask {
        m if m & COPY != 0 => COPY,
        m if m & GENERIC != 0 => GENERIC,
        _ => NONE,
    }
}

/// The drag in `info` has entered the view or moved in it.
extern "C-unwind" fn dragging(view: *mut AnyObject, _: Sel, info: *mut AnyObject) -> usize {
    let Some(shared) = target(view) else {
        return NONE;
    };
    // SAFETY: the system passes a live dragging info.
    let board: *mut AnyObject = unsafe { msg_send![info, draggingPasteboard] };
    let (kinds, operation) = (kinds(board), operation(info));
    if !kinds.any() || operation == NONE {
        shared.state.left();
        (shared.redraw)();
        return NONE;
    }
    shared.state.over(Hover {
        kinds,
        at: place(view, info),
    });
    (shared.redraw)();
    operation
}

extern "C-unwind" fn dragging_exited(view: *mut AnyObject, _: Sel, _: *mut AnyObject) {
    if let Some(shared) = target(view) {
        shared.state.left();
        (shared.redraw)();
    }
}

extern "C-unwind" fn perform_drag(view: *mut AnyObject, _: Sel, info: *mut AnyObject) -> Bool {
    let Some(shared) = target(view) else {
        return Bool::NO;
    };
    // SAFETY: the system passes a live dragging info.
    let board: *mut AnyObject = unsafe { msg_send![info, draggingPasteboard] };
    let kinds = kinds(board);
    let files = if kinds.files {
        files(board)
    } else {
        Vec::new()
    };
    let text = if kinds.text { text(board) } else { None };
    let taken = !files.is_empty() || text.is_some();
    if taken {
        shared.state.dropped(files, text, place(view, info));
    } else {
        shared.state.left();
    }
    (shared.redraw)();
    Bool::new(taken)
}

#[cfg(test)]
mod tests;
