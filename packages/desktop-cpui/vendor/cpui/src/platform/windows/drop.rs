//! What other programs drag over a window: files, text and links, through a drop target of the
//! window's own, which also reports where the pointer is.
//!
//! The window is made without winit's drop target, which reports files alone and not where.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use windows::Win32::Foundation::{HWND as ComWindow, POINTL};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    CF_HDROP, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget,
    IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::{Ref, implement};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use winit::window::Window;

use super::hwnd;
use crate::platform::drops::{DropState, Drops, Hover, Kinds};

/// Starts OLE on this thread, once: dragging needs it, and it is not started for a window whose
/// drag and drop is off. `false` if the thread is set up for something that excludes it.
pub(super) fn init_ole() -> bool {
    thread_local! {
        static STARTED: Cell<Option<bool>> = const { Cell::new(None) };
    }
    STARTED.with(|started| {
        let ok = started.get().unwrap_or_else(|| {
            // SAFETY: the call has no preconditions beyond being made on the thread it is for.
            unsafe { OleInitialize(None) }.is_ok()
        });
        started.set(Some(ok));
        ok
    })
}

struct Shared {
    handle: HWND,
    /// The window's scale, which turns the pixels of the screen into logical ones.
    scale: Box<dyn Fn() -> f32>,
    /// Asks the window for a frame.
    redraw: Box<dyn Fn()>,
    state: DropState,
    /// What the drag over the window carries, from its entering.
    kinds: Cell<Kinds>,
}

impl Shared {
    /// Where a point of the screen is in the window, in logical pixels.
    fn at(&self, pt: &POINTL) -> (f32, f32) {
        let mut point = POINT { x: pt.x, y: pt.y };
        // SAFETY: the window is live, and `point` is a valid POINT to convert in place.
        unsafe { ScreenToClient(self.handle, &mut point) };
        let scale = (self.scale)();
        (point.x as f32 / scale, point.y as f32 / scale)
    }
}

#[implement(IDropTarget)]
struct Target(Rc<Shared>);

/// A window's drop target.
pub(crate) struct DropTarget {
    shared: Rc<Shared>,
}

impl DropTarget {
    /// `None` where the window could not take a drop target.
    pub(crate) fn attach(window: &Arc<Window>) -> Option<DropTarget> {
        let handle = hwnd(window)?;
        let (scaled, drawn) = (Arc::clone(window), Arc::clone(window));
        let shared = Rc::new(Shared {
            handle,
            scale: Box::new(move || scaled.scale_factor() as f32),
            redraw: Box::new(move || drawn.request_redraw()),
            state: DropState::default(),
            kinds: Cell::default(),
        });
        let target: IDropTarget = Target(Rc::clone(&shared)).into();
        if !init_ole() {
            return None;
        }
        // SAFETY: on the thread of the window, whose drop target winit was told not to make; the
        // target lives as long as the registration, which `Drop` ends.
        unsafe {
            RegisterDragDrop(ComWindow(handle), &target).ok()?;
        }
        Some(DropTarget { shared })
    }

    /// What was dragged over the window or dropped on it since the last call.
    pub(crate) fn take(&self) -> Option<Drops> {
        self.shared.state.take()
    }
}

impl Drop for DropTarget {
    fn drop(&mut self) {
        // SAFETY: the window's own registration, made by `attach`.
        unsafe {
            let _ = RevokeDragDrop(ComWindow(self.shared.handle));
        }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let kinds = data.as_ref().map(kinds_of).unwrap_or_default();
        self.0.kinds.set(kinds);
        self.hover(pt, effect);
        Ok(())
    }

    fn DragOver(
        &self,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        self.hover(pt, effect);
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        self.0.kinds.take();
        self.0.state.left();
        (self.0.redraw)();
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let kinds = self.0.kinds.take();
        // SAFETY: the system passes a valid pointer for the effect.
        let allowed = unsafe { *effect };
        if let Some(data) =
            data.as_ref().filter(|_| kinds.any() && allowed.0 & DROPEFFECT_COPY.0 != 0)
        {
            let files = if kinds.files {
                files_of(data)
            } else {
                Vec::new()
            };
            let text = if kinds.text { text_of(data) } else { None };
            self.0.state.dropped(files, text, self.0.at(pt));
            // SAFETY: as above.
            unsafe { *effect = DROPEFFECT_COPY };
        } else {
            self.0.state.left();
            // SAFETY: as above.
            unsafe { *effect = DROPEFFECT_NONE };
        }
        (self.0.redraw)();
        Ok(())
    }
}

impl Target_Impl {
    /// Reports where the drag is, and takes it as a copy if it carries what the window takes:
    /// never as a move, which would have the source delete what the app may not have used.
    fn hover(&self, pt: &POINTL, effect: *mut DROPEFFECT) {
        let kinds = self.0.kinds.get();
        // SAFETY: the system passes a valid pointer for the effect.
        let allowed = unsafe { *effect };
        let takes = kinds.any() && allowed.0 & DROPEFFECT_COPY.0 != 0;
        // SAFETY: as above.
        unsafe {
            *effect = if takes {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            }
        };
        if takes {
            let at = self.0.at(pt);
            self.0.state.over(Hover { kinds, at });
        } else {
            self.0.state.left();
        }
        (self.0.redraw)();
    }
}

pub(super) fn format(clipboard: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: clipboard,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/// What the data object carries that the window takes.
pub(super) fn kinds_of(data: &IDataObject) -> Kinds {
    let has = |clipboard: u16| {
        // SAFETY: a valid data object and format.
        unsafe { data.QueryGetData(&format(clipboard)) }.is_ok()
    };
    // A drag of files may carry their names as text too, which is not text to insert.
    let files = has(CF_HDROP.0);
    Kinds {
        files,
        text: !files && has(CF_UNICODETEXT.0),
    }
}

/// The global memory of a format of `data`, read by `read`.
fn with_global<R>(
    data: &IDataObject,
    clipboard: u16,
    read: impl FnOnce(*const u8, usize) -> R,
) -> Option<R> {
    // SAFETY: a valid data object and format; the medium is released after it is read, and its
    // memory is locked only while `read` runs.
    unsafe {
        let mut medium: STGMEDIUM = data.GetData(&format(clipboard)).ok()?;
        let global = medium.u.hGlobal;
        let ptr = GlobalLock(global);
        let result = (!ptr.is_null()).then(|| read(ptr.cast(), GlobalSize(global)));
        if !ptr.is_null() {
            let _ = GlobalUnlock(global);
        }
        ReleaseStgMedium(&mut medium);
        result
    }
}

/// The files of a drag, by their paths.
pub(super) fn files_of(data: &IDataObject) -> Vec<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    // SAFETY: `GetData` hands over the global memory of an HDROP, which `with_global` keeps
    // locked while the paths are read.
    with_global(data, CF_HDROP.0, |ptr, _| unsafe {
        let drop = HDROP(ptr as *mut _);
        let count = DragQueryFileW(drop, u32::MAX, None);
        (0..count)
            .filter_map(|i| {
                let length = DragQueryFileW(drop, i, None) as usize;
                let mut path = vec![0u16; length + 1];
                let copied = DragQueryFileW(drop, i, Some(&mut path)) as usize;
                (copied > 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&path[..copied])))
            })
            .collect()
    })
    .unwrap_or_default()
}

/// The text of a drag, without the NUL that ends it, and with `\n` for line breaks.
pub(super) fn text_of(data: &IDataObject) -> Option<String> {
    with_global(data, CF_UNICODETEXT.0, |ptr, size| {
        // SAFETY: `size` bytes are locked at `ptr`, aligned for UTF-16 as global memory is.
        let units = unsafe { std::slice::from_raw_parts(ptr.cast::<u16>(), size / 2) };
        let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        String::from_utf16_lossy(&units[..end]).replace("\r\n", "\n")
    })
    .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests;
