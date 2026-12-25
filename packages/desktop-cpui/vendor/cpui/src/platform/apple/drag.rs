//! Dragging text or files out of a window to another program, with a dragging session of the
//! window's view: the system runs the drag and reports how it ended.

use std::cell::{OnceCell, RefCell};
use std::sync::{Arc, OnceLock};

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};
use winit::window::Window;

use super::clipboard::ns_string;
use super::{CGPoint, CGRect, CGSize, ns_view};
use crate::drag_out::{DragEnd, DragImage, DragOut, Later};

#[link(name = "AppKit", kind = "framework")]
// SAFETY: matches AppKit's symbol, a global NSString valid for the whole process.
unsafe extern "C" {
    static NSDeviceRGBColorSpace: &'static AnyObject;
}

/// `NSDragOperationCopy` and `NSEventTypeLeftMouseDown`.
const COPY: usize = 1;
const LEFT_MOUSE_DOWN: usize = 1;

/// What runs when a session ends.
type Done = Box<dyn FnOnce(DragEnd)>;

thread_local! {
    /// What runs when the session in progress ends.
    static SESSION: RefCell<Option<Done>> = const { RefCell::new(None) };
    /// The source of every session: it holds nothing of its own, and lives as long as the thread,
    /// as the session does not keep it alive.
    static SOURCE: OnceCell<Retained<AnyObject>> = const { OnceCell::new() };
    /// The files made as the drop asks for them, and the providers of their items, one each in
    /// the order of the files. An item does not keep its provider alive, so they stay until the
    /// next drag, in case the program takes its data after this one ended.
    static LATER: RefCell<Option<(Later, Vec<Retained<AnyObject>>)>> = const { RefCell::new(None) };
}

/// The class of the objects that make the file of a dragged item as a program takes it.
fn provider_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let mut class = ClassBuilder::new(c"CpuiFileProvider", class!(NSObject))?;
        type Provide = extern "C-unwind" fn(
            *mut AnyObject,
            Sel,
            *mut AnyObject,
            *mut AnyObject,
            *mut AnyObject,
        );
        if let Some(protocol) = AnyProtocol::get(c"NSPasteboardItemDataProvider") {
            class.add_protocol(protocol);
        }
        // SAFETY: the signature matches `Provide`, that of the method of
        // `NSPasteboardItemDataProvider`.
        unsafe {
            class.add_method(
                sel!(pasteboard:item:provideDataForType:),
                provide as Provide,
            );
        }
        Some(class.register())
    })
}

/// Gives the item the file URL of its path, which the first item to be asked makes.
extern "C-unwind" fn provide(
    this: *mut AnyObject,
    _: Sel,
    _: *mut AnyObject,
    item: *mut AnyObject,
    kind: *mut AnyObject,
) {
    let path = LATER.with_borrow(|later| {
        let (later, providers) = later.as_ref()?;
        let index = providers.iter().position(|p| Retained::as_ptr(p).cast_mut() == this)?;
        later.paths().into_iter().nth(index)
    });
    let Some(path) = path else { return };
    // SAFETY: public AppKit and Foundation methods on the main thread; `item` and `kind` are live
    // objects the system passes for the call, and the URL string is a new object.
    unsafe {
        let Some(path) = ns_string(&path.to_string_lossy()) else {
            return;
        };
        let url: *mut AnyObject = msg_send![class!(NSURL), fileURLWithPath: &*path];
        if url.is_null() {
            return;
        }
        let text: *mut AnyObject = msg_send![url, absoluteString];
        let _: bool = msg_send![item, setString: text, forType: kind];
    }
}

/// The items of `later`'s files, which make their paths as a program takes them.
fn lazy_items(later: &Later) -> Option<Vec<Retained<AnyObject>>> {
    let class = provider_class()?;
    let mut providers = Vec::new();
    let mut items = Vec::new();
    // SAFETY: public AppKit and Foundation methods on the main thread, with live objects. The
    // provider is kept in `LATER`, as the item does not keep it.
    unsafe {
        let kind = ns_string("public.file-url")?;
        let kinds: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*kind];
        for _ in 0..later.count() {
            let provider: Retained<AnyObject> = msg_send![class, new];
            let item: Allocated<AnyObject> = msg_send![class!(NSPasteboardItem), alloc];
            let item: Retained<AnyObject> = msg_send![item, init];
            let set: bool = msg_send![&*item, setDataProvider: &*provider, forTypes: &*kinds];
            if !set {
                return None;
            }
            providers.push(provider);
            items.push(item);
        }
    }
    LATER.set(Some((later.clone(), providers)));
    Some(items)
}

/// The class of the object that tells the system what a drag allows and hears how it ended.
fn source_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    *CLASS.get_or_init(|| {
        let mut class = ClassBuilder::new(c"CpuiDragSource", class!(NSObject))?;
        type Mask = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, isize) -> usize;
        type Ended = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, CGPoint, usize);
        // SAFETY: the signatures match `Mask` and `Ended`, those of the methods of
        // `NSDraggingSource`.
        unsafe {
            class.add_method(
                sel!(draggingSession:sourceOperationMaskForDraggingContext:),
                mask as Mask,
            );
            class.add_method(
                sel!(draggingSession:endedAtPoint:operation:),
                ended as Ended,
            );
        }
        Some(class.register())
    })
}

/// A copy, to other programs and to this window: what is dragged is never moved away.
extern "C-unwind" fn mask(_: *mut AnyObject, _: Sel, _: *mut AnyObject, _: isize) -> usize {
    COPY
}

extern "C-unwind" fn ended(
    _: *mut AnyObject,
    _: Sel,
    _: *mut AnyObject,
    _: CGPoint,
    operation: usize,
) {
    if let Some(session) = SESSION.with_borrow_mut(Option::take) {
        let end = if operation == 0 {
            DragEnd::Cancelled
        } else {
            DragEnd::Dropped
        };
        session(end);
    }
}

/// The picture as an `NSImage` of the size it has in logical pixels.
fn ns_image(image: &DragImage) -> Option<Retained<AnyObject>> {
    let (width, height) = (image.width as usize, image.height as usize);
    // SAFETY: public AppKit methods on the main thread. The representation is 8 bits for each of
    // 4 channels, premultiplied, with rows that follow each other; its buffer is `width * height * 4`
    // bytes, which the pixels fill. The image keeps the representation.
    unsafe {
        let rep: Allocated<AnyObject> = msg_send![class!(NSBitmapImageRep), alloc];
        let rep: Retained<AnyObject> = msg_send![
            rep,
            initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(),
            pixelsWide: width as isize,
            pixelsHigh: height as isize,
            bitsPerSample: 8isize,
            samplesPerPixel: 4isize,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: NSDeviceRGBColorSpace,
            bytesPerRow: 0isize,
            bitsPerPixel: 0isize
        ];
        let data: *mut u8 = msg_send![&*rep, bitmapData];
        if data.is_null() {
            return None;
        }
        let bytes_per_row: isize = msg_send![&*rep, bytesPerRow];
        for (y, row) in image.pixels.chunks_exact(width).enumerate().take(height) {
            let out = data.offset(y as isize * bytes_per_row);
            for (x, &pixel) in row.iter().enumerate() {
                let [a, r, g, b] = pixel.to_be_bytes();
                out.add(x * 4).copy_from_nonoverlapping([r, g, b, a].as_ptr(), 4);
            }
        }
        let (w, h) = image.logical_size();
        let picture: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        let picture: Retained<AnyObject> = msg_send![picture, initWithSize: CGSize { w, h }];
        let _: () = msg_send![&*picture, addRepresentation: &*rep];
        Some(picture)
    }
}

/// An image that shows nothing.
fn blank_image() -> Option<Retained<AnyObject>> {
    // SAFETY: public AppKit methods on the main thread.
    unsafe {
        let image: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        msg_send![image, initWithSize: CGSize { w: 1.0, h: 1.0 }]
    }
}

/// Starts dragging `out` from the window's view, from `at` in logical pixels, and calls `done`
/// when the system ends the drag. Returns `false`, without calling it, where there is nothing to
/// start.
pub(crate) fn drag_out(
    window: &Arc<Window>,
    out: &DragOut,
    image: Option<&DragImage>,
    at: (f32, f32),
    done: Done,
) -> bool {
    let Some(view) = ns_view(window) else {
        return false;
    };
    let Some(class) = source_class() else {
        return false;
    };
    if SESSION.with_borrow(Option::is_some) {
        return false;
    }
    // SAFETY: public AppKit and Foundation methods on the main thread, with live objects. The
    // view is not flipped, so its height turns a position from the top into one from the bottom.
    // The event is made as a press at the pointer, which the session needs to begin; the system
    // follows the real button from there.
    unsafe {
        let bounds: CGRect = msg_send![view, bounds];
        let in_view = CGPoint {
            x: f64::from(at.0),
            y: bounds.h - f64::from(at.1),
        };
        let ns_window: *mut AnyObject = msg_send![view, window];
        if ns_window.is_null() {
            return false;
        }
        let number: isize = msg_send![ns_window, windowNumber];
        let in_window: CGPoint =
            msg_send![view, convertPoint: in_view, toView: std::ptr::null_mut::<AnyObject>()];
        let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
        let time: f64 = msg_send![info, systemUptime];
        let event: *mut AnyObject = msg_send![
            class!(NSEvent),
            mouseEventWithType: LEFT_MOUSE_DOWN,
            location: in_window,
            modifierFlags: 0usize,
            timestamp: time,
            windowNumber: number,
            context: std::ptr::null_mut::<AnyObject>(),
            eventNumber: 0isize,
            clickCount: 1isize,
            pressure: 1.0f32
        ];
        if event.is_null() {
            return false;
        }
        // Every item needs a picture, and AppKit raises an exception for one without: a blank one
        // where the drag has none.
        let picture = image.and_then(ns_image).or_else(blank_image);
        let Some(picture) = picture else {
            return false;
        };
        let (w, h) = image.map_or((1.0, 1.0), DragImage::logical_size);
        // The picture is centered on the pointer.
        let frame = CGRect {
            x: in_view.x - w / 2.0,
            y: in_view.y - h / 2.0,
            w,
            h,
        };
        let mut writers: Vec<Retained<AnyObject>> = Vec::new();
        for path in &out.files {
            let Some(path) = ns_string(&path.to_string_lossy()) else {
                continue;
            };
            let url: Option<Retained<AnyObject>> =
                msg_send![class!(NSURL), fileURLWithPath: &*path];
            writers.extend(url);
        }
        writers.extend(out.later.as_ref().and_then(lazy_items).into_iter().flatten());
        writers.extend(out.text.as_deref().filter(|t| !t.is_empty()).and_then(ns_string));
        if writers.is_empty() {
            return false;
        }
        let items: *mut AnyObject = msg_send![class!(NSMutableArray), array];
        for writer in &writers {
            let item: Allocated<AnyObject> = msg_send![class!(NSDraggingItem), alloc];
            let item: Retained<AnyObject> = msg_send![item, initWithPasteboardWriter: &**writer];
            // The same picture on each, one over the other, so that they show as one.
            let _: () = msg_send![&*item, setDraggingFrame: frame, contents: &*picture];
            let _: () = msg_send![items, addObject: &*item];
        }
        let source = SOURCE.with(|source| {
            let source = source.get_or_init(|| msg_send![class, new]);
            Retained::as_ptr(source).cast_mut()
        });
        SESSION.set(Some(done));
        let session: *mut AnyObject = msg_send![
            view,
            beginDraggingSessionWithItems: items,
            event: event,
            source: source
        ];
        if session.is_null() {
            SESSION.set(None);
            return false;
        }
    }
    true
}
