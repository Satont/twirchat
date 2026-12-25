//! The browser: the page's canvas, clipboard, local date and console.

use std::cell::RefCell;
use std::time::Duration;

use wasm_bindgen::closure::Closure;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::HtmlCanvasElement;
use winit::platform::web::WindowAttributesExtWebSys;
use winit::window::WindowAttributes;

/// `id` of the canvas to draw into unless the window names one.
const CANVAS: &str = "cpui";

/// Page array that receives `[end, duration, drawn, damaged]` per frame: `Date.now()` when it
/// ended, milliseconds, 0 or 1, and the damaged area.
const FRAMES: &str = "cpuiFrames";

/// Draws into the page's canvas with `id`, sized by the page; without one, appends a canvas of
/// the requested size to the body.
pub(crate) fn attach(mut attributes: WindowAttributes, id: Option<&str>) -> WindowAttributes {
    let canvas = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id(id.unwrap_or(CANVAS)))
        .and_then(|element| element.dyn_into::<HtmlCanvasElement>().ok());
    match canvas {
        Some(canvas) => {
            // winit would overwrite the page's CSS size.
            attributes.inner_size = None;
            // A canvas the page named is one part of it: taking the focus would scroll to it.
            attributes.with_active(id.is_none()).with_canvas(Some(canvas))
        }
        None => attributes.with_append(true),
    }
}

/// Whether the page runs on a Mac, iPhone or iPad, going by the browser's user agent.
pub(crate) fn apple() -> bool {
    thread_local! {
        static APPLE: bool = web_sys::window()
            .and_then(|window| window.navigator().user_agent().ok())
            .is_some_and(|agent| ["Mac", "iPhone", "iPad"].iter().any(|name| agent.contains(name)));
    }
    APPLE.with(|apple| *apple)
}

thread_local! {
    /// Reading the system clipboard is asynchronous, so pasting sees only text copied here.
    static COPIED: RefCell<Option<String>> = const { RefCell::new(None) };
}

pub(crate) fn clipboard_text() -> Option<String> {
    COPIED.with_borrow(Clone::clone)
}

/// Also writes the system clipboard, which the browser may refuse.
pub(crate) fn set_clipboard_text(text: &str) {
    COPIED.set(Some(text.to_owned()));
    write_system_clipboard(text);
}

/// `navigator.clipboard.writeText(text)`. A page outside a secure context has no clipboard.
fn write_system_clipboard(text: &str) {
    thread_local! {
        /// A refused write must not show up as an unhandled rejection.
        static IGNORE: Closure<dyn FnMut(JsValue)> = Closure::new(|_| {});
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    let clipboard = window.navigator().clipboard();
    if !clipboard.is_undefined() {
        IGNORE.with(|ignore| drop(clipboard.write_text(text).catch(ignore)));
    }
}

/// Local (year, month, day).
pub(crate) fn local_date() -> (i32, u8, u8) {
    let now = js_sys::Date::new_0();
    (
        now.get_full_year() as i32,
        now.get_month() as u8 + 1,
        now.get_date() as u8,
    )
}

/// stderr goes nowhere in a browser.
pub(crate) fn error(message: &str) {
    web_sys::console::error_1(&JsValue::from_str(&format!("cpui: {message}")));
}

/// Without a hook a panic is only an `unreachable` trap with no message.
pub(crate) fn log_panics() {
    std::panic::set_hook(Box::new(|info| error(&info.to_string())));
}

/// Reports a frame to the page if it defined the [`FRAMES`] array, for measuring.
pub(crate) fn frame_drawn(duration: Duration, drawn: bool, damaged: f32) {
    let global = js_sys::global();
    let Ok(frames) = js_sys::Reflect::get(&global, &JsValue::from_str(FRAMES)) else {
        return;
    };
    let Ok(frames) = frames.dyn_into::<js_sys::Array>() else {
        return;
    };
    let entry = js_sys::Array::of4(
        &JsValue::from_f64(js_sys::Date::now()),
        &JsValue::from_f64(duration.as_secs_f64() * 1000.0),
        &JsValue::from_f64(f64::from(u8::from(drawn))),
        &JsValue::from_f64(f64::from(damaged)),
    );
    frames.push(&entry);
}
