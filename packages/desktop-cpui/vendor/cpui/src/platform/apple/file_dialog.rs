//! macOS file dialogs: `NSOpenPanel` and `NSSavePanel`, run app-modal.
//!
//! winit forbids re-entry, so a one-shot run loop timer opens the dialog outside events.

use std::ffi::c_void;
use std::path::PathBuf;

use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};

use super::clipboard::ns_string;
use super::rust_string;
use crate::file_dialog::{FileDialog, FileDialogKind};
use crate::platform::Done;

const RESPONSE_OK: isize = 1;

#[link(name = "UniformTypeIdentifiers", kind = "framework")]
// SAFETY: only links the framework so `UTType` exists; declares no symbols.
unsafe extern "C" {}

#[repr(C)]
struct TimerContext {
    version: isize,
    info: *mut c_void,
    retain: Option<extern "C" fn(*const c_void) -> *const c_void>,
    release: Option<extern "C" fn(*const c_void)>,
    copy_description: Option<extern "C" fn(*const c_void) -> *const c_void>,
}

// SAFETY: matches CoreFoundation; `kCFRunLoopDefaultMode` is a global string valid for the whole
// process.
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const c_void;
    fn CFRunLoopGetMain() -> *mut c_void;
    fn CFAbsoluteTimeGetCurrent() -> f64;
    fn CFRunLoopTimerCreate(
        allocator: *const c_void,
        fire_date: f64,
        interval: f64,
        flags: usize,
        order: isize,
        callout: extern "C" fn(*mut c_void, *mut c_void),
        context: *mut TimerContext,
    ) -> *mut c_void;
    fn CFRunLoopAddTimer(run_loop: *mut c_void, timer: *mut c_void, mode: *const c_void);
    fn CFRelease(object: *const c_void);
}

struct Job {
    dialog: FileDialog,
    done: Done,
}

/// Opens `dialog` outside event handling and passes the result to `done`. Main thread only.
pub(crate) fn show(dialog: FileDialog, done: Done) {
    let job = Box::into_raw(Box::new(Job { dialog, done }));
    let mut context = TimerContext {
        version: 0,
        info: job.cast(),
        retain: None,
        release: None,
        copy_description: None,
    };
    // SAFETY: a one-shot timer is added to the main run loop on the main thread; the loop retains
    // it, so our reference is released. `run` takes back `job` and frees it, firing once. If
    // creation fails it is reclaimed here.
    unsafe {
        let now = CFAbsoluteTimeGetCurrent();
        let timer = CFRunLoopTimerCreate(std::ptr::null(), now, 0.0, 0, 0, run, &mut context);
        if timer.is_null() {
            let job = Box::from_raw(job);
            (job.done)(None);
            return;
        }
        CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopDefaultMode);
        CFRelease(timer);
    }
}

extern "C" fn run(_timer: *mut c_void, info: *mut c_void) {
    // SAFETY: `info` is the `Box<Job>` from `show`; the timer fires once, so it is reclaimed once.
    let job = unsafe { Box::from_raw(info.cast::<Job>()) };
    let paths = autoreleasepool(|_| present(&job.dialog));
    (job.done)(Some(paths.unwrap_or_default()));
}

/// Runs the dialog; `None` if cancelled.
fn present(dialog: &FileDialog) -> Option<Vec<PathBuf>> {
    let save = dialog.kind == FileDialogKind::SaveFile;
    // SAFETY: public AppKit methods on the main thread; objects live until the autorelease pool
    // drains, and string and array arguments are valid objects.
    unsafe {
        let panel: *mut AnyObject = if save {
            msg_send![class!(NSSavePanel), savePanel]
        } else {
            msg_send![class!(NSOpenPanel), openPanel]
        };
        let panel = panel.as_ref()?;
        if save {
            let _: () = msg_send![panel, setCanCreateDirectories: Bool::YES];
            if let Some(name) = dialog.file_name.as_deref().and_then(ns_string) {
                let _: () = msg_send![panel, setNameFieldStringValue: &*name];
            }
        } else {
            let folder = dialog.kind == FileDialogKind::OpenFolder;
            let many = dialog.kind == FileDialogKind::OpenFiles;
            let _: () = msg_send![panel, setCanChooseFiles: Bool::new(!folder)];
            let _: () = msg_send![panel, setCanChooseDirectories: Bool::new(folder)];
            let _: () = msg_send![panel, setAllowsMultipleSelection: Bool::new(many)];
        }
        if let Some(title) = dialog.title.as_deref().and_then(ns_string) {
            let _: () = msg_send![panel, setMessage: &*title];
        }
        if let Some(directory) =
            (dialog.directory.as_ref()).and_then(|d| ns_string(&d.to_string_lossy()))
        {
            let url: *mut AnyObject =
                msg_send![class!(NSURL), fileURLWithPath: &*directory, isDirectory: Bool::YES];
            if let Some(url) = url.as_ref() {
                let _: () = msg_send![panel, setDirectoryURL: url];
            }
        }
        if !dialog.filters.is_empty() {
            let uttype = class!(UTType);
            let types: *mut AnyObject = msg_send![class!(NSMutableArray), array];
            let extensions = dialog.filters.iter().flat_map(|f| &f.extensions);
            for extension in extensions.filter_map(|e| ns_string(e)) {
                let kind: *mut AnyObject =
                    msg_send![uttype, typeWithFilenameExtension: &*extension];
                if let Some(kind) = kind.as_ref() {
                    let _: () = msg_send![types, addObject: kind];
                }
            }
            let _: () = msg_send![panel, setAllowedContentTypes: types];
        }
        let response: isize = msg_send![panel, runModal];
        if response != RESPONSE_OK {
            return None;
        }
        let path = |url: *mut AnyObject| {
            let path: *mut AnyObject = msg_send![url, path];
            PathBuf::from(rust_string(path))
        };
        if save {
            let url: *mut AnyObject = msg_send![panel, URL];
            return (!url.is_null()).then(|| vec![path(url)]);
        }
        let urls: *mut AnyObject = msg_send![panel, URLs];
        let count: usize = msg_send![urls, count];
        let paths: Vec<PathBuf> =
            (0..count).map(|i| path(msg_send![urls, objectAtIndex: i])).collect();
        (!paths.is_empty()).then_some(paths)
    }
}
