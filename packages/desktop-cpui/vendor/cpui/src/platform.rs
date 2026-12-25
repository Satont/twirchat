//! Platform features winit lacks, behind one interface for the event loop.

#[cfg(target_os = "android")]
pub(crate) mod android;
#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(any(windows, test))]
mod badge_icon;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) mod drops;
#[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
mod linux;
pub(crate) mod screens;
mod time;
#[cfg(target_arch = "wasm32")]
pub(crate) mod web;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::set_sizing_frame;

pub(crate) use time::Instant;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use time::local_date;
#[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
pub(crate) use time::user_id;
#[cfg(target_arch = "wasm32")]
pub(crate) use web::local_date;

// System clipboard text, with newlines unchanged.
#[cfg(target_os = "android")]
use android::{clipboard_text as system_text, set_clipboard_text as set_system_text};
#[cfg(target_vendor = "apple")]
use apple::{clipboard_text as system_text, set_clipboard_text as set_system_text};
#[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
use linux::{set_text as set_system_text, text as system_text};
#[cfg(target_arch = "wasm32")]
use web::{clipboard_text as system_text, set_clipboard_text as set_system_text};
#[cfg(windows)]
use windows::{set_text as set_system_text, text as system_text};

#[cfg(windows)]
pub(crate) use windows::raise_file_dialog;

/// Prepares the event loop: on Windows, to read the flags of wheel messages.
#[cfg(not(target_os = "android"))]
pub(crate) fn prepare_event_loop<T>(builder: &mut winit::event_loop::EventLoopBuilder<T>) {
    #[cfg(windows)]
    winit::platform::windows::EventLoopBuilderExtWindows::with_msg_hook(
        builder,
        windows::watch_wheel,
    );
    #[cfg(not(windows))]
    let _ = builder;
}

/// Whether the wheel event being handled came with Control held by its own account, as a
/// precision touchpad's pinch does on Windows though the key may not be reported down. Elsewhere
/// the key state tells.
pub(crate) fn wheel_control() -> bool {
    #[cfg(windows)]
    return windows::wheel_control();
    #[cfg(not(windows))]
    false
}

use std::path::PathBuf;
use std::sync::Arc;

use cpui_render::{Color, DesktopTextSettings, Rect};
use winit::dpi::LogicalSize;
#[cfg(not(target_os = "macos"))]
use winit::event::KeyEvent;
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::monitor::MonitorHandle;
use winit::window::{Window, WindowAttributes, WindowButtons};

use crate::clipboard::ClipboardImage;
use crate::file_dialog::FileDialog;
use crate::input::Input;
use crate::window::{Attention, Monitor};

/// Clipboard text with `\n` newlines; a pasted `\r` would stay invisible in inputs.
pub(crate) fn clipboard_text() -> Option<String> {
    system_text().map(unix_newlines)
}

/// Writes `\r\n` newlines on Windows.
pub(crate) fn set_clipboard_text(text: &str) {
    if cfg!(windows) {
        set_system_text(&windows_newlines(text));
    } else {
        set_system_text(text);
    }
}

fn unix_newlines(text: String) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text
    }
}

fn windows_newlines(text: &str) -> String {
    unix_newlines(text.to_owned()).replace('\n', "\r\n")
}

/// The clipboard's image as PNG, on Windows, Apple platforms and the X11 clipboard.
pub(crate) fn clipboard_image() -> Option<ClipboardImage> {
    #[cfg(windows)]
    let image = windows::image();
    #[cfg(target_vendor = "apple")]
    let image = apple::clipboard_image().and_then(ClipboardImage::from_png);
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    let image = linux::image().and_then(ClipboardImage::from_png);
    #[cfg(any(target_os = "android", target_arch = "wasm32"))]
    let image = None;
    image
}

/// Writes `image` to the clipboard, on Windows, Apple platforms and the X11 clipboard.
#[cfg_attr(
    any(target_os = "android", target_arch = "wasm32"),
    allow(unused_variables)
)]
pub(crate) fn set_clipboard_image(image: &ClipboardImage) {
    #[cfg(windows)]
    windows::set_image(image);
    #[cfg(target_vendor = "apple")]
    apple::set_clipboard_image(image.png());
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    linux::set_image(image.png());
}

/// Receives the chosen paths of a file dialog, empty if cancelled, or `None` if it could not be
/// shown.
pub(crate) type Done = Box<dyn FnOnce(Option<Vec<PathBuf>>) + Send>;

/// What keeps a window the parent of the file dialog it shows, until dropped before the window: the
/// export of a Wayland window.
#[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
pub(crate) type DialogParent = Option<linux::Exported>;
#[cfg(not(all(unix, not(any(target_vendor = "apple", target_os = "android")))))]
pub(crate) type DialogParent = ();

/// Starts dragging `out` from `window`, from `at` in logical pixels of the window, to other
/// programs, and calls `done` when the drag ends: before this returns where the system runs it to
/// its end (Windows), later where it hands it back (macOS). Returns `false`, without calling
/// `done`, where it cannot start one.
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn drag_out(
    window: &Arc<Window>,
    out: &crate::drag_out::DragOut,
    image: Option<&crate::drag_out::DragImage>,
    at: (f32, f32),
    done: Box<dyn FnOnce(crate::drag_out::DragEnd)>,
) -> bool {
    #[cfg(windows)]
    {
        let _ = (window, at);
        done(windows::drag_out(out, image));
        true
    }
    #[cfg(target_os = "macos")]
    apple::drag_out(window, out, image, at, done)
}

/// Shows a file dialog without blocking. Unsupported platforms report `None` at once.
#[cfg_attr(
    not(any(
        windows,
        all(unix, not(any(target_vendor = "apple", target_os = "android")))
    )),
    allow(unused_variables)
)]
pub(crate) fn show_file_dialog(window: &Window, dialog: FileDialog, done: Done) -> DialogParent {
    #[cfg(target_os = "macos")]
    apple::show_file_dialog(dialog, done);
    #[cfg(windows)]
    windows::show_file_dialog(window, dialog, done);
    #[cfg(any(target_os = "ios", target_os = "android", target_arch = "wasm32"))]
    done(None);
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    {
        linux::show_file_dialog(window, dialog, done)
    }
}

pub(crate) fn system_dark(window: &Window) -> bool {
    #[cfg(target_os = "android")]
    {
        let _ = window;
        android::night_mode()
    }
    // winit does not know it on X11, and on Wayland only what the app set: ask the portal.
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    {
        let asked = linux::portal::dark();
        asked.unwrap_or_else(|| window.theme() == Some(winit::window::Theme::Dark))
    }
    // winit's value goes stale once a theme is set: read the registry.
    #[cfg(windows)]
    {
        let _ = window;
        windows::appearance::dark()
    }
    // In a browser winit reads `prefers-color-scheme`.
    #[cfg(any(target_vendor = "apple", target_arch = "wasm32"))]
    {
        window.theme() == Some(winit::window::Theme::Dark)
    }
}

/// The system's text size as a scale of the platform's sizes: Windows' text size, GNOME's text
/// scaling factor on Wayland, Android's font size and the text size of iOS. 1 elsewhere: macOS has
/// none, and on X11 and the web it is already in the display scale that winit reports.
pub(crate) fn text_scale(window: &Window) -> f32 {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    {
        match linux::is_wayland(window) {
            true => linux::portal::text_scale().unwrap_or(1.0),
            false => 1.0,
        }
    }
    #[cfg(windows)]
    {
        let _ = window;
        windows::appearance::text_scale()
    }
    #[cfg(target_os = "android")]
    {
        let _ = window;
        android::font_scale()
    }
    #[cfg(target_os = "ios")]
    {
        let _ = window;
        apple::text_scale()
    }
    #[cfg(any(target_os = "macos", target_arch = "wasm32"))]
    {
        let _ = window;
        1.0
    }
}

/// Appearance known without a window: the desktop portal on Linux and other Unix desktops, and
/// the registry on Windows.
pub(crate) fn system_dark_hint() -> Option<bool> {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    {
        linux::portal::dark()
    }
    #[cfg(windows)]
    {
        Some(windows::appearance::dark())
    }
    #[cfg(not(any(
        windows,
        all(unix, not(any(target_vendor = "apple", target_os = "android")))
    )))]
    {
        None
    }
}

/// Follows appearance changes where winit does not report them (Linux and other Unix desktops,
/// and Windows, where windows are given a theme).
#[cfg_attr(
    not(any(
        windows,
        all(unix, not(any(target_vendor = "apple", target_os = "android")))
    )),
    allow(unused_variables)
)]
pub(crate) fn watch_appearance(changed: impl Fn() + Send + 'static) {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    linux::portal::watch(changed);
    #[cfg(windows)]
    windows::appearance::watch(changed);
}

/// The desktop's text settings for `window`, as the desktop's own applications read them: on
/// Linux and other Unix desktops, GNOME's from the portal on Wayland, and XSETTINGS or the X
/// resources on X11; on Windows, font smoothing. None elsewhere.
#[cfg_attr(
    not(all(unix, not(any(target_vendor = "apple", target_os = "android")))),
    allow(unused_variables)
)]
pub(crate) fn desktop_text(window: &Window) -> DesktopTextSettings {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    {
        let settings = match linux::is_wayland(window) {
            true => linux::portal::fonts(),
            false => linux::xsettings::fonts(),
        };
        settings.unwrap_or_default()
    }
    #[cfg(windows)]
    {
        windows::appearance::text()
    }
    #[cfg(not(any(
        windows,
        all(unix, not(any(target_vendor = "apple", target_os = "android")))
    )))]
    {
        DesktopTextSettings::default()
    }
}

/// The desktop's `ClearType` text contrast (`1000..=2200`) on Windows, or `None` elsewhere.
pub(crate) fn desktop_text_contrast() -> Option<u16> {
    #[cfg(windows)]
    {
        windows::appearance::text_contrast()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Calls `changed` when screens are connected, removed or rearranged, or their work areas change:
/// on macOS, Windows and X11. Call once, on the main thread.
#[cfg_attr(
    not(any(
        windows,
        target_os = "macos",
        all(unix, not(any(target_vendor = "apple", target_os = "android")))
    )),
    allow(unused_variables)
)]
pub(crate) fn watch_screens(changed: impl Fn() + Send + Sync + 'static) {
    #[cfg(target_os = "macos")]
    apple::watch_screens(changed);
    #[cfg(windows)]
    windows::watch_screens(changed);
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    linux::watch_screens(changed);
}

/// Follows the X11 text settings once an X11 `window` exists; the portal's come with the
/// appearance. Connecting to X from Wayland could start `XWayland` for nothing.
#[cfg_attr(
    not(all(unix, not(any(target_vendor = "apple", target_os = "android")))),
    allow(unused_variables)
)]
pub(crate) fn watch_desktop_text(window: &Window, changed: impl Fn() + Send + 'static) {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    if !linux::is_wayland(window) {
        linux::xsettings::watch(changed);
    }
}

/// Brings `window` to the front with the keyboard, restoring it if minimized. Wayland lets a
/// window take focus only from the user's own action, so there it asks for attention instead,
/// unless the `token` the desktop gave that action says it is the user's.
#[cfg_attr(
    not(all(unix, not(any(target_vendor = "apple", target_os = "android")))),
    allow(unused_variables)
)]
pub(crate) fn focus_window(window: &Window, token: Option<&str>) {
    #[cfg(not(any(target_os = "ios", target_os = "android", target_arch = "wasm32")))]
    {
        window.set_minimized(false);
        // A window comes forward only in the active application.
        #[cfg(target_os = "macos")]
        apple::dock::activate();
        window.focus_window();
        #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
        if linux::is_wayland(window) && !token.is_some_and(|token| linux::activate(window, token)) {
            window.request_user_attention(Some(winit::window::UserAttentionType::Informational));
        }
    }
}

/// Whether a window created transparent shows what is behind it: on macOS, Windows, Wayland on
/// Linux, and X11 with a compositing manager; not on X11 without one, on Wayland elsewhere, on
/// the web or on mobile.
#[cfg_attr(
    not(all(unix, not(any(target_vendor = "apple", target_os = "android")))),
    allow(unused_variables)
)]
pub(crate) fn shows_alpha(event_loop: &winit::event_loop::ActiveEventLoop) -> bool {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    {
        use winit::platform::wayland::ActiveEventLoopExtWayland;
        if event_loop.is_wayland() {
            cfg!(target_os = "linux")
        } else {
            linux::composited()
        }
    }
    #[cfg(not(all(unix, not(any(target_vendor = "apple", target_os = "android")))))]
    {
        cfg!(any(windows, target_os = "macos"))
    }
}

/// Lets the pointer through `window` to what is behind it, or stops doing so. `transparent`
/// tells whether the window keeps alpha.
#[cfg_attr(not(windows), allow(unused_variables))]
pub(crate) fn set_click_through(window: &Window, click_through: bool, transparent: bool) {
    // Unsupported on the web and mobile, where the error is the answer.
    let _ = window.set_cursor_hittest(!click_through);
    #[cfg(windows)]
    if click_through && !transparent {
        windows::show_layered(window);
    }
}

/// Asks for attention for `window`, or stops asking (except on Wayland, where only focus ends a
/// request).
#[cfg_attr(
    any(target_vendor = "apple", target_os = "android", target_arch = "wasm32"),
    allow(unused_variables)
)]
pub(crate) fn request_attention(window: &Window, attention: Option<Attention>) {
    // winit cannot cancel a request on macOS.
    #[cfg(target_os = "macos")]
    apple::dock::request_attention(attention);
    #[cfg(not(any(target_vendor = "apple", target_os = "android", target_arch = "wasm32")))]
    window.request_user_attention(attention.map(|attention| match attention {
        Attention::Informational => winit::window::UserAttentionType::Informational,
        Attention::Critical => winit::window::UserAttentionType::Critical,
    }));
}

/// Gives the process the application's identity where windows do not carry it (Windows).
#[cfg_attr(not(windows), allow(unused_variables))]
pub(crate) fn set_app_id(id: &str) {
    #[cfg(windows)]
    windows::set_app_id(id);
}

/// Shows `text` as the application badge, on its icon or on the taskbar buttons of `targets`,
/// drawn in `ink` on `fill` where CPUI draws it (Windows); `None` removes it.
#[cfg_attr(not(windows), allow(unused_variables))]
pub(crate) fn set_badge<'a>(
    targets: impl Iterator<Item = &'a Window>,
    text: Option<&str>,
    fill: Color,
    ink: Color,
) {
    #[cfg(target_os = "macos")]
    apple::dock::set_badge(text);
    #[cfg(windows)]
    windows::badge::set(
        targets,
        text.map(|text| windows::badge::Badge {
            text: text.to_owned(),
            fill,
            ink,
        }),
    );
}

/// Prepares a new window to show the application badge.
#[cfg_attr(not(windows), allow(unused_variables))]
pub(crate) fn attach_badge(window: &Window) {
    #[cfg(windows)]
    windows::badge::attach(window);
}

/// Calls `quit` when the user quits the application rather than closing a window: the Quit menu
/// item, Command + Q or the Dock; and `reopen` when the user opens the running application again,
/// such as from the Dock (macOS). Elsewhere quitting closes the windows.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub(crate) fn handle_app_events(
    quit: impl Fn() + Send + Sync + 'static,
    reopen: impl Fn() + Send + Sync + 'static,
) {
    #[cfg(target_os = "macos")]
    apple::handle_app_events(quit, reopen);
}

/// Makes a window about to be created stay over `parent`, as its owner on Windows. It minimizes
/// with `parent`, not on its own: a macOS child window minimized alone takes its parent's group
/// off the screen.
#[cfg_attr(not(windows), allow(unused_variables))]
pub(crate) fn parent_attributes(attributes: WindowAttributes, parent: &Window) -> WindowAttributes {
    let buttons = WindowButtons::all().difference(WindowButtons::MINIMIZE);
    let attributes = attributes.with_enabled_buttons(buttons);
    #[cfg(windows)]
    return windows::owned_by(attributes, parent);
    #[cfg(not(windows))]
    attributes
}

/// Minimizes `window` unless it minimizes only with its parent.
pub(crate) fn minimize(window: &Window) {
    if window.enabled_buttons().contains(WindowButtons::MINIMIZE) {
        window.set_minimized(true);
    }
}

/// Makes `window`, created hidden, stay over `parent` (X11, Wayland).
#[cfg_attr(
    not(all(unix, not(any(target_vendor = "apple", target_os = "android")))),
    allow(unused_variables)
)]
pub(crate) fn set_parent(window: &Window, parent: &Window) {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    linux::set_parent(window, parent);
}

/// Shows `window`, created or [hidden](hide_window), over `parent` if any. One opened without
/// taking the keyboard leaves it where it is.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub(crate) fn show_window(window: &Window, focused: bool, parent: Option<&Window>) {
    #[cfg(target_os = "macos")]
    {
        match focused {
            true => window.set_visible(true),
            false => apple::order_front(window),
        }
        // A child window shows as soon as it is added, so it is added once shown.
        if let Some(parent) = parent {
            apple::add_child(parent, window);
        }
    }
    #[cfg(not(target_os = "macos"))]
    window.set_visible(true);
}

/// Moves `window` to `position`; one not yet shown shows there.
#[cfg_attr(
    not(all(unix, not(any(target_vendor = "apple", target_os = "android")))),
    allow(unused_variables)
)]
pub(crate) fn move_window(window: &Window, position: winit::dpi::Position, shown: bool) {
    window.set_outer_position(position);
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    if !shown && !linux::is_wayland(window) {
        let at = position.to_physical::<i32>(window.scale_factor()).into();
        let _ = linux::hint_position(window, at);
    }
}

/// Gives `window`, which has no decorations, the system's sizing frame outside its content
/// (Windows). Ignored elsewhere.
#[cfg_attr(not(windows), allow(unused_variables))]
pub(crate) fn keep_sizing_frame(window: &Window) {
    #[cfg(windows)]
    windows::keep_sizing_frame(window);
}

/// Asks for `window`'s content to be `size`. Returns `true` where that applies at once with no
/// resize event to follow.
pub(crate) fn request_inner_size(window: &Window, size: LogicalSize<f32>) -> bool {
    #[cfg(windows)]
    return windows::request_inner_size(window, size);
    #[cfg(not(windows))]
    window.request_inner_size(size).is_some()
}

/// Whether `window` can hide once shown: not on Wayland, where a window shows until it closes,
/// nor on the web and mobile.
#[cfg_attr(
    not(all(unix, not(any(target_vendor = "apple", target_os = "android")))),
    allow(unused_variables)
)]
pub(crate) fn can_hide(window: &Window) -> bool {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    return !linux::is_wayland(window);
    #[cfg(not(all(unix, not(any(target_vendor = "apple", target_os = "android")))))]
    return !MOBILE && !cfg!(target_arch = "wasm32");
}

/// Hides `window` without closing it. A macOS child window leaves its parent first, which would
/// otherwise show it again with itself; [`show_window`] adds it back. Returns where to
/// [move](move_window) it before showing it again, where the window manager would place it anew
/// (X11).
pub(crate) fn hide_window(window: &Window) -> Option<winit::dpi::Position> {
    #[cfg(target_os = "macos")]
    apple::remove_from_parent(window);
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    let place = window.outer_position().ok().map(Into::into);
    #[cfg(not(all(unix, not(any(target_vendor = "apple", target_os = "android")))))]
    let place = None;
    window.set_visible(false);
    place
}

/// Shows the window menu of `window` at `(x, y)` in it, in logical pixels (Windows; winit shows
/// it nowhere else).
pub(crate) fn show_window_menu(window: &Window, (x, y): (f32, f32)) {
    window.show_window_menu(winit::dpi::LogicalPosition::new(x, y));
}

/// Marks `button`, in physical pixels of the window's content, as its maximize button, which
/// Windows 11 shows Snap Layouts on; `None` no longer. Ignored elsewhere.
#[cfg_attr(not(windows), allow(unused_variables))]
pub(crate) fn set_maximize_button(window: &Window, button: Option<Rect>) {
    #[cfg(windows)]
    windows::set_maximize_button(window, button);
}

/// Where the window buttons of an integrated title bar are (macOS); zero elsewhere.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub(crate) fn title_bar_insets(window: &Window) -> crate::window::TitleBarInsets {
    #[cfg(target_os = "macos")]
    return apple::title_bar_insets(window);
    #[cfg(not(target_os = "macos"))]
    crate::window::TitleBarInsets::default()
}

/// Does what a double click on the title bar does: on macOS what System Settings choose (zoom,
/// minimize or nothing), elsewhere maximize or restore.
pub(crate) fn title_bar_double_click(window: &Window) {
    #[cfg(target_os = "macos")]
    match apple::title_bar_double_click() {
        apple::DoubleClick::Zoom => {}
        apple::DoubleClick::Minimize => return minimize(window),
        apple::DoubleClick::Nothing => return,
    }
    window.set_maximized(!is_maximized(window));
}

/// Whether `window` is maximized, or on macOS zoomed.
pub(crate) fn is_maximized(window: &Window) -> bool {
    #[cfg(target_os = "macos")]
    return apple::is_zoomed(window);
    #[cfg(not(target_os = "macos"))]
    window.is_maximized()
}

/// Whether `window` is full screen, including while it enters or leaves full screen.
pub(crate) fn is_fullscreen(window: &Window) -> bool {
    #[cfg(target_os = "macos")]
    return apple::is_fullscreen(window) || window.fullscreen().is_some();
    #[cfg(not(target_os = "macos"))]
    window.fullscreen().is_some()
}

/// Whether keys follow Apple's conventions. A page in a browser follows the machine it runs on.
pub(crate) fn apple_keys() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web::apple();
    #[cfg(not(target_arch = "wasm32"))]
    cfg!(target_vendor = "apple")
}

/// Command exists only on Apple platforms; the Windows key does not count.
pub(crate) fn mods(modifiers: ModifiersState) -> crate::Mods {
    crate::Mods {
        cmd: apple_keys() && modifiers.super_key(),
        ctrl: modifiers.control_key(),
        alt: modifiers.alt_key(),
        shift: modifiers.shift_key(),
    }
}

/// The Latin letter or digit at `physical`'s place on a US layout, if any.
pub(crate) fn physical_shortcut_char(physical: PhysicalKey) -> Option<char> {
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    let c = match code {
        KeyCode::KeyA => 'a',
        KeyCode::KeyB => 'b',
        KeyCode::KeyC => 'c',
        KeyCode::KeyD => 'd',
        KeyCode::KeyE => 'e',
        KeyCode::KeyF => 'f',
        KeyCode::KeyG => 'g',
        KeyCode::KeyH => 'h',
        KeyCode::KeyI => 'i',
        KeyCode::KeyJ => 'j',
        KeyCode::KeyK => 'k',
        KeyCode::KeyL => 'l',
        KeyCode::KeyM => 'm',
        KeyCode::KeyN => 'n',
        KeyCode::KeyO => 'o',
        KeyCode::KeyP => 'p',
        KeyCode::KeyQ => 'q',
        KeyCode::KeyR => 'r',
        KeyCode::KeyS => 's',
        KeyCode::KeyT => 't',
        KeyCode::KeyU => 'u',
        KeyCode::KeyV => 'v',
        KeyCode::KeyW => 'w',
        KeyCode::KeyX => 'x',
        KeyCode::KeyY => 'y',
        KeyCode::KeyZ => 'z',
        KeyCode::Digit0 => '0',
        KeyCode::Digit1 => '1',
        KeyCode::Digit2 => '2',
        KeyCode::Digit3 => '3',
        KeyCode::Digit4 => '4',
        KeyCode::Digit5 => '5',
        KeyCode::Digit6 => '6',
        KeyCode::Digit7 => '7',
        KeyCode::Digit8 => '8',
        KeyCode::Digit9 => '9',
        _ => return None,
    };
    Some(c)
}

/// The key a shortcut names: on a layout whose letters are not Latin, such as Cyrillic or Greek,
/// or when Control produces an ASCII control character (such as `\x16` for `Ctrl+V`), the Latin
/// letter or digit at the key's place on a US layout, so Control + C copies wherever C is. Only
/// with Control or Command, as keys typed alone keep their own character.
pub(crate) fn shortcut_char(c: char, physical: PhysicalKey, command: bool) -> char {
    if (c.is_ascii() && !c.is_ascii_control()) || !command {
        return c;
    }
    physical_shortcut_char(physical).unwrap_or(c)
}

/// Lowercase key without modifiers (Option + S on macOS types ß but is still S).
#[cfg(not(any(target_os = "ios", target_os = "android", target_arch = "wasm32")))]
pub(crate) fn shortcut_key(event: &winit::event::KeyEvent) -> Option<char> {
    use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
    match event.key_without_modifiers() {
        winit::keyboard::Key::Character(c) => c.chars().next().map(|c| c.to_ascii_lowercase()),
        _ => None,
    }
}

/// Lowercase key; mobile and the browser have no unmodified character, so use the typed one.
#[cfg(any(target_os = "ios", target_os = "android", target_arch = "wasm32"))]
pub(crate) fn shortcut_key(event: &winit::event::KeyEvent) -> Option<char> {
    match &event.logical_key {
        winit::keyboard::Key::Character(c) => c.chars().next().map(|c| c.to_ascii_lowercase()),
        _ => None,
    }
}

/// The surface is destroyed on suspend: release and rebuild the window and renderer.
pub(crate) const SURFACE_LOST_ON_SUSPEND: bool = cfg!(target_os = "android");

/// The first frame can be drawn without waiting for a redraw request.
///
/// Windows sends no `WM_PAINT` to a hidden window, so it must draw before the window is shown.
pub(crate) const DRAW_ON_CREATE: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// Windows fill the screen and need safe area insets.
pub(crate) const MOBILE: bool = cfg!(any(target_os = "ios", target_os = "android"));

/// The screens `window` can be on, and the bounds of each in physical pixels; none on the web and
/// mobile.
pub(crate) fn monitors(window: &Window) -> (Vec<Monitor>, Vec<Rect>) {
    if MOBILE || cfg!(target_arch = "wasm32") {
        return (Vec::new(), Vec::new());
    }
    // Where the system does not tell, the work area is the whole screen.
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    let x11 = (!linux::is_wayland(window)).then(linux::work_areas).flatten();
    let work_area = |_monitor: &MonitorHandle, _bounds: Rect| -> Option<Rect> {
        #[cfg(windows)]
        return windows::work_area(_monitor);
        #[cfg(target_os = "macos")]
        return apple::work_area(_monitor);
        #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
        return x11.as_ref().and_then(|areas| areas.within(_bounds));
        #[allow(unreachable_code)]
        None
    };
    let (handles, screens) = screens::read(window.available_monitors(), window.primary_monitor());
    let monitors = handles.iter().zip(&screens).map(|(monitor, screen)| {
        let bounds = screen.physical;
        let work = work_area(monitor, bounds).map(|area| area.intersect(bounds));
        let work = work.filter(|area| area.w > 0.0 && area.h > 0.0);
        Monitor {
            bounds: screen.logical,
            work_area: screen.logical_area(work.unwrap_or(bounds)),
            scale: screen.scale,
            primary: screen.primary,
        }
    });
    (
        monitors.collect(),
        screens.iter().map(|s| s.physical).collect(),
    )
}

/// Whether a wheel delta of `x` and `y` lines is whole notches of a mouse wheel, which glide.
/// On Windows and Linux a notch is a whole line, and a precision touchpad or a finer wheel sends
/// parts of one, which scroll as they come. macOS and browsers also count a wheel in parts.
pub(crate) fn wheel_notches(x: f32, y: f32) -> bool {
    let whole = cfg!(any(
        windows,
        all(
            unix,
            not(any(target_vendor = "apple", target_os = "android"))
        )
    ));
    !whole || (x.fract() == 0.0 && y.fract() == 0.0)
}

/// Logical pixels a wheel delta of one scrolls across and down, given the width of a character
/// and the height of a `line` of text, and a `page`. It stands for lines, or characters across:
/// as many as the user sets for a notch on Windows, or a page; the lines macOS and browsers count,
/// already sped up as the wheel turns faster, macOS's as tall as its own scroll views make them;
/// three for a notch elsewhere, as on Windows by default.
pub(crate) fn wheel_step(char: f32, line: f32, page: (f32, f32)) -> (f32, f32) {
    #[cfg(windows)]
    {
        let (across, down) = windows::wheel_scroll();
        (
            across.map_or(page.0, |n| n * char),
            down.map_or(page.1, |n| n * line),
        )
    }
    #[cfg(target_os = "macos")]
    {
        let _ = (char, line, page);
        let line = apple::wheel_line();
        (line, line)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (char, page);
        let lines = if cfg!(any(target_os = "ios", target_arch = "wasm32")) {
            1.0
        } else {
            3.0
        };
        (lines * line, lines * line)
    }
}

/// What a touchpad did between two frames, where the system follows its gestures itself.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct TouchpadMotion {
    /// How far a pan moved what is under the fingers, in physical pixels right and down.
    pub(crate) pan: (f32, f32),
    /// The factor a pinch zoomed by, 1 for none.
    pub(crate) zoom: f32,
    /// A pan began.
    pub(crate) began: bool,
    /// The gesture and its momentum ended.
    pub(crate) ended: bool,
}

impl Default for TouchpadMotion {
    fn default() -> TouchpadMotion {
        TouchpadMotion {
            pan: (0.0, 0.0),
            zoom: 1.0,
            began: false,
            ended: false,
        }
    }
}

/// Platform features of one window.
pub(crate) struct Native {
    /// Pans and pinches of a precision touchpad. `None` where the system does not offer them.
    #[cfg(windows)]
    touchpad: Option<windows::Touchpad>,
    /// What other programs drag over the window and drop on it, with where. `None` where winit
    /// reports files alone, or the window could not take a drop target.
    #[cfg(windows)]
    drops: Option<windows::DropTarget>,
    #[cfg(target_os = "macos")]
    drops: Option<apple::DropTarget>,
    /// Requests a redraw on each display refresh while running. `None` if creation failed.
    #[cfg(any(target_vendor = "apple", target_os = "android"))]
    clock: Option<FrameClock>,
    /// Also wakes the event loop for application timers if DWM is unavailable.
    #[cfg(windows)]
    pub(crate) clock: FrameClock,
}

#[cfg(target_os = "android")]
use android::FrameClock;
#[cfg(target_vendor = "apple")]
use apple::DisplayLink as FrameClock;
#[cfg(windows)]
use windows::FrameClock;

impl Native {
    /// The frame clock requests a redraw on each refresh (Apple platforms, Android and Windows).
    #[cfg_attr(
        not(any(target_vendor = "apple", target_os = "android", windows)),
        allow(unused_variables)
    )]
    pub(crate) fn attach(window: &Arc<Window>) -> Native {
        #[cfg(target_os = "macos")]
        {
            apple::capture_inserted_text(window);
            apple::keep_window_drags(window);
        }
        #[cfg(windows)]
        windows::follow_suggested_place(window);
        Native {
            #[cfg(windows)]
            touchpad: windows::Touchpad::attach(window),
            #[cfg(windows)]
            drops: windows::DropTarget::attach(window),
            #[cfg(target_os = "macos")]
            drops: apple::DropTarget::attach(window),
            #[cfg(target_vendor = "apple")]
            clock: {
                let tick = Arc::clone(window);
                FrameClock::new(window, move || tick.request_redraw())
            },
            #[cfg(any(target_os = "android", windows))]
            clock: FrameClock::new(window),
        }
    }

    /// What a touchpad did since the last call (Windows; elsewhere it comes as window events).
    pub(crate) fn touchpad_motion(&self) -> Option<TouchpadMotion> {
        #[cfg(windows)]
        return self.touchpad.as_ref()?.take();
        #[cfg(not(windows))]
        None
    }

    /// What was dragged over the window or dropped on it since the last call (Windows and macOS;
    /// elsewhere winit reports files as window events).
    #[cfg(any(windows, target_os = "macos"))]
    pub(crate) fn take_drops(&self) -> Option<drops::Drops> {
        self.drops.as_ref()?.take()
    }

    /// Whether a touchpad gesture runs, which takes a frame at a time to follow.
    pub(crate) fn touchpad_running(&self) -> bool {
        #[cfg(windows)]
        return self.touchpad.as_ref().is_some_and(windows::Touchpad::running);
        #[cfg(not(windows))]
        false
    }

    /// Without it the caller animates on a timer.
    pub(crate) fn has_frame_clock(&self) -> bool {
        #[cfg(any(target_vendor = "apple", target_os = "android"))]
        return self.clock.is_some();
        #[cfg(windows)]
        return self.clock.works();
        #[cfg(not(any(target_vendor = "apple", target_os = "android", windows)))]
        false
    }

    #[cfg_attr(
        not(any(target_vendor = "apple", target_os = "android", windows)),
        allow(unused_variables)
    )]
    pub(crate) fn set_animating(&mut self, animating: bool) {
        #[cfg(windows)]
        self.clock.set_running(animating);
        #[cfg(any(target_vendor = "apple", target_os = "android"))]
        if let Some(clock) = &mut self.clock {
            clock.set_running(animating);
        }
    }
}

/// Adds text the input method inserted directly to a key event (macOS).
#[cfg(target_os = "macos")]
pub(crate) use apple::with_inserted_text as key_event;

/// No-op: winit provides the text here.
#[cfg(not(target_os = "macos"))]
pub(crate) fn key_event(event: KeyEvent) -> KeyEvent {
    event
}

/// Text input from a system control or CPUI's input method (iOS, Android, X11).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    not(any(
        target_os = "ios",
        target_os = "android",
        all(unix, not(any(target_vendor = "apple", target_os = "android")))
    )),
    allow(dead_code)
)]
pub(crate) enum TextEvent {
    Commit(String),
    /// Composing text and the input method's cursor in it (a byte range; `None` is the end);
    /// empty text ends composition.
    Preedit(String, Option<(usize, usize)>),
    /// A key the control leaves to the text input, such as Enter, an arrow, or Backspace with
    /// nothing left in the control.
    #[cfg(any(target_os = "ios", target_os = "android"))]
    Key(crate::input::Key),
}

/// Syncs the system text control and returns true, where one handles input (iOS, `CpuiActivity`
/// on Android, and CPUI's XIM client on X11). It shows or hides the keyboard by focus and resets
/// when focus switches inputs. On false the caller toggles the IME through winit.
#[cfg_attr(not(target_os = "ios"), allow(unused_variables))]
pub(crate) fn sync_text_field(
    window: &Arc<Window>,
    focused: bool,
    area: Option<Rect>,
    switched: bool,
) -> bool {
    #[cfg(target_os = "ios")]
    {
        apple::focus_text_field(window, focused, area, switched);
        true
    }
    #[cfg(target_os = "android")]
    {
        android::sync_text_input(focused, switched)
    }
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    {
        linux::ime_sync(window, focused, area, switched)
    }
    #[cfg(not(any(
        target_os = "ios",
        target_os = "android",
        all(unix, not(any(target_vendor = "apple", target_os = "android")))
    )))]
    {
        false
    }
}

/// Forwards a key event to the input method CPUI owns (X11); returns whether it consumed the key.
pub(crate) fn ime_key(window: &Window, pressed: bool) -> bool {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    return linux::ime_key(window, pressed);
    #[cfg(not(all(unix, not(any(target_vendor = "apple", target_os = "android")))))]
    {
        let _ = (window, pressed);
        false
    }
}

/// Tells the input method CPUI owns (X11) that the window gained or lost the keyboard focus.
pub(crate) fn ime_focus(window: &Window, focused: bool) {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    linux::ime_focus(window, focused);
    #[cfg(not(all(unix, not(any(target_vendor = "apple", target_os = "android")))))]
    let _ = (window, focused);
}

/// Removes the input context of a closed window.
pub(crate) fn ime_close(window: &Window) {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    linux::ime_close(window);
    #[cfg(not(all(unix, not(any(target_vendor = "apple", target_os = "android")))))]
    let _ = window;
}

/// How often to check the input method CPUI owns (X11) while a text field wants it.
pub(crate) fn ime_polling() -> Option<std::time::Duration> {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    return linux::ime_polling();
    #[cfg(not(all(unix, not(any(target_vendor = "apple", target_os = "android")))))]
    None
}

/// Handles the pending messages of the input method CPUI owns (X11) and returns whether any text
/// changed.
pub(crate) fn ime_poll() -> bool {
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    return linux::ime_poll();
    #[cfg(not(all(unix, not(any(target_vendor = "apple", target_os = "android")))))]
    false
}

/// Places the composition window of the IME at the caret `area`, in logical pixels, after winit
/// has placed the candidates. Only Windows needs it.
pub(crate) fn place_ime_composition(window: &Window, area: Rect) {
    #[cfg(windows)]
    windows::place_composition(window, area);
    #[cfg(not(windows))]
    let _ = (window, area);
}

/// Merges system control or input method text into `input`; `trace` logs to stderr.
pub(crate) fn take_text(window: Option<&Window>, input: &mut Input, trace: bool) {
    #[cfg(not(all(unix, not(any(target_vendor = "apple", target_os = "android")))))]
    let _ = window;
    #[cfg(target_os = "ios")]
    let events = apple::take_text_events();
    #[cfg(target_os = "android")]
    let events = android::take_text_events();
    #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
    let events = linux::ime_take_text(window);
    #[cfg(not(any(
        target_os = "ios",
        target_os = "android",
        all(unix, not(any(target_vendor = "apple", target_os = "android")))
    )))]
    let events: Vec<TextEvent> = Vec::new();
    for event in events {
        if trace {
            eprintln!("cpui: text {event:?}");
        }
        match event {
            TextEvent::Commit(text) => {
                input.preedit.clear();
                input.preedit_cursor = None;
                input.text.push_str(&text);
            }
            TextEvent::Preedit(text, cursor) => {
                (input.preedit, input.preedit_cursor) = (text, cursor);
            }
            #[cfg(any(target_os = "ios", target_os = "android"))]
            TextEvent::Key(key) => input.push_key(key),
        }
    }
}

#[cfg(test)]
mod tests;
