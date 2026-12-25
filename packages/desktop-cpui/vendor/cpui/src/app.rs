//! Application entry point, window options and [`run`].

mod runner;
mod touch;
mod view;

use std::sync::Arc;

use cpui_render::{FontSet, FontSpec, Frame, Rect};
use winit::event_loop::EventLoop;

use crate::action::Keymap;
use crate::locale::Locale;
use crate::style::Length;
use crate::theme::Theme;
use crate::ui::{Bitmap, Ui};
use crate::window::Window;
pub use runner::WakeRedrawState;
use runner::Runner;

/// An application.
///
/// # Examples
///
/// ```
/// use cpui::{App, Ui, Window};
///
/// struct Editor {
///     dirty: bool,
///     confirming: bool,
/// }
///
/// impl App for Editor {
///     fn ui(&mut self, ui: &mut Ui<'_>) {
///         ui.checkbox(&mut self.dirty, "Unsaved changes");
///         if std::mem::take(&mut self.confirming) {
///             ui.open_dialog("discard");
///         }
///         let discard = ui
///             .alert_dialog("discard", "Discard changes?")
///             .confirm("Discard")
///             .danger();
///         if discard.confirmed() {
///             self.dirty = false;
///             ui.quit();
///         }
///     }
///
///     fn close_requested(&mut self, _window: Window) -> bool {
///         self.confirming = self.dirty;
///         !self.dirty
///     }
/// }
/// # cpui::doctest::run(Editor { dirty: false, confirming: false });
/// ```
pub trait App: 'static {
    /// Declares the interface of this frame.
    fn ui(&mut self, ui: &mut Ui<'_>);

    /// Paints an area declared with [`Ui::custom_area`].
    ///
    /// It runs only while some of the area is redrawn, which a change elsewhere in the window need
    /// not cause, and may run more than once in a frame. So only draw here, the same each time, and
    /// leave changes of state to [`ui`](Self::ui).
    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        let _ = (tag, frame, rect);
    }

    /// Called when the user closes a window; false keeps it open. Once it closes,
    /// [`update`](Self::update) runs, which by default quits after the last window.
    ///
    /// On macOS, quitting with the Quit menu item, Command + Q or the Dock asks
    /// [`quit_requested`](Self::quit_requested) first, and otherwise asks each open window in
    /// turn, exiting only if all agree; one that refuses keeps every window open. A logout,
    /// restart or shutdown quits without asking.
    fn close_requested(&mut self, window: Window) -> bool {
        let _ = window;
        true
    }

    /// Called when the system asks the application itself to quit (for example, Command + Q, the
    /// application menu, or Dock Quit on macOS), as distinct from closing a single window.
    ///
    /// Returning `None` (the default) falls back to asking [`close_requested`](Self::close_requested)
    /// for each open window. Returning `Some(true)` exits immediately; returning `Some(false)`
    /// cancels quitting.
    fn quit_requested(&mut self) -> Option<bool> {
        None
    }

    /// Runs when the app starts, when a [`Waker`] wakes it and after a window closes, before any
    /// window draws, and also with no window open. Here the app reads what other threads sent it,
    /// such as the clicks on a tray icon, and opens or closes windows.
    ///
    /// By default it quits once no window is open. An app that keeps running without windows,
    /// such as one in the tray or menu bar, quits with [`AppControl::quit`] instead.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use std::sync::mpsc::{Receiver, channel};
    ///
    /// use cpui::{App, AppControl, Options, Ui, Window};
    ///
    /// #[derive(Default)]
    /// struct Tray {
    ///     clicks: Option<Receiver<()>>,
    /// }
    ///
    /// impl App for Tray {
    ///     fn ui(&mut self, ui: &mut Ui<'_>) {
    ///         ui.text("Messages received today");
    ///     }
    ///
    ///     fn update(&mut self, app: &mut AppControl<'_>) {
    ///         let clicks = self.clicks.get_or_insert_with(|| {
    ///             let (sender, clicks) = channel();
    ///             let waker = app.waker();
    ///             // Hand both to whatever reports the clicks, such as a tray icon.
    ///             std::thread::spawn(move || {
    ///                 let _ = sender.send(());
    ///                 waker.wake();
    ///             });
    ///             clicks
    ///         });
    ///         if clicks.try_iter().count() > 0 {
    ///             app.open_window(Window::named("history"), Options::new("History"));
    ///         }
    ///         // Without a quit here, closing the last window keeps the app running.
    ///     }
    /// }
    ///
    /// fn main() -> Result<(), cpui::Error> {
    ///     cpui::run_in_background(Options::new("Tray"), Tray::default())
    /// }
    /// ```
    fn update(&mut self, app: &mut AppControl<'_>) {
        if app.windows().is_empty() {
            app.quit();
        }
    }
}

/// Opens and closes windows and quits from [`App::update`], where no window is being built.
///
/// # Examples
///
/// ```
/// use cpui::{Options, Window};
///
/// # cpui::doctest::update(|app| {
/// let reminder = Window::named("reminder");
/// if !app.windows().contains(&reminder) {
///     app.open_window(reminder, Options::new("Reminder").size(240, 120));
/// }
/// # });
/// ```
pub struct AppControl<'a> {
    windows: &'a [Window],
    /// The open windows that are hidden.
    hidden: &'a [Window],
    /// The open windows that support hiding in place (`hide_window`).
    hideable: &'a [Window],
    /// Asked of the system only when the app asks.
    minimized: &'a (dyn Fn(Window) -> bool + Sync),
    waker: &'a Waker,
    reopened: bool,
    requests: &'a mut Requests,
}

// It crosses threads, as in a scope an update spawns.
const _: fn() = || {
    fn shared<T: Send + Sync>() {}
    shared::<AppControl<'_>>();
};

/// What [`App::update`] or a frame asked for, carried out after it returns.
#[derive(Default)]
pub(crate) struct Requests {
    pub(crate) open: Vec<(Window, Options)>,
    pub(crate) close: Vec<Window>,
    /// Windows to close if the app agrees.
    pub(crate) request_close: Vec<Window>,
    /// Windows to bring forward, each with the token that lets a compositor allow it.
    pub(crate) focus: Vec<(Window, Option<String>)>,
    pub(crate) minimize: Vec<Window>,
    /// Windows to hide or, with `true`, show.
    pub(crate) show: Vec<(Window, bool)>,
    pub(crate) quit: bool,
    /// `App::update` drained a wake with no visual changes and asks to skip `redraw_all()`.
    pub(crate) skip_wake_redraw: bool,
}

impl<'a> AppControl<'a> {
    pub(crate) fn new(
        windows: &'a [Window],
        hidden: &'a [Window],
        hideable: &'a [Window],
        minimized: &'a (dyn Fn(Window) -> bool + Sync),
        waker: &'a Waker,
        reopened: bool,
        requests: &'a mut Requests,
    ) -> AppControl<'a> {
        AppControl {
            windows,
            hidden,
            hideable,
            minimized,
            waker,
            reopened,
            requests,
        }
    }

    /// Returns the open windows.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Window;
    /// # cpui::doctest::update(|app| {
    /// // Quit once the main window closes, even with other windows open.
    /// if !app.windows().contains(&Window::MAIN) {
    ///     app.quit();
    /// }
    /// # });
    /// ```
    pub fn windows(&self) -> &[Window] {
        self.windows
    }

    /// Returns whether `window` is open and shown: not hidden with [`Self::hide_window`], nor
    /// over a window that is. A minimized window counts as shown.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Window;
    /// # cpui::doctest::update(|app| {
    /// // The tray icon was clicked.
    /// match app.is_window_visible(Window::MAIN) {
    ///     true => app.hide_window(Window::MAIN),
    ///     false => app.focus_window(Window::MAIN),
    /// }
    /// # });
    /// ```
    pub fn is_window_visible(&self, window: Window) -> bool {
        self.windows.contains(&window) && !self.hidden.contains(&window)
    }

    /// Whether `window` is minimized, as by its minimize button or [`minimize_window`]. Where the
    /// system does not say, as on Wayland, it is false.
    ///
    /// Ask here: on Windows, [`ui`](App::ui) does not run for a minimized window.
    ///
    /// [`minimize_window`]: AppControl::minimize_window
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{App, AppControl, Ui, Window};
    ///
    /// /// A hotkey that puts the window away and brings it back. The thread that hears it sets
    /// /// the flag and calls `Waker::wake`, which runs `update`.
    /// struct Notes {
    ///     hotkey_pressed: bool,
    /// }
    ///
    /// impl App for Notes {
    ///     fn ui(&mut self, ui: &mut Ui<'_>) {
    ///         ui.text("Notes");
    ///     }
    ///
    ///     fn update(&mut self, app: &mut AppControl<'_>) {
    ///         if std::mem::take(&mut self.hotkey_pressed) {
    ///             if app.is_window_minimized(Window::MAIN) {
    ///                 app.focus_window(Window::MAIN);
    ///             } else {
    ///                 app.minimize_window(Window::MAIN);
    ///             }
    ///         }
    ///         if app.windows().is_empty() {
    ///             app.quit();
    ///         }
    ///     }
    /// }
    /// ```
    pub fn is_window_minimized(&self, window: Window) -> bool {
        (self.minimized)(window)
    }

    /// Returns whether the user opened the app again while it runs, by clicking its Dock icon on
    /// macOS; an app without a window usually opens one then. Always false elsewhere.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Options, Window};
    /// # cpui::doctest::update(|app| {
    /// if app.reopened() && app.windows().is_empty() {
    ///     app.open_window(Window::MAIN, Options::new("Notes"));
    /// }
    /// # });
    /// ```
    pub fn reopened(&self) -> bool {
        self.reopened
    }

    /// Opens `window` after `update` returns, or raises it if open, showing it if hidden, as
    /// [`Ui::open_window`] does.
    /// The main window can open again as [`Window::MAIN`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{Options, Window};
    /// # cpui::doctest::update(|app| {
    /// app.open_window(Window::named("history"), Options::new("History").size(360, 480));
    /// # });
    /// ```
    pub fn open_window(&mut self, window: Window, options: Options) {
        self.requests.open.push((window, options));
    }

    /// Closes `window` after `update` returns, without asking [`App::close_requested`]. A
    /// window that is not open is ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Window;
    /// # cpui::doctest::update(|app| {
    /// app.close_window(Window::named("toast"));
    /// # });
    /// ```
    pub fn close_window(&mut self, window: Window) {
        self.requests.close.push(window);
    }

    /// Closes `window` after `update` returns if the app agrees, as
    /// [`Ui::request_close`](crate::Ui::request_close) does for the current window. A window that
    /// is not open is ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Window;
    /// # cpui::doctest::update(|app| {
    /// // Picked "Close window" in the tray menu.
    /// app.request_close(Window::MAIN);
    /// # });
    /// ```
    pub fn request_close(&mut self, window: Window) {
        self.requests.request_close.push(window);
    }

    /// Whether `window` can be hidden in place with [`Self::hide_window`] once shown.
    ///
    /// Returns `true` on X11, Windows, and macOS, and `false` on Wayland once shown (where hiding
    /// to a tray closes the window and reopens it later with [`Self::open_window`]).
    pub fn can_hide_window(&self, window: Window) -> bool {
        self.hideable.contains(&window)
    }

    /// Shows or hides `window` after `update` returns.
    pub fn set_window_visible(&mut self, window: Window, visible: bool) {
        if visible {
            self.show_window(window);
        } else {
            self.hide_window(window);
        }
    }

    /// Hides `window` after `update` returns without closing it, as
    /// [`Ui::hide_window`](crate::Ui::hide_window) does for the current window. A window that is
    /// not open is ignored, as are Wayland once the window has shown, the web and mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Window;
    /// # cpui::doctest::update(|app| {
    /// app.hide_window(Window::named("palette"));
    /// # });
    /// ```
    pub fn hide_window(&mut self, window: Window) {
        self.requests.show.push((window, false));
    }

    /// Shows `window` after `update` returns, hidden with [`Self::hide_window`] or opened with
    /// [`Options::visible`] off, with the windows over it that hid with it. It takes the keyboard
    /// as when it opened, as set with [`Options::focused`]; [`Self::focus_window`] shows it and
    /// gives it the keyboard. A window over a hidden window shows once that one does, and a
    /// window that is not open is ignored, as are the web and mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Window;
    /// # cpui::doctest::update(|app| {
    /// // On macOS, the user clicked the Dock icon.
    /// if app.reopened() {
    ///     app.show_window(Window::MAIN);
    /// }
    /// # });
    /// ```
    pub fn show_window(&mut self, window: Window) {
        self.requests.show.push((window, true));
    }

    /// Brings `window` to the front with the keyboard after `update` returns, showing it if hidden
    /// and restoring it if minimized, as [`Ui::focus_window`](crate::Ui::focus_window) does for the current window. A
    /// window that is not open is ignored. On Wayland it asks for attention instead, unless
    /// [`Self::focus_window_with_token`] gives the compositor the user's own action to go by, and
    /// on the web and mobile it is ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Window;
    /// # cpui::doctest::update(|app| {
    /// let settings = Window::named("settings");
    /// if app.windows().contains(&settings) {
    ///     app.focus_window(settings);
    /// }
    /// # });
    /// ```
    pub fn focus_window(&mut self, window: Window) {
        self.requests.focus.push((window, None));
    }

    /// As [`Self::focus_window`], with the activation `token` that the desktop gave the user's
    /// action, such as the launch of the program that was handed over to this one. A Wayland
    /// compositor takes it for that action and raises the window, where without it the window
    /// only asks for attention. `None` is as `focus_window`, and so is a token the compositor
    /// does not accept, as one that was used already or is old. The token is ignored elsewhere.
    ///
    /// `cpui_desktop::Activation::activation_token` is the one of a launch that was turned away
    /// by the running instance.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Window;
    /// # cpui::doctest::update(|app| {
    /// // A second launch started by the user, with the token its desktop gave it.
    /// let token = std::env::var("XDG_ACTIVATION_TOKEN").ok();
    /// app.focus_window_with_token(Window::MAIN, token.as_deref());
    /// # });
    /// ```
    pub fn focus_window_with_token(&mut self, window: Window, token: Option<&str>) {
        self.requests.focus.push((window, token.map(str::to_owned)));
    }

    /// Minimizes `window`; [`focus_window`](AppControl::focus_window) brings it back. A hidden
    /// window, or one not yet on screen, is left as it is, and a window that stays over another
    /// minimizes only with it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::{App, AppControl, Ui, Window};
    /// # struct Notes;
    /// # impl App for Notes {
    /// #     fn ui(&mut self, _: &mut Ui<'_>) {}
    /// fn update(&mut self, app: &mut AppControl<'_>) {
    ///     app.minimize_window(Window::MAIN);
    /// }
    /// # }
    /// ```
    pub fn minimize_window(&mut self, window: Window) {
        self.requests.minimize.push(window);
    }

    /// Closes all windows and returns from [`run`] or [`run_in_background`] after `update`
    /// returns.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::update(|app| {
    /// app.quit();
    /// # });
    /// ```
    pub fn quit(&mut self) {
        self.requests.quit = true;
    }

    /// Tells the event loop that this [`App::update`] pass drained background work with no visual
    /// change, so open windows do not need a redraw for this wake.
    ///
    /// If an earlier wake or window action already requires a redraw that has not yet been
    /// rendered, that pending redraw is preserved until a frame is drawn.
    pub fn request_skip_wake_redraw(&mut self) {
        self.requests.skip_wake_redraw = true;
    }

    /// Returns a waker that runs `update` and then draws the open windows, from any thread.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::update(|app| {
    /// let waker = app.waker();
    /// std::thread::spawn(move || {
    ///     // Wake the app when the server reports a change.
    ///     waker.wake();
    /// });
    /// # });
    /// ```
    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }
}

impl std::fmt::Debug for AppControl<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppControl")
            .field("windows", &self.windows)
            .finish_non_exhaustive()
    }
}

/// Wakes the app from any thread, such as when background work finishes: [`App::update`] runs,
/// then the open windows draw. See [`Ui::waker`] and [`AppControl::waker`].
///
/// # Examples
///
/// ```
/// use std::sync::Arc;
/// use std::sync::atomic::{AtomicBool, Ordering};
///
/// use cpui::Waker;
///
/// let woken = Arc::new(AtomicBool::new(false));
/// let flag = woken.clone();
/// let waker = Waker::new(move || flag.store(true, Ordering::Relaxed));
/// std::thread::spawn(move || waker.wake()).join().unwrap();
/// assert!(woken.load(Ordering::Relaxed));
/// ```
#[derive(Clone)]
pub struct Waker(Arc<dyn Fn() + Send + Sync>);

impl Waker {
    /// Creates a waker that calls `wake`.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Waker;
    ///
    /// let waker = Waker::new(|| println!("redraw requested"));
    /// waker.wake();
    /// ```
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Waker {
        Waker(Arc::new(wake))
    }

    /// Wakes the app.
    ///
    /// # Examples
    ///
    /// ```
    /// # cpui::doctest::show(move |ui| {
    /// if ui.button("Start").clicked() {
    ///     let waker = ui.waker();
    ///     std::thread::spawn(move || {
    ///         // Request a redraw once the computation is done.
    ///         waker.wake();
    ///     });
    /// }
    /// # });
    /// ```
    pub fn wake(&self) {
        (self.0)();
    }
}

impl std::fmt::Debug for Waker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Waker")
    }
}

/// Light, dark or system appearance.
///
/// # Examples
///
/// ```
/// use cpui::{Appearance, Options};
///
/// let options = Options::new("Reader").appearance(Appearance::Light);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Appearance {
    /// System.
    #[default]
    System,
    /// Light.
    Light,
    /// Dark.
    Dark,
}

/// The text size: the system's, or a fixed scale.
///
/// The system's is Windows' text size, GNOME's text scaling factor on Wayland, Android's font size
/// and the text size of iOS. Elsewhere it is 1: macOS has no such setting, and on X11 and the web
/// it is part of the display scale. A window scales its themes' text by it with
/// [`Theme::with_text_scale`], so built-in widgets follow it.
///
/// # Examples
///
/// ```
/// use cpui::{Options, TextScale};
///
/// // Text at the platform's sizes, whatever the system's setting.
/// let options = Options::new("Kiosk").text_scale(TextScale::Fixed(1.0));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum TextScale {
    /// The system's.
    #[default]
    System,
    /// A scale from 0.5 to 3; 1 gives the platform's sizes.
    Fixed(f32),
}

/// Window options. Fields may be added: use the methods or `..Options::default()`.
///
/// # Examples
///
/// ```
/// use cpui::{Appearance, Color, FontSpec, Options, Theme};
///
/// let accent = Color::hex(0x16a34a);
/// let options = Options::new("Notes")
///     .size(960, 640)
///     .min_size(480, 320)
///     .appearance(Appearance::Dark)
///     .themes(
///         Theme::light().with_accent(accent),
///         Theme::dark().with_accent(accent),
///     )
///     .font(FontSpec::Name("Menlo".into()));
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// Window title.
    pub title: String,
    /// Content size in logical pixels.
    pub size: (f32, f32),
    /// Position in logical pixels, `None` for the system default.
    pub position: Option<(f32, f32)>,
    /// Open in the middle of the screen, or of the parent. See [`Options::centered`].
    pub centered: bool,
    /// Minimum content size in logical pixels.
    pub min_size: Option<(f32, f32)>,
    /// Maximum content size in logical pixels.
    pub max_size: Option<(f32, f32)>,
    /// User resizable.
    pub resizable: bool,
    /// Start in full screen.
    pub fullscreen: bool,
    /// Open maximized. See [`Options::maximized`].
    pub maximized: bool,
    /// Keep above other windows. See [`Options::always_on_top`].
    pub always_on_top: bool,
    /// The system's title bar and border. See [`Options::decorations`].
    pub decorations: bool,
    /// Show what is behind the window where nothing is drawn. See [`Options::transparent`].
    pub transparent: bool,
    /// Let the pointer through to what is behind. See [`Options::click_through`].
    pub click_through: bool,
    /// Take the keyboard focus when opening. See [`Options::focused`].
    pub focused: bool,
    /// Show the window when it opens. See [`Options::visible`].
    pub visible: bool,
    /// Leave the window out of the taskbar. See [`Options::skip_taskbar`].
    pub skip_taskbar: bool,
    /// The window it stays over and closes with. See [`Options::parent`].
    pub parent: Option<Window>,
    /// Extend the content into the title bar. See [`Options::integrated_title_bar`].
    pub integrated_title_bar: bool,
    /// Title bar and taskbar icon (Windows, Linux). macOS uses the app bundle's.
    pub icon: Option<Bitmap>,
    /// The application's identity to the desktop, shared by all windows. See [`Options::app_id`].
    pub app_id: Option<String>,
    /// Appearance.
    pub appearance: Appearance,
    /// Text size. See [`TextScale`].
    pub text_scale: TextScale,
    /// Light and dark themes.
    pub themes: (Theme, Theme),
    /// The fonts and their weights; what is left empty uses the platform's.
    pub fonts: FontSet,
    /// Key bindings, shared by all windows. Only the main window's are used.
    pub keymap: Keymap,
    /// Built-in text, such as alert dialog buttons.
    pub locale: Locale,
    /// Interface zoom factor (1.0 for none), shared by all windows. See [`Options::zoom`].
    pub zoom: f32,
    /// `id` of the page's `<canvas>` to draw into (web only). See [`Options::canvas`].
    #[cfg(target_arch = "wasm32")]
    pub canvas: Option<String>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            title: "CPUI".into(),
            size: (800.0, 600.0),
            position: None,
            centered: false,
            min_size: None,
            max_size: None,
            resizable: true,
            fullscreen: false,
            maximized: false,
            always_on_top: false,
            decorations: true,
            transparent: false,
            click_through: false,
            focused: true,
            visible: true,
            skip_taskbar: false,
            parent: None,
            integrated_title_bar: false,
            icon: None,
            app_id: None,
            appearance: Appearance::System,
            text_scale: TextScale::System,
            themes: (Theme::light(), Theme::dark()),
            fonts: FontSet::default(),
            keymap: Keymap::new(),
            locale: Locale::en(),
            zoom: 1.0,
            #[cfg(target_arch = "wasm32")]
            canvas: None,
        }
    }
}

impl Options {
    /// Creates default options with `title`.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Notes");
    /// assert_eq!(options.title, "Notes");
    /// ```
    pub fn new(title: impl Into<String>) -> Options {
        Options {
            title: title.into(),
            ..Options::default()
        }
    }

    /// Draws into the page's `<canvas>` with this `id` (web only).
    ///
    /// The page sizes the canvas with CSS and the window follows it. Without this, the window
    /// uses `<canvas id="cpui">`; if the canvas is missing, one of the size in [`Options::size`]
    /// is appended to the page. Give each window of [`Ui::open_window`] its own canvas. A canvas
    /// named here gets the keyboard focus when clicked, not when its window opens.
    ///
    /// # Examples
    ///
    /// ```ignore
    /// use cpui::Options;
    ///
    /// // <canvas id="preview" style="width: 100%; height: 320px"></canvas>
    /// let options = Options::new("Preview").canvas("preview");
    /// ```
    #[cfg(target_arch = "wasm32")]
    #[must_use]
    pub fn canvas(mut self, id: impl Into<String>) -> Options {
        self.canvas = Some(id.into());
        self
    }

    /// Sets the content size in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Notes").size(960, 640);
    /// assert_eq!(options.size, (960.0, 640.0));
    /// ```
    #[must_use]
    pub fn size(mut self, width: impl Length, height: impl Length) -> Options {
        self.size = (width.px(), height.px());
        self
    }

    /// Sets the window position in logical pixels: where its top left corner is on the screen,
    /// with the title bar. It replaces [`Options::centered`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Notes").position(120, 80);
    /// assert_eq!(options.position, Some((120.0, 80.0)));
    /// ```
    #[must_use]
    pub fn position(mut self, x: impl Length, y: impl Length) -> Options {
        self.position = Some((x.px(), y.px()));
        self.centered = false;
        self
    }

    /// Opens the window in the middle of the main screen's work area, the part that the taskbar,
    /// the Dock and the menu bar leave, with its title bar and border; a window opened over a
    /// [`parent`](Options::parent) opens in the middle of that instead. A window too large for
    /// the work area keeps its top left corner in it. It replaces [`Options::position`].
    ///
    /// Ignored on Wayland, where the compositor places windows, on mobile and on the web.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Notes").size(860, 580).centered();
    /// assert!(options.centered);
    /// ```
    #[must_use]
    pub fn centered(mut self) -> Options {
        self.centered = true;
        self.position = None;
        self
    }

    /// Sets the minimum content size in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Notes").min_size(480, 320);
    /// assert_eq!(options.min_size, Some((480.0, 320.0)));
    /// ```
    #[must_use]
    pub fn min_size(mut self, width: impl Length, height: impl Length) -> Options {
        self.min_size = Some((width.px(), height.px()));
        self
    }

    /// Sets the maximum content size in logical pixels.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Palette").min_size(240, 160).max_size(480, 640);
    /// assert_eq!(options.max_size, Some((480.0, 640.0)));
    /// ```
    #[must_use]
    pub fn max_size(mut self, width: impl Length, height: impl Length) -> Options {
        self.max_size = Some((width.px(), height.px()));
        self
    }

    /// Sets whether the user can resize.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("About").size(360, 240).resizable(false);
    /// assert!(!options.resizable);
    /// ```
    #[must_use]
    pub fn resizable(mut self, resizable: bool) -> Options {
        self.resizable = resizable;
        self
    }

    /// Sets whether to start in full screen.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Presentation").fullscreen(true);
    /// assert!(options.fullscreen);
    /// ```
    #[must_use]
    pub fn fullscreen(mut self, fullscreen: bool) -> Options {
        self.fullscreen = fullscreen;
        self
    }

    /// Sets whether to open the window maximized, or on macOS zoomed, with [`size`](Self::size)
    /// and [`position`](Self::position) as the place it returns to when restored. Keep
    /// [`Ui::window_maximized`](crate::Ui::window_maximized) with the window's position and size
    /// to open it as it was left.
    ///
    /// Full screen takes precedence over it, and it leaves [`centered`](Self::centered) nothing
    /// to do: a window restored is where the system places it, unless it has a position.
    /// Ignored on the web and mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Editor").size(960, 640).maximized(true);
    /// assert!(options.maximized);
    /// ```
    #[must_use]
    pub fn maximized(mut self, maximized: bool) -> Options {
        self.maximized = maximized;
        self
    }

    /// Whether the window opens maximized: not in full screen, nor where the system has no such
    /// state.
    pub(crate) fn fills_screen(&self) -> bool {
        self.maximized
            && !self.fullscreen
            && !crate::platform::MOBILE
            && cfg!(not(target_arch = "wasm32"))
    }

    /// Sets whether to keep the window above other windows. Change it later with
    /// [`Ui::set_always_on_top`](crate::Ui::set_always_on_top).
    ///
    /// Ignored on Wayland, the web and mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Timer").size(240, 120).always_on_top(true);
    /// assert!(options.always_on_top);
    /// ```
    #[must_use]
    pub fn always_on_top(mut self, always_on_top: bool) -> Options {
        self.always_on_top = always_on_top;
        self
    }

    /// Sets whether the window opens with the system's title bar and border.
    ///
    /// Change this later with [`Ui::set_decorations`](crate::Ui::set_decorations).
    ///
    /// Without them, let a part of the interface move the window with
    /// [`Container::drag_window`](crate::Container::drag_window), and draw the window's buttons
    /// with [`Ui::minimize_window`](crate::Ui::minimize_window),
    /// [`Ui::set_window_maximized`](crate::Ui::set_window_maximized) and
    /// [`Ui::close_window`](crate::Ui::close_window). A [resizable](Self::resizable) window is
    /// still resized by its edges, and [`Options::integrated_title_bar`] has nothing to extend
    /// into. Ignored on the web and mobile.
    ///
    /// On Windows, a resizable window has the system's shadow, and on Windows 11 its rounded
    /// corners, and is resized from just outside its sides and bottom, so content there takes
    /// presses. A [transparent](Self::transparent) one has neither and is resized from inside
    /// its edges.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Timer").size(240, 120).decorations(false);
    /// assert!(!options.decorations);
    /// ```
    #[must_use]
    pub fn decorations(mut self, decorations: bool) -> Options {
        self.decorations = decorations;
        self
    }

    /// Sets whether the window shows what is behind it wherever the interface draws nothing or
    /// draws with alpha: it then has no background of its own, so give the parts that need one a
    /// background, such as [`Container::bg_surface`](crate::Container::bg_surface).
    ///
    /// A frame is drawn once, into a canvas that keeps alpha, and only where it changes, so it
    /// costs about as much as an opaque one; a frame without a change is not drawn. On Windows
    /// the window has no [decorations](Self::decorations), and the pointer goes through fully
    /// transparent pixels to what is behind. X11 needs a compositing manager. Without one, and
    /// on the web and mobile, the window stays opaque, with the theme's background.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let overlay = Options::new("Overlay").size(320, 120).decorations(false).transparent(true);
    /// assert!(overlay.transparent);
    /// ```
    #[must_use]
    pub fn transparent(mut self, transparent: bool) -> Options {
        self.transparent = transparent;
        self
    }

    /// Sets whether the pointer goes through the window to what is behind it, as for an overlay
    /// that only shows something. Change it later with
    /// [`Ui::set_click_through`](crate::Ui::set_click_through).
    ///
    /// Ignored on the web and mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Overlay").always_on_top(true).click_through(true);
    /// assert!(options.click_through);
    /// ```
    #[must_use]
    pub fn click_through(mut self, click_through: bool) -> Options {
        self.click_through = click_through;
        self
    }

    /// Sets whether the window takes the keyboard focus when it opens. One that does not, such
    /// as a notification, leaves the focus where the user is working, also when it is opened
    /// again while open.
    ///
    /// Only Windows and macOS can open a window without focusing it.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Reminder").size(320, 96).focused(false);
    /// assert!(!options.focused);
    /// ```
    #[must_use]
    pub fn focused(mut self, focused: bool) -> Options {
        self.focused = focused;
        self
    }

    /// Sets whether the window shows when it opens. One that does not opens hidden, as
    /// [`Ui::hide_window`](crate::Ui::hide_window) leaves it, until
    /// [`AppControl::show_window`] or [`AppControl::focus_window`] shows it: for an app that
    /// starts in the tray, or a window kept ready to show at once. It draws nothing until then.
    ///
    /// Ignored on the web and mobile.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Clipboard history").visible(false);
    /// assert!(!options.visible);
    /// ```
    #[must_use]
    pub fn visible(mut self, visible: bool) -> Options {
        self.visible = visible;
        self
    }

    /// Sets whether the window is left out of the taskbar, as suits an overlay or a notification
    /// that belongs to another window (Windows). Ignored elsewhere.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Overlay").skip_taskbar(true);
    /// assert!(options.skip_taskbar);
    /// ```
    #[must_use]
    pub fn skip_taskbar(mut self, skip_taskbar: bool) -> Options {
        self.skip_taskbar = skip_taskbar;
        self
    }

    /// Opens the window over `parent`, an open window: it stays above it, minimizes with it rather
    /// than on its own, and closes before it. When the user closes `parent`, [`App::close_requested`]
    /// is asked for this window first, and either both close or neither does. Use it for a
    /// window that belongs to another, such as its settings or a tool palette; to keep the user
    /// in one window until they answer, use a [dialog](crate::Ui::dialog) in it instead.
    ///
    /// On macOS it moves with `parent`, as the system's child windows do, and on Windows it has no
    /// taskbar button of its own. Ignored on mobile and the web, and when `parent` is not open or
    /// is the window itself.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Options, Window};
    ///
    /// let options = Options::new("Find").size(320, 120).parent(Window::MAIN);
    /// assert_eq!(options.parent, Some(Window::MAIN));
    /// ```
    #[must_use]
    pub fn parent(mut self, parent: Window) -> Options {
        self.parent = Some(parent);
        self
    }

    /// Extends the content into the title bar (macOS): the title bar turns transparent and shows
    /// only the window buttons, over the top of the content. Keep controls clear of the buttons
    /// with [`Ui::title_bar_insets`](crate::Ui::title_bar_insets), and let a bar of your own move
    /// the window with [`Container::drag_window`](crate::Container::drag_window). Other platforms
    /// keep the system title bar, with zero insets.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Notes").size(960, 640).integrated_title_bar(true);
    /// assert!(options.integrated_title_bar);
    /// ```
    #[must_use]
    pub fn integrated_title_bar(mut self, integrated: bool) -> Options {
        self.integrated_title_bar = integrated;
        self
    }

    /// Identifies the application to the desktop, which then shows its icon and name, groups its
    /// windows and keeps it pinned. It applies to every window: only the options the application
    /// starts with set it.
    ///
    /// On Linux it is the Wayland `app_id` and the X11 `WM_CLASS`, which the desktop matches with
    /// the name of the application's `.desktop` file without the extension, such as
    /// `com.example.Notes`. Without it, they are the executable's name, as packages usually name
    /// that file. On Windows it is the `AppUserModelID`, by which the taskbar and notifications
    /// know the application: at most 128 characters and no spaces; without it, Windows knows the
    /// application by its executable. macOS, iOS and Android know it by its bundle or package.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Notes").app_id("com.example.Notes");
    /// assert_eq!(options.app_id.as_deref(), Some("com.example.Notes"));
    /// ```
    #[must_use]
    pub fn app_id(mut self, id: impl Into<String>) -> Options {
        self.app_id = Some(id.into());
        self
    }

    /// Sets the window icon. See [`Options::icon`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Bitmap, Options};
    ///
    /// let blue = [37_u8, 99, 235, 255].repeat(16 * 16);
    /// let icon = Bitmap::from_rgba(16, 16, blue).unwrap();
    /// let options = Options::new("Notes").icon(icon);
    /// assert!(options.icon.is_some());
    /// ```
    #[must_use]
    pub fn icon(mut self, icon: Bitmap) -> Options {
        self.icon = Some(icon);
        self
    }

    /// Sets the appearance.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Appearance, Options};
    ///
    /// let options = Options::new("Reader").appearance(Appearance::Dark);
    /// assert_eq!(options.appearance, Appearance::Dark);
    /// ```
    #[must_use]
    pub fn appearance(mut self, appearance: Appearance) -> Options {
        self.appearance = appearance;
        self
    }

    /// Sets the text size: the system's, as by default, or a fixed scale.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Options, TextScale};
    ///
    /// let options = Options::new("Kiosk").text_scale(TextScale::Fixed(1.0));
    /// assert_eq!(options.text_scale, TextScale::Fixed(1.0));
    /// ```
    #[must_use]
    pub fn text_scale(mut self, scale: TextScale) -> Options {
        self.text_scale = scale;
        self
    }

    /// Sets one theme for both light and dark appearance.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Color, Options, Theme};
    ///
    /// let brand = Theme::light().with_accent(Color::hex(0x16a34a));
    /// let options = Options::new("Notes").theme(brand);
    /// assert_eq!(options.themes, (brand, brand));
    /// ```
    #[must_use]
    pub fn theme(self, theme: Theme) -> Options {
        self.themes(theme, theme)
    }

    /// Sets the light and dark themes.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Color, Options, Theme};
    ///
    /// let accent = Color::hex(0x16a34a);
    /// let light = Theme::light().with_accent(accent);
    /// let dark = Theme::dark().with_accent(accent);
    /// let options = Options::new("Notes").themes(light, dark);
    /// assert!(options.themes.1.is_dark());
    /// ```
    #[must_use]
    pub fn themes(mut self, light: Theme, dark: Theme) -> Options {
        self.themes = (light, dark);
        self
    }

    /// Sets the [`Keymap`]. Only the main window's is used.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Keymap, Options};
    ///
    /// cpui::actions! {
    ///     enum Command {
    ///         Save = "save",
    ///     }
    /// }
    ///
    /// let options = Options::new("Notes").keymap(Keymap::new().bind("mod-s", Command::Save));
    /// assert_eq!(options.keymap.keys(Command::Save).count(), 1);
    /// ```
    #[must_use]
    pub fn keymap(mut self, keymap: Keymap) -> Options {
        self.keymap = keymap;
        self
    }

    /// Sets the built-in [`Locale`] text.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Locale, Options};
    ///
    /// let options = Options::new("笔记").locale(Locale::zh_cn());
    /// assert_eq!(options.locale.ok, "确定");
    /// ```
    #[must_use]
    pub fn locale(mut self, locale: Locale) -> Options {
        self.locale = locale;
        self
    }

    /// Sets the interface zoom factor (1.0 for none), shared by all windows: from 0.5 to 3, as the
    /// text size is, and 1 when not finite. Change it later with
    /// [`Ui::set_zoom`](crate::Ui::set_zoom).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Options;
    ///
    /// let options = Options::new("Editor").zoom(1.25);
    /// assert_eq!(options.zoom, 1.25);
    /// ```
    #[must_use]
    pub fn zoom(mut self, zoom: f32) -> Options {
        self.zoom = crate::context::zoom_within(zoom);
        self
    }

    /// Appends a fallback font.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{FontSpec, Options};
    ///
    /// let options = Options::new("Editor")
    ///     .font(FontSpec::Name("Menlo".into()))
    ///     .font(FontSpec::Path("fonts/Custom.ttf".into()));
    /// assert_eq!(options.fonts.ui.len(), 2);
    /// ```
    #[must_use]
    pub fn font(mut self, font: FontSpec) -> Options {
        self.fonts.ui.push(font);
        self
    }

    /// Appends a font for monospaced text; the first that opens is used and the rest cover the
    /// characters it lacks.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{FontSpec, Options};
    ///
    /// let options = Options::new("Editor").mono_font(FontSpec::Name("Menlo".into()));
    /// assert_eq!(options.fonts.mono.len(), 1);
    /// ```
    #[must_use]
    pub fn mono_font(mut self, font: FontSpec) -> Options {
        self.fonts.mono.push(font);
        self
    }

    /// Sets all the fonts: the interface and monospaced lists, their weights, and the stacks
    /// of the app's own kinds of text.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{FontSet, FontSpec, FontStack, FontWeight, FontWeights, Options};
    ///
    /// let mut fonts = FontSet::default();
    /// fonts.weights = FontWeights::uniform(FontWeight(450));
    /// let body = fonts.add(FontStack::proportional(vec![FontSpec::Name("Georgia".into())]));
    /// let options = Options::new("Reader").fonts(fonts);
    /// assert_eq!(options.fonts.stacks.len(), 1);
    /// # let _ = body;
    /// ```
    #[must_use]
    pub fn fonts(mut self, fonts: FontSet) -> Options {
        self.fonts = fonts;
        self
    }
}

/// Why running failed.
///
/// # Examples
///
/// ```
/// use cpui::Offscreen;
///
/// if let Err(error) = Offscreen::new(200.0, 100.0, 1.0) {
///     eprintln!("cannot create the drawing target: {error}");
/// }
/// ```
#[derive(Debug)]
pub struct Error(pub(crate) String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

/// Opens the main window and runs `app` until it quits: by default once all windows close (see
/// [`App::update`]), or with [`Ui::quit`].
///
/// # Errors
///
/// If the event loop, window or renderer cannot be created, for example without a font.
///
/// # Examples
///
/// ```no_run
/// use cpui::{App, Options, Ui};
///
/// struct Hello;
///
/// impl App for Hello {
///     fn ui(&mut self, ui: &mut Ui<'_>) {
///         ui.heading("Hello");
///     }
/// }
///
/// fn main() -> Result<(), cpui::Error> {
///     cpui::run(Options::new("Hello").size(480, 320), Hello)
/// }
/// ```
#[cfg(not(target_os = "android"))]
pub fn run(options: Options, app: impl App) -> Result<(), Error> {
    let mut builder = EventLoop::<runner::Event>::with_user_event();
    crate::platform::prepare_event_loop(&mut builder);
    let event_loop = builder.build().map_err(|e| Error(e.to_string()))?;
    drive(event_loop, options, app)
}

/// Runs `app` without opening a window, for an app that lives in the tray or menu bar: its
/// [`App::update`] opens windows when needed and keeps it running while none is open.
///
/// `options` gives the theme, appearance, fonts, keymap and locale that all windows share; the
/// rest applies to no window. With the default `update`, the app quits at once.
///
/// On macOS, an app bundle whose `Info.plist` sets `LSUIElement` shows no Dock icon. Not available
/// on iOS, Android and the web, where the system shows the app in a window.
///
/// # Errors
///
/// If the event loop cannot be created; a window that cannot open later is reported on standard
/// error.
///
/// # Examples
///
/// ```no_run
/// use cpui::{App, AppControl, Options, Ui, Window};
///
/// struct Reminder {
///     opened: bool,
/// }
///
/// impl App for Reminder {
///     fn ui(&mut self, ui: &mut Ui<'_>) {
///         ui.text("Time for a break");
///     }
///
///     fn update(&mut self, app: &mut AppControl<'_>) {
///         // Open the window once, then keep running after it closes.
///         if !std::mem::replace(&mut self.opened, true) {
///             app.open_window(Window::named("reminder"), Options::new("Reminder"));
///         }
///     }
/// }
///
/// fn main() -> Result<(), cpui::Error> {
///     cpui::run_in_background(Options::new("Reminder"), Reminder { opened: false })
/// }
/// ```
#[cfg(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32")))]
pub fn run_in_background(options: Options, app: impl App) -> Result<(), Error> {
    let mut builder = EventLoop::<runner::Event>::with_user_event();
    crate::platform::prepare_event_loop(&mut builder);
    let event_loop = builder.build().map_err(|e| Error(e.to_string()))?;
    let runner = Runner::new(options, app, event_loop.create_proxy(), false);
    run_loop(event_loop, runner)
}

/// The Android application handle.
#[cfg(target_os = "android")]
pub use winit::platform::android::activity::AndroidApp;

/// Runs `app` on Android until the activity ends.
///
/// `android` comes from `android_main`. Suspending releases the window but keeps interface state.
///
/// # Errors
///
/// If the event loop, window or renderer cannot be created, for example without a font.
///
/// # Examples
///
/// ```no_run
/// use cpui::{AndroidApp, App, Options, Ui};
///
/// struct Hello;
///
/// impl App for Hello {
///     fn ui(&mut self, ui: &mut Ui<'_>) {
///         ui.heading("Hello");
///     }
/// }
///
/// #[unsafe(no_mangle)]
/// fn android_main(android: AndroidApp) {
///     cpui::run(android, Options::new("Hello"), Hello).unwrap();
/// }
/// ```
#[cfg(target_os = "android")]
pub fn run(android: AndroidApp, options: Options, app: impl App) -> Result<(), Error> {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    crate::platform::android::set_app(&android);
    let event_loop = EventLoop::<runner::Event>::with_user_event()
        .with_android_app(android)
        .build()
        .map_err(|e| Error(e.to_string()))?;
    drive(event_loop, options, app)
}

#[cfg(not(target_arch = "wasm32"))]
fn drive(
    event_loop: EventLoop<runner::Event>,
    options: Options,
    app: impl App,
) -> Result<(), Error> {
    let runner = Runner::new(options, app, event_loop.create_proxy(), true);
    run_loop(event_loop, runner)
}

#[cfg(not(target_arch = "wasm32"))]
fn run_loop<A: App>(
    event_loop: EventLoop<runner::Event>,
    mut runner: Runner<A>,
) -> Result<(), Error> {
    event_loop.run_app(&mut runner).map_err(|e| Error(e.to_string()))?;
    runner.error.take().map_or(Ok(()), Err)
}

/// The browser owns the event loop, so this returns once the app is scheduled.
#[cfg(target_arch = "wasm32")]
fn drive(
    event_loop: EventLoop<runner::Event>,
    options: Options,
    app: impl App,
) -> Result<(), Error> {
    use winit::platform::web::EventLoopExtWebSys;
    crate::platform::web::log_panics();
    let runner = Runner::new(options, app, event_loop.create_proxy(), true);
    event_loop.spawn_app(runner);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Plain;

    impl App for Plain {
        fn ui(&mut self, _: &mut Ui<'_>) {}
    }

    #[test]
    fn by_default_an_app_quits_once_no_window_is_open() {
        let waker = Waker::new(|| {});
        let quits = |windows: &[Window]| {
            let mut requests = Requests::default();
            Plain.update(&mut AppControl::new(
                windows,
                &[],
                windows,
                &|_| false,
                &waker,
                false,
                &mut requests,
            ));
            requests.quit
        };
        assert!(!quits(&[Window::MAIN]));
        assert!(quits(&[]));
    }

    #[test]
    fn a_window_closes_after_the_windows_over_it() {
        let (settings, find, palette) = (
            Window::named("settings"),
            Window::named("find"),
            Window::named("palette"),
        );
        // Find is over settings, which is over the main window; the palette is on its own.
        let windows = [
            (Window::MAIN, None),
            (settings, Some(Window::MAIN)),
            (find, Some(settings)),
            (palette, None),
        ];
        assert_eq!(
            runner::closing(&windows, Window::MAIN),
            [find, settings, Window::MAIN]
        );
        assert_eq!(runner::closing(&windows, palette), [palette]);
    }

    #[test]
    fn a_window_over_a_hidden_one_hides_with_it() {
        let (settings, find) = (Window::named("settings"), Window::named("find"));
        let windows = |main_hidden, find_hidden| {
            runner::visible(&[
                (Window::MAIN, None, main_hidden),
                (settings, Some(Window::MAIN), false),
                (find, Some(settings), find_hidden),
            ])
        };
        assert_eq!(windows(false, false), [true, true, true]);
        assert_eq!(windows(true, false), [false, false, false]);
        assert_eq!(
            windows(false, true),
            [true, true, false],
            "hidden on its own"
        );
    }
}
