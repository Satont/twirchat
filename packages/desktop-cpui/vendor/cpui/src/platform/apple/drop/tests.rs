use std::cell::Cell;

use objc2::runtime::{AnyObject, ClassBuilder, Sel};
use objc2::{class, msg_send, sel};

use super::*;

thread_local! {
    /// The pasteboard and place the fake dragging info reports.
    static BOARD: Cell<usize> = const { Cell::new(0) };
    static PLACE: Cell<(f64, f64)> = const { Cell::new((0.0, 0.0)) };
    static MASK: Cell<usize> = const { Cell::new(COPY) };
}

extern "C-unwind" fn board(_: &AnyObject, _: Sel) -> *mut AnyObject {
    BOARD.get() as *mut AnyObject
}

extern "C-unwind" fn mask(_: &AnyObject, _: Sel) -> usize {
    MASK.get()
}

extern "C-unwind" fn location(_: &AnyObject, _: Sel) -> CGPoint {
    let (x, y) = PLACE.get();
    CGPoint { x, y }
}

/// An object that answers as the system's dragging info does.
fn info() -> *mut AnyObject {
    let name = c"CpuiTestDraggingInfo";
    let class = AnyClass::get(name).unwrap_or_else(|| {
        let mut builder = ClassBuilder::new(name, class!(NSObject)).expect("class name is free");
        // SAFETY: the functions match the selectors' types.
        unsafe {
            builder.add_method(
                sel!(draggingPasteboard),
                board as extern "C-unwind" fn(_, _) -> _,
            );
            builder.add_method(
                sel!(draggingSourceOperationMask),
                mask as extern "C-unwind" fn(_, _) -> _,
            );
            builder.add_method(
                sel!(draggingLocation),
                location as extern "C-unwind" fn(_, _) -> _,
            );
        }
        builder.register()
    });
    // SAFETY: a plain object, leaked for the test.
    unsafe { msg_send![class, new] }
}

#[test]
fn what_is_dragged_over_a_view_is_reported_where_it_is_and_taken_on_a_drop() {
    // SAFETY: public AppKit methods on live objects, on the one thread the test runs on.
    unsafe {
        let view: *mut AnyObject = msg_send![class!(NSView), alloc];
        let view: *mut AnyObject = msg_send![view, initWithFrame: super::super::CGRect { x: 0.0, y: 0.0, w: 200.0, h: 100.0 }];
        let shared = Rc::new(Shared {
            state: DropState::default(),
            redraw: Box::new(|| {}),
        });
        register(&*view, &shared);

        let board_: *mut AnyObject = msg_send![class!(NSPasteboard), pasteboardWithUniqueName];
        BOARD.set(board_ as usize);
        let _: isize = msg_send![board_, clearContents];
        let text = ns_string("a\r\nb").expect("a string");
        let _: Bool = msg_send![board_, setString: &*text, forType: NSPasteboardTypeString];

        // The view is not flipped, so y counts from the bottom: 30 from it is 70 from the top.
        PLACE.set((10.0, 30.0));
        assert_eq!(dragging(view, sel!(draggingEntered:), info()), COPY);
        let hover = shared.state.take().and_then(|d| d.hover).expect("hovering");
        assert_eq!(
            hover.kinds,
            Kinds {
                text: true,
                files: false
            }
        );
        assert_eq!(hover.at, (10.0, 70.0));

        assert!(perform_drag(view, sel!(performDragOperation:), info()).as_bool());
        let dropped = shared.state.take().expect("a drop");
        assert_eq!(dropped.hover, None);
        assert_eq!(dropped.text.as_deref(), Some("a\nb"));
        assert_eq!(dropped.at, Some((10.0, 70.0)));

        // Files are not also text, and a drag of neither is refused.
        let _: isize = msg_send![board_, clearContents];
        let url: *mut AnyObject =
            msg_send![class!(NSURL), fileURLWithPath: &*ns_string("/tmp/a.txt").expect("a string")];
        let urls: *mut AnyObject = msg_send![class!(NSArray), arrayWithObject: url];
        let _: Bool = msg_send![board_, writeObjects: urls];
        let _: Bool = msg_send![board_, setString: &*text, forType: NSPasteboardTypeString];
        assert_eq!(dragging(view, sel!(draggingEntered:), info()), COPY);
        let hover = shared.state.take().and_then(|d| d.hover).expect("hovering");
        assert_eq!(
            hover.kinds,
            Kinds {
                files: true,
                text: false
            }
        );
        assert!(perform_drag(view, sel!(performDragOperation:), info()).as_bool());
        assert_eq!(
            shared.state.take().expect("a drop").files,
            [PathBuf::from("/tmp/a.txt")]
        );

        // A source that allows only a move gets no answer, and an empty drag none either.
        MASK.set(16);
        assert_eq!(dragging(view, sel!(draggingEntered:), info()), NONE);
        MASK.set(GENERIC);
        assert_eq!(dragging(view, sel!(draggingEntered:), info()), GENERIC);
        let _: isize = msg_send![board_, clearContents];
        assert_eq!(dragging(view, sel!(draggingEntered:), info()), NONE);
        assert!(!perform_drag(view, sel!(performDragOperation:), info()).as_bool());

        TARGETS.with_borrow_mut(|targets| targets.remove(&(view as usize)));
        let _: () = msg_send![view, release];
    }
}
