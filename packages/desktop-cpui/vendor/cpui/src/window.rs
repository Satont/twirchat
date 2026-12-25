//! Windows: identity, opening and closing, the title bar, focus, asking for attention, the
//! screens, the native handle, and the application badge.

use std::fmt::Display;
use std::hash::Hash;

use cpui_render::Rect;
use winit::raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};

use crate::app::Options;
use crate::id::Id;
use crate::platform;
use crate::style::Length;
use crate::ui::Ui;

/// Where the window buttons of an [integrated title bar](Options::integrated_title_bar) are, in
/// logical pixels; returned by [`Ui::title_bar_insets`].
///
/// Keep the controls of a bar at the top of the window [`left`](Self::left) and
/// [`right`](Self::right) clear of the buttons, and make the bar at least [`height`](Self::height)
/// tall so that its contents line up with them. All are zero with the system title bar and in
/// full screen.
///
/// # Examples
///
/// ```
/// use cpui::TitleBarInsets;
///
/// let insets = TitleBarInsets::new(78.0, 0.0, 28.0);
/// assert_eq!((insets.left, insets.right, insets.height), (78.0, 0.0, 28.0));
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct TitleBarInsets {
    /// The width the window buttons take at the left, with their margins.
    pub left: f32,
    /// The width the window buttons take at the right, with their margins.
    pub right: f32,
    /// The height of the title bar.
    pub height: f32,
}

impl TitleBarInsets {
    /// Insets of `left`, `right` and `height`, as a host sets with
    /// [`Context::set_title_bar_insets`](crate::Context::set_title_bar_insets).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::TitleBarInsets;
    ///
    /// let insets = TitleBarInsets::new(72.0, 0.0, 28.0);
    /// assert_eq!(insets.height, 28.0);
    /// ```
    pub const fn new(left: f32, right: f32, height: f32) -> TitleBarInsets {
        TitleBarInsets {
            left,
            right,
            height,
        }
    }
}

/// A screen, in logical pixels as [`Ui::window_position`] counts them; returned by
/// [`Ui::monitors`] and [`Ui::window_monitor`].
///
/// Screens of different scales sit side by side in these coordinates, as they are arranged in
/// the system's settings, each as many logical pixels wide as its scale gives it.
///
/// # Examples
///
/// ```
/// # cpui::doctest::show(move |ui| {
/// // A panel at the top right of the screen the window is on, clear of the menu bar and Dock.
/// if let Some(monitor) = ui.window_monitor() {
///     let area = monitor.work_area;
///     ui.set_window_position(area.right() - 320.0 - 16.0, area.y + 16.0);
/// }
/// # });
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Monitor {
    /// The whole screen.
    pub bounds: Rect,
    /// The part of it windows go in: without the menu bar, the Dock or the taskbar. The whole
    /// screen where the system does not tell, as on Wayland.
    pub work_area: Rect,
    /// Physical pixels per logical pixel: 2 on a Retina screen.
    pub scale: f32,
    /// Whether it is the main screen. None is on Wayland.
    pub primary: bool,
}

/// A window of the application.
///
/// The main window opened by [`run`](crate::run) is [`Window::MAIN`]. Other windows are opened by
/// name with [`Ui::open_window`], or with [`AppControl::open_window`](crate::AppControl::open_window)
/// when no window is being built.
///
/// All windows share one [`App`](crate::App): every window calls [`App::ui`](crate::App::ui) when
/// it draws a frame, and [`Ui::window`] tells which window is being built.
///
/// # Examples
///
/// ```
/// use cpui::{App, Options, Ui, Window};
///
/// #[derive(Default)]
/// struct Notes {
///     autosave: bool,
/// }
///
/// impl App for Notes {
///     fn ui(&mut self, ui: &mut Ui<'_>) {
///         if ui.window() == Window::named("settings") {
///             ui.switch(&mut self.autosave, "Autosave");
///             return;
///         }
///         if ui.button("Settings…").clicked() {
///             ui.open_window(Window::named("settings"), Options::new("Settings").size(360, 240));
///         }
///     }
/// }
/// # cpui::doctest::run(Notes::default());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Window(Id);

impl Window {
    /// The main window: the one opened by [`run`](crate::run).
    pub const MAIN: Window = Window(Id::ROOT);

    /// Returns the window named `key`. The same name is always the same window.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Window;
    ///
    /// assert_eq!(Window::named("settings"), Window::named("settings"));
    /// assert_ne!(Window::named("settings"), Window::MAIN);
    /// // Several windows of the same kind can be told apart by number.
    /// assert_ne!(Window::named(("document", 1)), Window::named(("document", 2)));
    /// ```
    pub fn named(key: impl Hash) -> Window {
        Window(Id::ROOT.with(("window", key)))
    }
}

impl Ui<'_> {
    /// Returns the window being built.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Window;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.window() == Window::MAIN {
    ///     ui.title("Main window");
    /// } else {
    ///     ui.title("Settings");
    /// }
    /// # });
    /// ```
    pub fn window(&self) -> Window {
        self.ctx.window
    }

    /// Opens `window` after this frame, or raises it if open, showing it if
    /// [hidden](Self::hide_window).
    ///
    /// The settings of the window itself in `options` apply to the new window, such as its title,
    /// size, position and decorations. All windows share the theme, appearance, fonts, keymap and
    /// locale, and these settings in `options` are ignored. iOS and Android have a single window,
    /// and the request is ignored there.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Options, Window};
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("About").clicked() {
    ///     let options = Options::new("About").size(320, 200).resizable(false);
    ///     ui.open_window(Window::named("about"), options);
    /// }
    /// # });
    /// ```
    pub fn open_window(&mut self, window: Window, options: Options) {
        self.ctx.open_windows.push((window, options));
    }

    /// Closes this window after the frame without asking
    /// [`App::close_requested`](crate::App::close_requested). After the last one, the app quits
    /// unless [`App::update`](crate::App::update) keeps it running. The close button of a title
    /// bar of the app's own asks with [`Self::request_close`] instead.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Done").clicked() {
    ///     ui.close_window();
    /// }
    /// # });
    /// ```
    pub fn close_window(&mut self) {
        self.ctx.close_window = true;
    }

    /// Closes this window after the frame as the close button of the system's title bar does:
    /// [`App::close_requested`](crate::App::close_requested) is asked first, for the windows
    /// [over it](crate::Options::parent) and then this one, and either all close or none does.
    /// Use it for the close button of a title bar of the app's own.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Close").ghost().clicked() {
    ///     ui.request_close();
    /// }
    /// # });
    /// ```
    pub fn request_close(&mut self) {
        self.ctx.request_close = true;
    }

    /// Hides this window after the frame without closing it: it keeps its state, such as scroll
    /// positions and text being edited, and the windows [over it](crate::Options::parent) hide
    /// with it. It stays open, so the app keeps running, as one in the tray or menu bar does.
    /// [`AppControl::show_window`](crate::AppControl::show_window),
    /// [`AppControl::focus_window`](crate::AppControl::focus_window) and opening it again show it.
    /// Ignored on Wayland, which cannot hide a window once shown, on the web and on mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Hide to tray").clicked() {
    ///     ui.hide_window();
    /// }
    /// # });
    /// ```
    pub fn hide_window(&mut self) {
        self.ctx.hide_window = true;
    }

    /// Returns whether the window `window` is open.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Button, Options, Window};
    /// # cpui::doctest::show(move |ui| {
    /// let settings = Window::named("settings");
    /// let open = ui.is_window_open(settings);
    /// if ui.button("Settings…").disabled(open).clicked() {
    ///     ui.open_window(settings, Options::new("Settings"));
    /// }
    /// # });
    /// ```
    pub fn is_window_open(&self, window: Window) -> bool {
        self.ctx.windows.contains(&window)
    }

    /// Where the window buttons of an [integrated title bar](Options::integrated_title_bar) are.
    /// All are zero with the system title bar and in full screen.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let bar = ui.title_bar_insets();
    /// ui.row().min_h(bar.height).pl(bar.left).pr(bar.right).drag_window().children(|ui| {
    ///     ui.text("Notes");
    /// });
    /// # });
    /// ```
    pub fn title_bar_insets(&self) -> TitleBarInsets {
        self.ctx.title_bar_insets
    }

    /// Returns where the window is on the screen: its top left corner, with the title bar, in
    /// logical pixels, as [`Options::position`] takes it. Keep it to open the window at the same
    /// place the next time. `None` where the system does not tell: on Wayland, the web and mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut saved = None;
    /// # cpui::doctest::show(move |ui| {
    /// if let Some(position) = ui.window_position() {
    ///     saved = Some((position, ui.window_size()));
    /// }
    /// # });
    /// ```
    pub fn window_position(&self) -> Option<(f32, f32)> {
        self.ctx.position_read.set(true);
        self.ctx.window_position
    }

    /// Returns the screens, the main one among them, read when first asked for and again when
    /// screens are connected, removed or rearranged, or their work areas change. Empty where the
    /// system does not tell: on the web and mobile, and without a window.
    ///
    /// # Examples
    ///
    /// ```
    /// # let saved = (2400.0, 300.0);
    /// # cpui::doctest::show(move |ui| {
    /// // Back from a screen that is no longer connected.
    /// let monitors = ui.monitors();
    /// let shown = monitors.iter().any(|m| m.work_area.contains(saved.0, saved.1));
    /// if !monitors.is_empty() && !shown {
    ///     ui.set_window_position(64, 64);
    /// }
    /// # });
    /// ```
    pub fn monitors(&self) -> &[Monitor] {
        self.screens().map_or(&[], |(monitors, _)| monitors)
    }

    /// Returns the screen the window is on, the one with most of it. `None` where
    /// [`monitors`](Self::monitors) is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if let Some(monitor) = ui.window_monitor() {
    ///     let (w, h) = (monitor.work_area.w * 0.8, monitor.work_area.h * 0.8);
    ///     ui.set_window_size(w, h);
    /// }
    /// # });
    /// ```
    pub fn window_monitor(&self) -> Option<Monitor> {
        let bounds = platform::screens::bounds(&self.ctx.native.as_ref()?.current_monitor()?);
        let (monitors, physical) = self.screens()?;
        let at = physical.iter().position(|&b| b == bounds)?;
        monitors.get(at).copied()
    }

    /// The screens and their bounds in physical pixels, read once until they change.
    fn screens(&self) -> Option<&(Vec<Monitor>, Vec<Rect>)> {
        let window = self.ctx.native.as_ref()?;
        Some(self.ctx.monitors.get_or_init(|| platform::monitors(window)))
    }

    /// Moves the window after the frame, so that its top left corner is at (`x`, `y`) on the
    /// screen, in logical pixels. Ignored on Wayland, where a window cannot place itself, and on
    /// mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Move to the corner").clicked() {
    ///     ui.set_window_position(24, 24);
    /// }
    /// # });
    /// ```
    pub fn set_window_position(&mut self, x: impl Length, y: impl Length) {
        self.ctx.move_window = Some((x.px(), y.px()));
    }

    /// Resizes the window after the frame, so that its content is `width` × `height` logical
    /// pixels, within its minimum and maximum size. Ignored on mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut compact = false;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.checkbox(&mut compact, "Compact").changed() {
    ///     let (width, height) = if compact { (240, 120) } else { (560, 460) };
    ///     ui.set_window_size(width, height);
    /// }
    /// # });
    /// ```
    pub fn set_window_size(&mut self, width: impl Length, height: impl Length) {
        self.ctx.resize_window = Some((width.px(), height.px()));
    }

    /// Minimizes the window after the frame, as the minimize button of the system's title bar
    /// does. [`Self::focus_window`] brings it back. Ignored on the web and mobile, and for a window
    /// opened over another with [`Options::parent`], which minimizes with it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Minimize").clicked() {
    ///     ui.minimize_window();
    /// }
    /// # });
    /// ```
    pub fn minimize_window(&mut self) {
        self.ctx.minimize_window = true;
    }

    /// Returns whether the window is maximized, or on macOS zoomed, so that a title bar of the
    /// app's own shows its maximize button as a restore button. Always `false` on the web and
    /// mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let maximized = ui.window_maximized();
    /// if ui.button(if maximized { "Restore" } else { "Maximize" }).clicked() {
    ///     ui.set_window_maximized(!maximized);
    /// }
    /// # });
    /// ```
    pub fn window_maximized(&self) -> bool {
        self.ctx.window_maximized
    }

    /// Returns whether the window is full screen, so that a title bar of the app's own can hide
    /// its caption controls while full screen. Always `false` on the web and mobile.
    pub fn window_fullscreen(&self) -> bool {
        self.ctx.window_fullscreen
    }

    /// Maximizes the window after the frame, or with `false` restores it, as the maximize button
    /// of the system's title bar does. On macOS the window zooms to fill the screen apart from
    /// the menu bar and the Dock; full screen is [`Self::set_fullscreen`]. To open a window
    /// maximized, use [`Options::maximized`]. Ignored on the web and mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Maximize").clicked() {
    ///     ui.set_window_maximized(true);
    /// }
    /// # });
    /// ```
    pub fn set_window_maximized(&mut self, maximized: bool) {
        self.ctx.maximize_window = Some(maximized);
    }

    /// Shows or hides the system's title bar and border after this frame.
    ///
    /// [`Options::decorations`] sets how the window opens. You can pass a setting every frame:
    /// CPUI asks the system only when the setting changes, even if the system has since changed
    /// the decorations. A change asked for while the window is full screen takes effect when it
    /// leaves full screen. Ignored on the web and mobile and for transparent windows on Windows,
    /// which always have no decorations.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut system_bar = true;
    /// # cpui::doctest::show(move |ui| {
    /// ui.checkbox(&mut system_bar, "System title bar");
    /// ui.set_decorations(system_bar);
    /// # });
    /// ```
    pub fn set_decorations(&mut self, decorations: bool) {
        self.ctx.window_decorations = Some(decorations);
    }

    /// Lets the pointer through the window to what is behind it, or stops doing so; see
    /// [`Options::click_through`]. A window the pointer goes through gets no clicks to turn this
    /// off with: do it from another window, a shortcut or a timer, through the state the windows
    /// share. Ignored on the web and mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Window;
    /// # let mut locked = false;
    /// # cpui::doctest::show(move |ui| {
    /// if ui.window() == Window::named("overlay") {
    ///     ui.set_click_through(locked);
    /// } else {
    ///     ui.switch(&mut locked, "Lock the overlay");
    /// }
    /// # });
    /// ```
    pub fn set_click_through(&mut self, click_through: bool) {
        self.ctx.click_through = Some(click_through);
    }

    /// Moves the window with the pointer while it is held down, as dragging a title bar does. Call
    /// it while something of the app's own is pressed, such as a drawn handle or the body of a
    /// small floating window: the window moves once the pointer has gone further than a click
    /// moves, so a press let go before that is still a click, and a right click stays the app's.
    /// For a title bar, use [`Container::drag_window`](crate::Container::drag_window). Mobile and
    /// the web ignore it.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let (_, body) = ui.column().w(48).h(48).children_with_response(|_| {});
    /// if body.pressed() {
    ///     ui.drag_window();
    /// }
    /// if body.clicked() {
    ///     // Open the main window.
    /// }
    /// if body.secondary_clicked() {
    ///     // Show a menu of the app's own.
    /// }
    /// # });
    /// ```
    pub fn drag_window(&mut self) {
        if !platform::MOBILE && cfg!(not(target_arch = "wasm32")) {
            self.ctx.move_window_with_press();
        }
    }

    /// Shows the window's system menu after the frame, with its top left corner at (`x`, `y`) in
    /// the window, in logical pixels: restore, move, size, minimize, maximize and close, as the
    /// title bar's menu on Windows. A right click on the empty space of a
    /// [title bar](crate::Container::drag_window) and Alt + Space show it already; call it for an
    /// app icon in a title bar of the app's own. Ignored elsewhere than on Windows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::IconName;
    /// # cpui::doctest::show(move |ui| {
    /// let icon = ui.button("Window menu").icon(IconName::Menu).icon_only().ghost();
    /// let icon = icon.tooltip("Window menu").response();
    /// if icon.clicked() {
    ///     let at = icon.rect();
    ///     ui.show_window_menu(at.x, at.bottom());
    /// }
    /// # });
    /// ```
    pub fn show_window_menu(&mut self, x: impl Length, y: impl Length) {
        self.ctx.window_menu = Some((x.px(), y.px()));
    }

    /// Returns whether this window has the keyboard, that is, whether it is the active window. A
    /// title bar of the app's own can dim when it is not, as the system's does.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// let focused = ui.window_focused();
    /// ui.text("Notes").when(!focused, |title| title.muted());
    /// # });
    /// ```
    pub fn window_focused(&self) -> bool {
        self.ctx.window_focused
    }

    /// Brings this window to the front and gives it the keyboard after the frame, restoring it if
    /// it is minimized: for example when the user picks a notification about it. Call it once,
    /// when that happens.
    ///
    /// Wayland lets a window take focus only from the user's own action, so there the window
    /// asks for attention instead, as with [`Attention::Informational`]. Ignored on the web and
    /// mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # let mut picked_notification = true;
    /// # cpui::doctest::show(move |ui| {
    /// if std::mem::take(&mut picked_notification) {
    ///     ui.focus_window();
    /// }
    /// # });
    /// ```
    pub fn focus_window(&mut self) {
        self.ctx.focus_window = true;
    }

    /// Asks for the user's attention without taking focus, for example while waiting for their
    /// approval. See [`Attention`] for what each system shows. The request ends when the window
    /// is focused or with [`Self::cancel_attention`].
    ///
    /// Asking again while a request is on does not restart it, so it can be asked every frame
    /// while waiting; once the window has been focused, asking again makes a new request. A
    /// focused window does not ask. Ignored on the web and mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Attention;
    /// # let waiting = true;
    /// # cpui::doctest::show(move |ui| {
    /// if waiting {
    ///     ui.request_attention(Attention::Critical);
    /// }
    /// # });
    /// ```
    pub fn request_attention(&mut self, attention: Attention) {
        self.ctx.attention = Some(Some(attention));
    }

    /// Stops asking for attention, as requested with [`Self::request_attention`]. Wayland ends a
    /// request only when the window is focused.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Approve").clicked() {
    ///     ui.cancel_attention();
    /// }
    /// # });
    /// ```
    pub fn cancel_attention(&mut self) {
        self.ctx.attention = Some(None);
    }

    /// Shows `text`, such as a count of unread items, on the application's icon after the frame:
    /// in the Dock on macOS, and over each window's taskbar button on Windows, where it fits
    /// about two characters. The badge stays until changed or [`Self::clear_badge`]. Setting the
    /// same text again, as every frame may, costs nothing. Ignored on Linux, which has no common
    /// badge, on the web and on mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # let unread = 3;
    /// # cpui::doctest::show(move |ui| {
    /// if unread > 0 {
    ///     ui.set_badge(unread);
    /// } else {
    ///     ui.clear_badge();
    /// }
    /// # });
    /// ```
    pub fn set_badge(&mut self, text: impl Display) {
        self.ctx.badge.set(text);
    }

    /// Removes the badge shown with [`Self::set_badge`].
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Mark all as read").clicked() {
    ///     ui.clear_badge();
    /// }
    /// # });
    /// ```
    pub fn clear_badge(&mut self) {
        self.ctx.badge.clear();
    }
}

/// How a window asks for attention with [`Ui::request_attention`].
///
/// # Examples
///
/// ```
/// use cpui::Attention;
///
/// assert_ne!(Attention::Informational, Attention::Critical);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Attention {
    /// A passing signal: the Dock icon bounces once on macOS, and the taskbar button flashes on
    /// Windows. Linux marks the window as urgent.
    Informational,
    /// Until the user responds: the Dock icon bounces until the application is active on macOS,
    /// and the window and its taskbar button flash on Windows. Linux marks the window as urgent.
    Critical,
}

/// The native window being drawn, for platform APIs and libraries that take one: to parent a
/// system dialog, or to bring the window forward from code of the app's own. Unavailable without
/// a window.
///
/// # Examples
///
/// ```
/// use cpui::raw_window_handle::{HasWindowHandle, RawWindowHandle};
///
/// # cpui::doctest::show(move |ui| {
/// if let Ok(handle) = ui.window_handle() {
///     if let RawWindowHandle::Win32(win32) = handle.as_raw() {
///         let _hwnd = win32.hwnd;
///     }
/// }
/// # });
/// ```
impl HasWindowHandle for Ui<'_> {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.ctx.native.as_ref().ok_or(HandleError::Unavailable)?.window_handle()
    }
}

/// The display connection of the window being drawn, which a Wayland or X11 handle needs along
/// with it. Unavailable without a window.
impl HasDisplayHandle for Ui<'_> {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.ctx.native.as_ref().ok_or(HandleError::Unavailable)?.display_handle()
    }
}
