use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use windows::Win32::Foundation::POINTL;
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropTarget, OleGetClipboard,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_POPUP};

use super::{DropState, Shared, Target};

/// A window without a frame, whose client area starts where it does.
fn window() -> windows_sys::Win32::Foundation::HWND {
    let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
    // SAFETY: a plain window of a system class, destroyed by the caller.
    unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            100,
            50,
            200,
            100,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    }
}

/// Puts the files on the clipboard, as a file manager does for a drag.
fn put_files(paths: &[&str]) {
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows_sys::Win32::UI::Shell::DROPFILES;

    let list: Vec<u16> =
        paths.iter().flat_map(|p| p.encode_utf16().chain([0])).chain([0]).collect();
    let header = std::mem::size_of::<DROPFILES>();
    // SAFETY: the memory is sized for the header and the list, filled before the clipboard takes
    // it over, and the clipboard is closed again.
    unsafe {
        let global = GlobalAlloc(GMEM_MOVEABLE, header + list.len() * 2);
        let ptr = GlobalLock(global).cast::<u8>();
        let files = DROPFILES {
            pFiles: header as u32,
            pt: std::mem::zeroed(),
            fNC: 0,
            fWide: 1,
        };
        ptr.cast::<DROPFILES>().write_unaligned(files);
        std::ptr::copy_nonoverlapping(list.as_ptr().cast::<u8>(), ptr.add(header), list.len() * 2);
        GlobalUnlock(global);
        assert!(OpenClipboard(std::ptr::null_mut()) != 0);
        EmptyClipboard();
        SetClipboardData(15, global);
        CloseClipboard();
    }
}

#[test]
fn what_is_dragged_over_a_window_is_reported_where_it_is_and_taken_on_a_drop() {
    let handle = window();
    assert!(!handle.is_null());
    let redraws = Rc::new(Cell::new(0));
    let counted = Rc::clone(&redraws);
    let shared = Rc::new(Shared {
        handle,
        scale: Box::new(|| 2.0),
        redraw: Box::new(move || counted.set(counted.get() + 1)),
        state: DropState::default(),
        kinds: Cell::default(),
    });
    let target: IDropTarget = Target(Rc::clone(&shared)).into();
    crate::platform::windows::set_text("a link\r\nsecond line");
    // SAFETY: the clipboard holds the text just put there.
    let data = unsafe { OleGetClipboard() }.expect("the clipboard as a data object");
    let keys = MODIFIERKEYS_FLAGS(0);
    // The window's client area starts at (100, 50): a point 20 pixels in is 10 logical pixels.
    let at = POINTL { x: 120, y: 70 };
    let mut effect = DROPEFFECT_COPY | DROPEFFECT_MOVE;

    // SAFETY: the target is ours, the data object is live and the effect is a valid pointer.
    unsafe { target.DragEnter(&data, keys, at, &mut effect) }.unwrap();
    assert_eq!(effect, DROPEFFECT_COPY, "taken as a copy, never a move");
    let drops = shared.state.take().unwrap();
    let hover = drops.hover.unwrap();
    assert_eq!((hover.kinds.files, hover.kinds.text), (false, true));
    assert_eq!(hover.at, (10.0, 10.0));
    assert!(redraws.get() > 0);

    let mut effect = DROPEFFECT_COPY;
    // SAFETY: as above.
    unsafe { target.Drop(&data, keys, at, &mut effect) }.unwrap();
    assert_eq!(effect, DROPEFFECT_COPY);
    let drops = shared.state.take().unwrap();
    assert_eq!(drops.hover, None);
    assert_eq!(drops.text.as_deref(), Some("a link\nsecond line"));
    assert_eq!(drops.at, Some((10.0, 10.0)));

    // Files come as paths.
    put_files(&["C:\\Temp\\a.txt", "C:\\Temp\\b.txt"]);
    // SAFETY: as above.
    let files = unsafe { OleGetClipboard() }.expect("the clipboard as a data object");
    let mut effect = DROPEFFECT_COPY;
    // SAFETY: as above.
    unsafe { target.DragEnter(&files, keys, at, &mut effect) }.unwrap();
    assert_eq!(
        shared.state.take().unwrap().hover.map(|h| (h.kinds.files, h.kinds.text)),
        Some((true, false))
    );
    // SAFETY: as above.
    unsafe { target.Drop(&files, keys, at, &mut effect) }.unwrap();
    let paths = shared.state.take().unwrap().files;
    assert_eq!(
        paths,
        [
            PathBuf::from("C:\\Temp\\a.txt"),
            PathBuf::from("C:\\Temp\\b.txt")
        ]
    );

    // A source that does not allow a copy gets none.
    let mut effect: DROPEFFECT = DROPEFFECT_MOVE;
    // SAFETY: as above.
    unsafe { target.DragEnter(&data, keys, at, &mut effect) }.unwrap();
    assert_eq!(effect, DROPEFFECT_NONE);
    assert_eq!(shared.state.take().unwrap().hover, None);

    // SAFETY: the window made above.
    unsafe { DestroyWindow(handle) };
}
