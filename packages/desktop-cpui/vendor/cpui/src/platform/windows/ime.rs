//! Places the composition window of Chinese and Japanese input methods at the caret.
//!
//! winit puts the composition window at the lower-left corner of the cursor area, where Korean
//! input methods expect it. Chinese and Japanese ones open their first candidate window relative
//! to it and expect the upper-left corner, so the candidates open one caret height too low until
//! more letters move them. This sets the composition point again at the upper-left corner.

use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::UI::Input::Ime::{
    CFS_POINT, COMPOSITIONFORM, ImmGetContext, ImmReleaseContext, ImmSetCompositionWindow,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use winit::window::Window;

use super::hwnd;
use crate::Rect;

/// The primary language identifier of Korean.
const LANG_KOREAN: usize = 0x12;

/// Sets the composition window of `window` at the upper-left corner of `area`, in logical
/// pixels, after winit has set it at the lower-left one. Korean input methods keep winit's place.
pub(crate) fn place_composition(window: &Window, area: Rect) {
    let Some(hwnd) = hwnd(window) else {
        return;
    };
    // SAFETY: a query of the keyboard layout of the calling thread.
    let layout = unsafe { GetKeyboardLayout(0) } as usize;
    if layout & 0x3ff == LANG_KOREAN {
        return;
    }
    let scale = window.scale_factor();
    let form = COMPOSITIONFORM {
        dwStyle: CFS_POINT,
        ptCurrentPos: POINT {
            x: (f64::from(area.x) * scale).round() as i32,
            y: (f64::from(area.y) * scale).round() as i32,
        },
        // Not read with `CFS_POINT`.
        rcArea: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
    };
    // SAFETY: `hwnd` is a live window of this thread; the context is released once it is used,
    // and the form outlives the call, which copies it.
    unsafe {
        let himc = ImmGetContext(hwnd);
        if himc.is_null() {
            return;
        }
        ImmSetCompositionWindow(himc, &form);
        ImmReleaseContext(hwnd, himc);
    }
}
