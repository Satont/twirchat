//! The screens' work areas, and their changes, which the system broadcasts to top-level windows.

use std::sync::OnceLock;

use cpui_render::Rect;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassW,
    SPI_SETWORKAREA, WM_DISPLAYCHANGE, WM_SETTINGCHANGE, WNDCLASSW, WS_POPUP,
};
use winit::monitor::MonitorHandle;
use winit::platform::windows::MonitorHandleExtWindows;

/// Called when the screens or their work areas change.
static CHANGED: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// The part of `monitor` windows go in, without the taskbar, in physical pixels.
pub(crate) fn work_area(monitor: &MonitorHandle) -> Option<Rect> {
    // SAFETY: all zeros is a valid `MONITORINFO`, plain integers.
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    // SAFETY: the handle is a monitor's the system listed; `info` is sized for the call.
    let read = unsafe { GetMonitorInfoW(monitor.hmonitor() as _, &mut info) } != 0;
    let r = info.rcWork;
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    read.then(|| Rect::new(r.left as f32, r.top as f32, w, h))
}

/// Calls `changed` when a screen is connected, removed or changes its resolution, or a work area
/// changes, as when the taskbar moves. A hidden window on a thread of its own gets the broadcasts;
/// a message-only window would not.
pub(crate) fn watch(changed: impl Fn() + Send + Sync + 'static) {
    if CHANGED.set(Box::new(changed)).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("cpui-screens".into()).spawn(follow);
}

fn follow() {
    let name: Vec<u16> = "cpui-screens\0".encode_utf16().collect();
    // SAFETY: the class and window use this module's procedure and a NUL-terminated name that
    // outlives them; the window is never shown and this thread runs its messages until it ends.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let mut class: WNDCLASSW = std::mem::zeroed();
        class.lpfnWndProc = Some(notified);
        class.hInstance = instance;
        class.lpszClassName = name.as_ptr();
        if RegisterClassW(&class) == 0 {
            return;
        }
        let (title, none) = (std::ptr::null(), std::ptr::null_mut());
        let window = CreateWindowExW(
            0,
            name.as_ptr(),
            title,
            WS_POPUP,
            0,
            0,
            0,
            0,
            none,
            none,
            instance,
            std::ptr::null(),
        );
        if window.is_null() {
            return;
        }
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, none, 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}

unsafe extern "system" fn notified(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let work_area = message == WM_SETTINGCHANGE && w == SPI_SETWORKAREA as WPARAM;
    if (message == WM_DISPLAYCHANGE || work_area)
        && let Some(changed) = CHANGED.get()
    {
        changed();
    }
    // SAFETY: the arguments are the system's, passed on unchanged.
    unsafe { DefWindowProcW(window, message, w, l) }
}
