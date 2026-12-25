//! System light or dark appearance, text size and font smoothing.
//!
//! winit follows the system only for a window created without a theme, and once a theme is set
//! its `theme()` keeps the old value and `WM_SETTINGCHANGE` restores the system's title bar. So
//! windows are given a theme always, and the setting is read and watched here. winit does not read
//! the text size at all.

use std::sync::Once;

use cpui_render::{DesktopAntialias, DesktopTextSettings, SubpixelOrder};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_NOTIFY, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD, RegCloseKey,
    RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW,
};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, WaitForMultipleObjects};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FE_FONTSMOOTHINGCLEARTYPE, FE_FONTSMOOTHINGORIENTATIONBGR, SPI_GETFONTSMOOTHING,
    SPI_GETFONTSMOOTHINGCONTRAST, SPI_GETFONTSMOOTHINGORIENTATION, SPI_GETFONTSMOOTHINGTYPE,
    SYSTEM_PARAMETERS_INFO_ACTION, SystemParametersInfoW,
};

/// The key holding `AppsUseLightTheme`, under `HKEY_CURRENT_USER`.
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
/// The key holding `TextScaleFactor`, under `HKEY_CURRENT_USER`, where Settings stores the text
/// size, as the `UISettings.TextScaleFactor` of other frameworks reads it.
const ACCESSIBILITY: &str = r"Software\Microsoft\Accessibility";
/// The key under `HKEY_CURRENT_USER` where the system stores font smoothing.
const DESKTOP: &str = r"Control Panel\Desktop";

/// Whether applications should be dark: `AppsUseLightTheme` is 0. Light when the value is missing,
/// as before Windows 10 1809.
pub(crate) fn dark() -> bool {
    dword(PERSONALIZE, "AppsUseLightTheme") == Some(0)
}

/// The text size as a scale: `TextScaleFactor`, a percentage from 100 to 225. 1 when the value is
/// missing, as before Windows 10 1809, or out of range.
pub(crate) fn text_scale() -> f32 {
    match dword(ACCESSIBILITY, "TextScaleFactor") {
        Some(percent @ 100..=225) => percent as f32 / 100.0,
        _ => 1.0,
    }
}

fn spi_u32(action: SYSTEM_PARAMETERS_INFO_ACTION) -> Option<u32> {
    let mut value: u32 = 0;
    // SAFETY: these actions write one BOOL or UINT, both 32 bits, to `value`.
    let ok = unsafe { SystemParametersInfoW(action, 0, (&raw mut value).cast(), 0) };
    (ok != 0).then_some(value)
}

/// Font smoothing, as the system's text settings set it: subpixel in its stripe order, standard
/// smoothing in grayscale, or none.
pub(crate) fn text() -> DesktopTextSettings {
    let antialias = spi_u32(SPI_GETFONTSMOOTHING).map(|smooth| match smooth {
        0 => DesktopAntialias::None,
        _ if spi_u32(SPI_GETFONTSMOOTHINGTYPE) == Some(FE_FONTSMOOTHINGCLEARTYPE) => {
            DesktopAntialias::Subpixel(match spi_u32(SPI_GETFONTSMOOTHINGORIENTATION) {
                Some(FE_FONTSMOOTHINGORIENTATIONBGR) => SubpixelOrder::Bgr,
                _ => SubpixelOrder::Rgb,
            })
        }
        _ => DesktopAntialias::Grayscale,
    });
    DesktopTextSettings {
        antialias,
        hinting: None,
    }
}

/// `ClearType` contrast (`1000..=2200`), or `None` when font smoothing is off or the value is out
/// of range.
pub(crate) fn text_contrast() -> Option<u16> {
    if spi_u32(SPI_GETFONTSMOOTHING) == Some(0) {
        return None;
    }
    match spi_u32(SPI_GETFONTSMOOTHINGCONTRAST) {
        Some(value @ 1000..=2200) => Some(value as u16),
        _ => None,
    }
}

/// The DWORD value `name` of the key `path` under `HKEY_CURRENT_USER`.
fn dword(path: &str, name: &str) -> Option<u32> {
    let (path, name) = (wide(path), wide(name));
    let mut value: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the strings are NUL-terminated; `value` holds the DWORD `size` describes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    (status == ERROR_SUCCESS).then_some(value)
}

/// Calls `changed` from a background thread when a setting changes. Starts once.
pub(crate) fn watch(changed: impl Fn() + Send + 'static) {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("cpui-appearance".into()).spawn(move || {
            follow(&changed);
        });
    });
}

/// A key watched for changes, with the event its notification sets.
struct Watched {
    key: HKEY,
    event: HANDLE,
}

impl Watched {
    /// Opens `path` for notification, or `None` if it does not exist or cannot be watched.
    fn open(path: &str) -> Option<Watched> {
        let path = wide(path);
        let mut key: HKEY = std::ptr::null_mut();
        // SAFETY: `path` is NUL-terminated and `key` a writable local.
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_NOTIFY, &mut key) };
        if status != ERROR_SUCCESS {
            return None;
        }
        // SAFETY: an unnamed auto-reset event with default security, closed on drop.
        let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
        let watched = Watched { key, event };
        (!event.is_null()).then_some(watched)
    }

    /// Asks for the next change to set the event; `false` if the key can no longer be watched.
    fn notify(&self) -> bool {
        // SAFETY: `key` is open with `KEY_NOTIFY` and `event` is valid; this thread stays alive
        // while waiting, as an asynchronous notification requires.
        let status = unsafe {
            RegNotifyChangeKeyValue(self.key, 0, REG_NOTIFY_CHANGE_LAST_SET, self.event, 1)
        };
        status == ERROR_SUCCESS
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        // SAFETY: both were opened by `open` and are not used after.
        unsafe {
            if !self.event.is_null() {
                CloseHandle(self.event);
            }
            RegCloseKey(self.key);
        }
    }
}

/// Waits for changes to the keys until none can be watched. A notification fires once, so it is
/// requested again before each read: a change made while reading then signals the next wait
/// instead of being lost, as Windows writes several values of a key in turn.
fn follow(changed: &dyn Fn()) {
    let watched: Vec<Watched> = [PERSONALIZE, ACCESSIBILITY, DESKTOP]
        .into_iter()
        .filter_map(Watched::open)
        .collect();
    if watched.is_empty() || !watched.iter().all(Watched::notify) {
        return;
    }
    let events: Vec<HANDLE> = watched.iter().map(|w| w.event).collect();
    // The keys hold other values too: notify only when the results change.
    let read = || (dark(), text_scale(), text(), text_contrast());
    let mut last = read();
    loop {
        // SAFETY: `events` holds valid event handles, as many as its length says.
        let signaled =
            unsafe { WaitForMultipleObjects(events.len() as u32, events.as_ptr(), 0, INFINITE) };
        // Anything but an event, such as a failed wait, ends watching.
        let woken = signaled.wrapping_sub(WAIT_OBJECT_0) as usize;
        if !watched.get(woken).is_some_and(Watched::notify) {
            return;
        }
        let now = read();
        if now != last {
            last = now;
            changed();
        }
    }
}

/// NUL-terminated UTF-16.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
