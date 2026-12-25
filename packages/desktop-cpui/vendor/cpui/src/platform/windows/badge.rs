//! The application badge as an overlay icon on each window's taskbar button
//! (`ITaskbarList3::SetOverlayIcon`).
//!
//! The taskbar creates a button some time after its window is shown and drops overlays set before
//! that, so each window is subclassed to set the badge again on `TaskbarButtonCreated`.

use std::ffi::c_void;
use std::ptr;
use std::sync::{Mutex, OnceLock, PoisonError};

use cpui_render::Color;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, RGBQUAD,
};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateIconIndirect, DestroyIcon, GetSystemMetrics, HICON,
    ICONINFO, MSGFLT_ALLOW, RegisterWindowMessageW, SM_CXSMICON, WM_NCDESTROY,
};
use windows_sys::core::{GUID, HRESULT};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::super::badge_icon;

const CLSID_TASKBAR_LIST: GUID = GUID::from_u128(0x56fdf344_fd6d_11d0_958a_006097c9a090);
const IID_TASKBAR_LIST3: GUID = GUID::from_u128(0xea1afb91_9e28_4b86_90e9_9e9f8a5eefaf);
/// Tells our subclass of a window from others.
const SUBCLASS: usize = 0x6370_7569;

/// The badge: its text and colors.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Badge {
    pub(crate) text: String,
    pub(crate) fill: Color,
    pub(crate) ink: Color,
}

/// The badge every window shows, also when its taskbar button is created later.
static BADGE: Mutex<Option<Badge>> = Mutex::new(None);

#[repr(C)]
struct TaskbarList {
    vtable: *const TaskbarListVtbl,
}

/// `ITaskbarList3`, after `IUnknown`, `ITaskbarList` and `ITaskbarList2`; unused slots are
/// placeholders.
#[repr(C)]
struct TaskbarListVtbl {
    _query_interface: usize,
    _add_ref: usize,
    release: unsafe extern "system" fn(*mut TaskbarList) -> u32,
    hr_init: unsafe extern "system" fn(*mut TaskbarList) -> HRESULT,
    /// `AddTab`, `DeleteTab`, `ActivateTab`, `SetActiveAlt`, `MarkFullscreenWindow`.
    _list: [usize; 5],
    /// `SetProgressValue` to `ThumbBarSetImageList`.
    _progress_and_thumbnails: [usize; 9],
    set_overlay_icon:
        unsafe extern "system" fn(*mut TaskbarList, HWND, HICON, *const u16) -> HRESULT,
}

fn hwnd(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}

fn taskbar_button_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| {
        let name: Vec<u16> = "TaskbarButtonCreated\0".encode_utf16().collect();
        // SAFETY: a NUL-terminated UTF-16 string.
        unsafe { RegisterWindowMessageW(name.as_ptr()) }
    })
}

/// Follows taskbar button creation for `window`, to show the badge on its button.
pub(crate) fn attach(window: &Window) {
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    // SAFETY: `hwnd` is a live window of this thread. The subclass is removed in
    // `WM_NCDESTROY`, before the window is gone. An elevated process otherwise filters the
    // message out, as it comes from the less privileged shell.
    unsafe {
        ChangeWindowMessageFilterEx(
            hwnd,
            taskbar_button_created(),
            MSGFLT_ALLOW,
            ptr::null_mut(),
        );
        SetWindowSubclass(hwnd, Some(subclass), SUBCLASS, 0);
    }
}

unsafe extern "system" fn subclass(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == taskbar_button_created() {
        let badge = BADGE.lock().unwrap_or_else(PoisonError::into_inner).clone();
        show(hwnd, badge.as_ref());
    }
    // SAFETY: called by the subclass chain for `hwnd`, with its own arguments.
    unsafe {
        if message == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS);
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

/// Shows `badge` on the taskbar buttons of `windows`, and of windows attached later; `None`
/// removes it.
pub(crate) fn set<'a>(windows: impl Iterator<Item = &'a Window>, badge: Option<Badge>) {
    *BADGE.lock().unwrap_or_else(PoisonError::into_inner) = badge.clone();
    for hwnd in windows.filter_map(hwnd) {
        show(hwnd, badge.as_ref());
    }
}

fn show(hwnd: HWND, badge: Option<&Badge>) {
    // SAFETY: the system metric needs no arguments.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
    let icon = badge.map_or(ptr::null_mut(), |badge| {
        badge_icon::draw(&badge.text, size, badge.fill, badge.ink)
            .map_or(ptr::null_mut(), |pixels| icon(&pixels, size))
    });
    // Read aloud for the button, as the badge's text.
    let description: Vec<u16> = (badge.map_or("", |b| &b.text).encode_utf16()).chain([0]).collect();
    with_taskbar(|taskbar| {
        // SAFETY: `taskbar` is a live `ITaskbarList3`; the taskbar copies the icon, and the
        // description is NUL-terminated and outlives the call.
        unsafe {
            ((*(*taskbar).vtable).set_overlay_icon)(taskbar, hwnd, icon, description.as_ptr())
        }
    });
    if !icon.is_null() {
        // SAFETY: an icon created here and no longer used.
        unsafe { DestroyIcon(icon) };
    }
}

/// Runs `f` with the taskbar's `ITaskbarList3`, initializing COM on this thread if needed.
fn with_taskbar(f: impl FnOnce(*mut TaskbarList) -> HRESULT) {
    // SAFETY: COM is initialized for this thread and balanced when it was not already; the
    // instance is created, initialized, used and released here.
    unsafe {
        let initialized = CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) >= 0;
        let mut taskbar: *mut c_void = ptr::null_mut();
        let created = CoCreateInstance(
            &CLSID_TASKBAR_LIST,
            ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &IID_TASKBAR_LIST3,
            &mut taskbar,
        );
        if created >= 0 && !taskbar.is_null() {
            let taskbar = taskbar.cast::<TaskbarList>();
            if ((*(*taskbar).vtable).hr_init)(taskbar) >= 0 {
                f(taskbar);
            }
            ((*(*taskbar).vtable).release)(taskbar);
        }
        if initialized {
            CoUninitialize();
        }
    }
}

/// A `size` × `size` icon of straight-alpha ARGB pixels from the top left; null on failure.
fn icon(pixels: &[u32], size: u32) -> HICON {
    if pixels.len() != (size * size) as usize {
        return ptr::null_mut();
    }
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: size as i32,
        // Negative: rows from the top.
        biHeight: -(size as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let info = BITMAPINFO {
        bmiHeader: header,
        bmiColors: [RGBQUAD {
            rgbBlue: 0,
            rgbGreen: 0,
            rgbRed: 0,
            rgbReserved: 0,
        }],
    };
    // SAFETY: the section holds `size` × `size` 32-bit pixels, the length of `pixels`, which are
    // copied into it as little-endian ARGB, the layout of a 32-bit DIB. The bitmaps are deleted
    // once the icon has its own copies.
    unsafe {
        let mut bits: *mut c_void = ptr::null_mut();
        let color = CreateDIBSection(
            ptr::null_mut(),
            &info,
            DIB_RGB_COLORS,
            &mut bits,
            ptr::null_mut(),
            0,
        );
        if color.is_null() || bits.is_null() {
            return ptr::null_mut();
        }
        ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
        // Unused with an alpha channel, but required.
        let mask = CreateBitmap(size as i32, size as i32, 1, 1, ptr::null());
        let icon_info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&icon_info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}
