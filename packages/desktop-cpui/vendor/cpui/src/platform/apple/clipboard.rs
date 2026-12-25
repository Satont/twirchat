//! Clipboard text and images: `NSPasteboard` on macOS, `UIPasteboard` on iOS.

use std::ffi::c_void;

use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};

use super::rust_string;

const UTF8: usize = 4;

#[cfg(target_os = "macos")]
#[link(name = "AppKit", kind = "framework")]
// SAFETY: matches AppKit's symbols, global NSString pointers valid for the whole process.
unsafe extern "C" {
    static NSPasteboardTypeString: &'static AnyObject;
    static NSPasteboardTypePNG: &'static AnyObject;
    static NSPasteboardTypeTIFF: &'static AnyObject;
    static NSPasteboardTypeFileURL: &'static AnyObject;
}

#[cfg(target_os = "ios")]
#[link(name = "UIKit", kind = "framework")]
// SAFETY: matches UIKit's declaration: a UIImage in, an autoreleased NSData or nil out.
unsafe extern "C" {
    fn UIImagePNGRepresentation(image: *mut AnyObject) -> *mut AnyObject;
}

/// `NSBitmapImageFileTypePNG`.
#[cfg(target_os = "macos")]
const PNG_FILE: usize = 4;

pub(super) fn ns_string(text: &str) -> Option<Retained<AnyObject>> {
    // SAFETY: the uninitialized `alloc` result is initialized at once; the bytes are valid for the
    // call with the right length; failure returns nil.
    unsafe {
        let string: Allocated<AnyObject> = msg_send![class!(NSString), alloc];
        let bytes = text.as_ptr().cast::<c_void>();
        msg_send![string, initWithBytes: bytes, length: text.len(), encoding: UTF8]
    }
}

pub(crate) fn text() -> Option<String> {
    // SAFETY: public pasteboard methods on the main thread; the result is nil or a valid NSString.
    unsafe {
        #[cfg(target_os = "macos")]
        let string: *mut AnyObject = {
            let board: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
            msg_send![board, stringForType: NSPasteboardTypeString]
        };
        #[cfg(target_os = "ios")]
        let string: *mut AnyObject = {
            let board: *mut AnyObject = msg_send![class!(UIPasteboard), generalPasteboard];
            msg_send![board, string]
        };
        (!string.is_null()).then(|| rust_string(string))
    }
}

/// The pasteboard's image as a PNG file: as it is, or converted from the TIFF that most macOS
/// apps copy, and on iOS from an image of any type. Copied files are not an image, though the
/// Finder adds their icon as TIFF.
pub(crate) fn image() -> Option<Vec<u8>> {
    autoreleasepool(|_| {
        // SAFETY: public pasteboard and image methods on the main thread; each result is checked
        // for nil, and the data is copied before the pool releases it.
        unsafe {
            #[cfg(target_os = "macos")]
            let png: *mut AnyObject = {
                let board: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
                let png: *mut AnyObject = msg_send![board, dataForType: NSPasteboardTypePNG];
                if png.is_null() {
                    let types: *mut AnyObject = msg_send![board, types];
                    let files: Bool = msg_send![types, containsObject: NSPasteboardTypeFileURL];
                    let tiff: *mut AnyObject = match files.as_bool() {
                        true => std::ptr::null_mut(),
                        false => msg_send![board, dataForType: NSPasteboardTypeTIFF],
                    };
                    if tiff.is_null() {
                        return None;
                    }
                    let image: *mut AnyObject =
                        msg_send![class!(NSBitmapImageRep), imageRepWithData: tiff];
                    if image.is_null() {
                        return None;
                    }
                    let none: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
                    msg_send![image, representationUsingType: PNG_FILE, properties: none]
                } else {
                    png
                }
            };
            #[cfg(target_os = "ios")]
            let png: *mut AnyObject = {
                let board: *mut AnyObject = msg_send![class!(UIPasteboard), generalPasteboard];
                // Checked without reading it, which asks the user for permission.
                let has: Bool = msg_send![board, hasImages];
                if !has.as_bool() {
                    return None;
                }
                let image: *mut AnyObject = msg_send![board, image];
                if image.is_null() {
                    return None;
                }
                UIImagePNGRepresentation(image)
            };
            if png.is_null() {
                return None;
            }
            let len: usize = msg_send![png, length];
            let bytes: *const c_void = msg_send![png, bytes];
            (!bytes.is_null()).then(|| std::slice::from_raw_parts(bytes.cast::<u8>(), len).to_vec())
        }
    })
}

pub(crate) fn set_text(text: &str) {
    let Some(string) = ns_string(text) else {
        return;
    };
    // SAFETY: public pasteboard methods on the main thread; `string` is a valid NSString.
    unsafe {
        #[cfg(target_os = "macos")]
        {
            let board: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
            let _: isize = msg_send![board, clearContents];
            let _: Bool = msg_send![board, setString: &*string, forType: NSPasteboardTypeString];
        }
        #[cfg(target_os = "ios")]
        {
            let board: *mut AnyObject = msg_send![class!(UIPasteboard), generalPasteboard];
            let _: () = msg_send![board, setString: &*string];
        }
    }
}

/// Copies a PNG file to the pasteboard: as it is, and on macOS also as the TIFF most apps read.
pub(crate) fn set_image(png: &[u8]) {
    autoreleasepool(|_| {
        // SAFETY: public pasteboard and image methods on the main thread; `png` outlives the copy
        // `NSData` makes of it, and each object is checked for nil before use.
        unsafe {
            let bytes = png.as_ptr().cast::<c_void>();
            let data: *mut AnyObject =
                msg_send![class!(NSData), dataWithBytes: bytes, length: png.len()];
            if data.is_null() {
                return;
            }
            #[cfg(target_os = "macos")]
            {
                let board: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
                let _: isize = msg_send![board, clearContents];
                let _: Bool = msg_send![board, setData: data, forType: NSPasteboardTypePNG];
                let image: *mut AnyObject =
                    msg_send![class!(NSBitmapImageRep), imageRepWithData: data];
                if !image.is_null() {
                    let tiff: *mut AnyObject = msg_send![image, TIFFRepresentation];
                    if !tiff.is_null() {
                        let _: Bool =
                            msg_send![board, setData: tiff, forType: NSPasteboardTypeTIFF];
                    }
                }
            }
            #[cfg(target_os = "ios")]
            {
                let Some(kind) = ns_string("public.png") else {
                    return;
                };
                let board: *mut AnyObject = msg_send![class!(UIPasteboard), generalPasteboard];
                let _: () = msg_send![board, setData: data, forPasteboardType: &*kind];
            }
        }
    });
}
