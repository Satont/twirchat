//! Windows file dialogs: `GetOpenFileNameW`, `GetSaveFileNameW` and `SHBrowseForFolderW`, run on a
//! separate thread.
//!
//! A dialog owner on another thread would attach the two input queues and make the UI event loop
//! spin. So the owner is a hidden window over the main one, created on the dialog thread
//! ([`DialogOwner`]), with the main window disabled meanwhile.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER,
    OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Shell::{
    BFFM_INITIALIZED, BFFM_SETSELECTIONW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW,
    SHBrowseForFolderW, SHGetPathFromIDListW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, EnumThreadWindows, GetPropW, GetWindowRect, IsWindowVisible,
    RemovePropW, SendMessageW, SetForegroundWindow, SetPropW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use crate::file_dialog::{FileDialog, FileDialogKind};
use crate::platform::Done;

/// UTF-16 units for the selected paths; a multiple selection holds all names.
const BUFFER: usize = 32 * 1024;
/// In UTF-16 units.
const MAX_PATH: usize = 260;

/// NUL-terminated UTF-16.
fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

pub(crate) fn show(window: &Window, dialog: FileDialog, done: Done) {
    let owner = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
        _ => 0,
    };
    std::thread::spawn(move || {
        // Without an owner the dialog still works but does not block the main window.
        let owner = DialogOwner::new(owner);
        let hwnd = owner.as_ref().map_or(std::ptr::null_mut(), |o| o.owner);
        let paths = match dialog.kind {
            FileDialogKind::OpenFolder => folder(hwnd, &dialog),
            _ => file(hwnd, &dialog),
        };
        drop(owner);
        done(paths);
    });
}

/// NUL-terminated name of the main window property holding the dialog thread id.
const DIALOG_THREAD: &str = "CpuiFileDialogThread";

/// Hidden owner window on this thread; the main window is disabled while it exists. Must be dropped
/// on the creating thread, which re-enables and activates the main window.
struct DialogOwner {
    /// Main window handle, used only in thread-safe calls.
    main: isize,
    owner: HWND,
}

impl DialogOwner {
    /// Creates the owner and disables the main window. `None` without a main window or on failure.
    fn new(main: isize) -> Option<DialogOwner> {
        if main == 0 {
            return None;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let class = wide("STATIC");
        // SAFETY: `rect` is a writable local; `class` is NUL-terminated and valid for the call. If
        // the main window is gone, `GetWindowRect` fails and the owner sits at the origin.
        let owner = unsafe {
            GetWindowRect(main as HWND, &mut rect);
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if owner.is_null() {
            return None;
        }
        let name = wide(DIALOG_THREAD);
        // SAFETY: `name` is NUL-terminated; the value is a thread id, not a pointer.
        unsafe {
            SetPropW(
                main as HWND,
                name.as_ptr(),
                GetCurrentThreadId() as usize as _,
            );
            EnableWindow(main as HWND, 0);
        }
        Some(DialogOwner { main, owner })
    }
}

impl Drop for DialogOwner {
    fn drop(&mut self) {
        let name = wide(DIALOG_THREAD);
        // SAFETY: `owner` was created on this thread and is destroyed once; `name` is
        // NUL-terminated and valid.
        unsafe {
            RemovePropW(self.main as HWND, name.as_ptr());
            EnableWindow(self.main as HWND, 1);
            SetForegroundWindow(self.main as HWND);
            DestroyWindow(self.owner);
        }
    }
}

/// Raises the window's open dialog, for when the window is activated meanwhile (taskbar, Alt+Tab).
pub(crate) fn raise(window: &Window) {
    let Ok(RawWindowHandle::Win32(handle)) = window.window_handle().map(|h| h.as_raw()) else {
        return;
    };
    let name = wide(DIALOG_THREAD);
    // SAFETY: `name` is NUL-terminated and valid; the property value is a thread id.
    let thread = unsafe { GetPropW(handle.hwnd.get() as HWND, name.as_ptr()) } as usize as u32;
    if thread == 0 {
        return;
    }
    // SAFETY: the callback only reads window handles and keeps none.
    unsafe { EnumThreadWindows(thread, Some(raise_visible), 0) };
}

/// Raises the first visible window (the dialog) and stops.
unsafe extern "system" fn raise_visible(hwnd: HWND, _: LPARAM) -> BOOL {
    // SAFETY: the system passes a `hwnd` valid during enumeration.
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        SetForegroundWindow(hwnd);
    }
    0
}

/// `name\0*.a;*.b\0` pairs, ending with an extra NUL.
fn filter(dialog: &FileDialog) -> Vec<u16> {
    let mut text = String::new();
    for f in &dialog.filters {
        let patterns: Vec<String> = f.extensions.iter().map(|e| format!("*.{e}")).collect();
        let patterns = patterns.join(";");
        text.push_str(&format!("{} ({patterns})\0{patterns}\0", f.name));
    }
    wide(text)
}

fn file(owner: HWND, dialog: &FileDialog) -> Option<Vec<PathBuf>> {
    let save = dialog.kind == FileDialogKind::SaveFile;
    let many = dialog.kind == FileDialogKind::OpenFiles;
    let mut buffer = vec![0u16; BUFFER];
    if let Some(name) = &dialog.file_name {
        let name: Vec<u16> = name.encode_utf16().take(BUFFER - 1).collect();
        buffer[..name.len()].copy_from_slice(&name);
    }
    let filter = filter(dialog);
    let title = dialog.title.as_ref().map(wide);
    let directory = dialog.directory.as_ref().map(wide);
    let mut flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
    flags |= if save {
        OFN_OVERWRITEPROMPT
    } else {
        OFN_FILEMUSTEXIST
    };
    if many {
        flags |= OFN_ALLOWMULTISELECT;
    }
    // SAFETY: a zeroed struct is a valid initial value; strings and buffers are valid for the call,
    // with true lengths.
    let (chosen, file_offset) = unsafe {
        let mut options: OPENFILENAMEW = std::mem::zeroed();
        options.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        options.hwndOwner = owner;
        if !dialog.filters.is_empty() {
            options.lpstrFilter = filter.as_ptr();
            options.nFilterIndex = 1;
        }
        options.lpstrFile = buffer.as_mut_ptr();
        options.nMaxFile = BUFFER as u32;
        options.lpstrTitle = title.as_ref().map_or(std::ptr::null(), |t| t.as_ptr());
        options.lpstrInitialDir = directory.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
        options.Flags = flags;
        let chosen = if save {
            GetSaveFileNameW(&mut options)
        } else {
            GetOpenFileNameW(&mut options)
        };
        (chosen, options.nFileOffset)
    };
    match chosen {
        0 if cancelled() => Some(Vec::new()),
        0 => None,
        _ => Some(selected(&buffer, many, file_offset)),
    }
}

/// Whether the dialog that just gave nothing was cancelled rather than failing.
fn cancelled() -> bool {
    // SAFETY: reads this thread's last error of the common dialogs.
    unsafe { CommDlgExtendedError() == 0 }
}

/// Paths in the buffer: one full path, or with `many`, a folder followed by file names,
/// NUL-separated and ending with two NULs.
///
/// Windows writes the rest of the buffer only for a multiple selection. A single path ends at the
/// first NUL and keeps whatever the dialog's `file_name` left after it, so those parts are not
/// names. `file_offset` is `nFileOffset`, where the name starts in a path: a multiple selection
/// ends its folder with a NUL right there instead.
fn selected(buffer: &[u16], many: bool, file_offset: u16) -> Vec<PathBuf> {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    let folder = many
        && usize::from(file_offset) > 0
        && buffer.get(usize::from(file_offset) - 1) == Some(&0);
    if !folder {
        return if end == 0 {
            Vec::new()
        } else {
            vec![PathBuf::from(OsString::from_wide(&buffer[..end]))]
        };
    }
    let parts: Vec<PathBuf> = buffer
        .split(|&c| c == 0)
        .take_while(|part| !part.is_empty())
        .map(|part| PathBuf::from(OsString::from_wide(part)))
        .collect();
    match parts.split_first() {
        Some((directory, names)) if !names.is_empty() => {
            names.iter().map(|name| directory.join(name)).collect()
        }
        _ => parts,
    }
}
/// Selects the folder in `lpdata` on open.
unsafe extern "system" fn select_initial(
    window: HWND,
    message: u32,
    _: LPARAM,
    data: LPARAM,
) -> i32 {
    if message == BFFM_INITIALIZED && data != 0 {
        // SAFETY: `data` is `folder`'s NUL-terminated UTF-16, valid while the dialog is open.
        unsafe { SendMessageW(window, BFFM_SETSELECTIONW, 1, data) };
    }
    0
}

fn folder(owner: HWND, dialog: &FileDialog) -> Option<Vec<PathBuf>> {
    let title = dialog.title.as_ref().map(wide);
    let directory = dialog.directory.as_deref().map(Path::as_os_str).map(wide);
    let mut path = vec![0u16; MAX_PATH];
    // SAFETY: shell APIs after initializing COM on this thread; zeroed structs are valid, strings
    // live through the call, and the returned list is freed with `CoTaskMemFree`.
    unsafe {
        let com = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let mut options: BROWSEINFOW = std::mem::zeroed();
        options.hwndOwner = owner;
        options.lpszTitle = title.as_ref().map_or(std::ptr::null(), |t| t.as_ptr());
        options.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
        if let Some(directory) = &directory {
            options.lpfn = Some(select_initial);
            options.lParam = directory.as_ptr() as LPARAM;
        }
        let list = SHBrowseForFolderW(&options);
        let found = !list.is_null() && SHGetPathFromIDListW(list, path.as_mut_ptr()) != 0;
        if !list.is_null() {
            CoTaskMemFree(list.cast());
        }
        if com {
            CoUninitialize();
        }
        let length = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        // No folder: closed without choosing one.
        Some(match found {
            true => vec![PathBuf::from(OsString::from_wide(&path[..length]))],
            false => Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    /// The buffer Windows leaves when `chosen` is shorter than the prefill: `chosen`, a NUL, then
    /// the rest of the prefill still in the buffer.
    fn buffer(chosen: &str, prefilled: &str) -> Vec<u16> {
        let (chosen, mut buffer) = (utf16(chosen), utf16(prefilled));
        buffer[..chosen.len()].copy_from_slice(&chosen);
        buffer[chosen.len()] = 0;
        buffer
    }

    #[test]
    fn a_shorter_save_path_keeps_no_tail_of_the_prefilled_name() {
        let chosen = "C:\\work\\invoice.pdf";
        let prefilled = "C:\\work\\031002300111_58923412_invoice.pdf";
        let buffer = buffer(chosen, prefilled);
        // The name from before is still there, past the NUL that ends the chosen path.
        assert!(buffer[chosen.len() + 1..].iter().any(|&c| c != 0));
        assert_eq!(selected(&buffer, false, 0), [PathBuf::from(chosen)]);
    }

    #[test]
    fn one_file_picked_in_a_multiple_dialog_is_one_path() {
        let mut buffer = utf16("C:\\work\\invoice.pdf");
        buffer.extend([0, 0]);
        // Where the name starts, as `nFileOffset` gives it, with a `\` before it rather than a NUL.
        let paths = selected(&buffer, true, 8);
        assert_eq!(paths, [PathBuf::from("C:\\work\\invoice.pdf")]);
    }

    #[test]
    fn several_files_picked_join_their_folder() {
        let mut buffer = utf16("C:\\work");
        buffer.push(0);
        buffer.extend(utf16("a.pdf"));
        buffer.push(0);
        buffer.extend(utf16("b.pdf"));
        buffer.extend([0, 0]);
        // Past the folder's NUL, where the first name starts.
        let paths = selected(&buffer, true, 8);
        assert_eq!(
            paths,
            [
                PathBuf::from("C:\\work\\a.pdf"),
                PathBuf::from("C:\\work\\b.pdf")
            ]
        );
    }

    #[test]
    fn a_buffer_with_nothing_chosen_has_no_paths() {
        assert!(selected(&[0, 0], true, 0).is_empty());
    }
}
