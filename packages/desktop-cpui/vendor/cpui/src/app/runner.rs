//! Windows and the event loop: turns system events into [`Input`](crate::Input) and draws on
//! demand. Each window has its own interface state; the app and glyph cache are shared.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cpui_render::{FontSet, Renderer};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::window::{Fullscreen, WindowId};

use super::view::{Shared, Style, Surface, View};
use super::{App, AppControl, Error, Options, Requests, Waker};
use crate::action::Keymap;
use crate::id::Id;
use crate::input::CursorIcon;
use crate::platform::{self, Instant, MOBILE, Native};
use crate::window::Window;

#[derive(Debug)]
pub(super) enum Event {
    Access(accesskit_winit::Event),
    Wake,
    /// The desktop's appearance or text settings changed (from the desktop portal or XSETTINGS on
    /// Linux and other Unix desktops, and the registry on Windows).
    Settings,
    /// A file dialog closed: window, the request that opened it, and the selected paths.
    FileDialog(Window, Arc<Id>, Option<Vec<PathBuf>>),
    /// A drag out of a window ended.
    DragOut(Window, crate::DragEnd),
    /// The user quit the application (macOS).
    Quit,
    /// The user opened the application again while it runs (macOS).
    Reopen,
    /// Screens were connected, removed or rearranged, or their work areas changed.
    Screens,
    /// Android's UI thread handed over input, such as a press of back: draw the windows.
    #[cfg(target_os = "android")]
    Redraw,
}

impl From<accesskit_winit::Event> for Event {
    fn from(event: accesskit_winit::Event) -> Event {
        Event::Access(event)
    }
}

/// Tracks whether any `Event::Wake` since the last rendered frame requires redrawing windows.
///
/// Sticky-true: once any wake does not request skipping redraw, subsequent non-visual wakes never
/// cancel the pending redraw until a frame is actually rendered.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WakeRedrawState {
    pending_wake_redraw: bool,
}

impl WakeRedrawState {
    /// Records the outcome of an `Event::Wake` update pass and returns whether `redraw_all()`
    /// must be called.
    pub fn on_wake(&mut self, skip_requested: bool) -> bool {
        if !skip_requested {
            self.pending_wake_redraw = true;
        }
        self.pending_wake_redraw
    }

    /// Clears the sticky pending flag once a frame has actually been drawn.
    pub fn on_frame_drawn(&mut self) {
        self.pending_wake_redraw = false;
    }

    /// Returns whether a wake redraw is currently pending.
    pub fn is_pending(&self) -> bool {
        self.pending_wake_redraw
    }
}

pub(super) struct Runner<A: App> {
    app: A,
    /// The main window stays first until closed.
    views: Vec<View>,
    /// A reused snapshot: building a frame can open or close windows.
    #[cfg(windows)]
    app_frames: Vec<WindowId>,
    /// The keys of `views`, for `App::update`.
    windows: Vec<Window>,
    /// The keys of the hidden ones.
    hidden: Vec<Window>,
    /// The keys of open windows that support hiding in place (`hide_window`).
    hideable: Vec<Window>,
    /// The windows `App::update` may ask the system about.
    handles: Vec<(Window, Arc<winit::window::Window>)>,
    /// Wakes the event loop, which runs `App::update` and draws the windows.
    waker: Waker,
    /// Sticky wake-redraw gate so non-visual wakes skip `redraw_all()` without dropping
    /// already-needed redraws from earlier wakes.
    wake_redraw: WakeRedrawState,
    /// `App::update` ran at startup.
    started: bool,
    shared: Shared,
    /// The main window's fonts. Later renderers share the first one's.
    fonts: FontSet,
    /// Shared by all windows; a change in one is synced to the others.
    style: Style,
    /// Synced like `style`.
    keymap: Arc<Keymap>,
    /// The application badge, shown for all windows.
    badge: Option<String>,
    /// Changes of the screens are followed.
    screens_watched: bool,
    /// Unread in a browser, where `run` returns before the loop starts.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(super) error: Option<Error>,
}

impl<A: App> Runner<A> {
    /// Windows and renderers are created once the event loop runs. Without `main`, `options`
    /// only give the settings all windows share.
    pub(super) fn new(
        mut options: Options,
        app: A,
        proxy: EventLoopProxy<Event>,
        main: bool,
    ) -> Self {
        let wake = proxy.clone();
        let waker = Waker::new(move || {
            let _ = wake.send_event(Event::Wake);
        });
        #[cfg(target_os = "android")]
        {
            let wake = proxy.clone();
            platform::android::set_wake(move || {
                let _ = wake.send_event(Event::Redraw);
            });
        }
        let shared = Shared {
            proxy,
            trace: std::env::var_os("CPUI_TRACE").is_some(),
            started: Instant::now(),
            app_id: options.app_id.take(),
        };
        // Before any window, which takes the process's identity on Windows.
        if let Some(id) = &shared.app_id {
            platform::set_app_id(id);
        }
        let style = (
            options.themes.0,
            options.themes.1,
            options.appearance,
            options.locale,
            options.text_scale,
            options.zoom,
        );
        let fonts = std::mem::take(&mut options.fonts);
        let keymap = Arc::new(std::mem::take(&mut options.keymap));
        let mut views = Vec::new();
        if main {
            let mut main = View::new(Window::MAIN, options, style, &shared);
            main.ctx.share_keymap(Arc::clone(&keymap));
            views.push(main);
        }
        Runner {
            app,
            windows: views.iter().map(|v| v.key).collect(),
            hidden: Vec::new(),
            hideable: Vec::new(),
            handles: Vec::new(),
            views,
            #[cfg(windows)]
            app_frames: Vec::new(),
            waker,
            wake_redraw: WakeRedrawState::default(),
            started: false,
            shared,
            fonts,
            style,
            keymap,
            badge: None,
            screens_watched: false,
            error: None,
        }
    }

    fn find(&self, id: WindowId) -> Option<usize> {
        (self.views.iter()).position(|v| v.window().is_some_and(|w| w.id() == id))
    }

    fn redraw_all(&self) {
        self.views.iter().for_each(View::redraw);
    }

    /// Gives the fonts, which all windows share, the desktop's text settings, and redraws every
    /// window if they changed.
    fn desktop_text_changed(&mut self) {
        let Some(surface) = self.views.iter().find_map(|v| v.surface.as_ref()) else {
            return;
        };
        let settings = platform::desktop_text(&surface.window);
        let contrast = platform::desktop_text_contrast();
        let fonts = surface.renderer.font_system();
        let changed = fonts.set_desktop_settings(settings) | fonts.set_text_contrast(contrast);
        if !changed {
            return;
        }
        for view in &mut self.views {
            if let Some(surface) = &mut view.surface {
                surface.renderer.invalidate();
            }
            view.redraw();
        }
    }

    fn sync_windows(&mut self) {
        self.windows.clear();
        self.windows.extend(self.views.iter().map(|v| v.key));
        for view in &mut self.views {
            view.ctx.set_windows(view.key, &self.windows);
        }
    }

    /// Runs `App::update`, then carries out what it asked for.
    /// Returns `true` only if `App::update` explicitly requested skipping the wake redraw and no
    /// structural window change occurred.
    fn update(&mut self, event_loop: &ActiveEventLoop, reopened: bool) -> bool {
        self.hidden.clear();
        let hidden = self.views.iter().filter(|v| !v.visible).map(|v| v.key);
        self.hidden.extend(hidden);
        self.hideable.clear();
        let hideable = self
            .views
            .iter()
            .filter(|v| !v.shown || v.window().is_some_and(|window| platform::can_hide(window)))
            .map(|v| v.key);
        self.hideable.extend(hideable);
        let mut requests = Requests::default();
        self.handles.clear();
        let handles = self.views.iter().filter_map(|v| Some((v.key, Arc::clone(v.window()?))));
        self.handles.extend(handles);
        let handles = &self.handles;
        let minimized = |key| {
            let window = handles.iter().find(|(known, _)| *known == key);
            window.and_then(|(_, window)| window.is_minimized()) == Some(true)
        };
        let mut app = AppControl::new(
            &self.windows,
            &self.hidden,
            &self.hideable,
            &minimized,
            &self.waker,
            reopened,
            &mut requests,
        );
        let open = self.views.len();
        self.app.update(&mut app);
        // Not kept past the update, where a window may close.
        self.handles.clear();
        let structural = !requests.open.is_empty()
            || !requests.close.is_empty()
            || !requests.request_close.is_empty()
            || !requests.show.is_empty()
            || !requests.focus.is_empty()
            || !requests.minimize.is_empty()
            || requests.quit;
        let skip_redraw = requests.skip_wake_redraw && !structural;
        self.apply(event_loop, requests);
        // Again after it closed windows, as after one closes from its own frame: by default this
        // is where the application quits once none is open. Only while fewer are, so it ends.
        if self.views.len() < open {
            let _ = self.update(event_loop, false);
            return false;
        }
        skip_redraw
    }

    /// Where `window` is in `views`, if open.
    fn index(&self, window: Window) -> Option<usize> {
        self.views.iter().position(|v| v.key == window)
    }

    /// Carries out what a frame or `App::update` asked for. Returns whether a window closed.
    fn apply(&mut self, event_loop: &ActiveEventLoop, requests: Requests) -> bool {
        if requests.quit {
            event_loop.exit();
            return false;
        }
        for (window, options) in requests.open {
            self.open(event_loop, window, options);
        }
        let mut closed = false;
        for window in requests.close {
            if let Some(index) = self.index(window) {
                self.remove(index);
                closed = true;
            }
        }
        for window in requests.request_close {
            if let Some(index) = self.index(window) {
                if self.close_if_agreed(index) {
                    closed = true;
                } else if let Some(index) = self.index(window)
                    && self.views[index].visible
                {
                    self.views[index].redraw();
                }
            }
        }
        if !requests.show.is_empty() {
            for (window, show) in requests.show {
                let Some(view) = self.views.iter_mut().find(|v| v.key == window) else {
                    continue;
                };
                // A window not yet shown stays hidden until it is, everywhere.
                if show || !view.shown || view.window().is_some_and(|w| platform::can_hide(w)) {
                    view.hidden = !show;
                }
            }
            self.sync_visible(event_loop);
        }
        for window in requests.minimize {
            // Minimizing a window not on screen would put it there on Windows.
            let view = (self.views.iter()).find(|v| v.key == window && v.visible && v.shown);
            if let Some(window) = view.and_then(|v| v.window()).filter(|_| !MOBILE) {
                platform::minimize(window);
            }
        }
        for (window, token) in requests.focus {
            self.focus(event_loop, window, true, token.as_deref());
        }
        closed
    }

    /// Brings an open window to the front, showing it if hidden. Without `keyboard`, one opened
    /// without taking the keyboard comes back without taking it. `token` is the user's activation
    /// token, if there is one.
    fn focus(
        &mut self,
        event_loop: &ActiveEventLoop,
        key: Window,
        keyboard: bool,
        token: Option<&str>,
    ) {
        let Some(index) = self.index(key) else {
            return;
        };
        if self.views[index].hidden {
            self.views[index].hidden = false;
            self.sync_visible(event_loop);
        }
        let Some(view) = self.views.iter_mut().find(|v| v.key == key) else {
            return;
        };
        let keyboard = keyboard || view.options.focused;
        match view.window() {
            // Shown with its next frame.
            _ if !view.shown => {
                view.focus_on_show |= keyboard && view.visible;
                if keyboard && view.visible && token.is_some() {
                    view.focus_token = token.map(str::to_owned);
                }
            }
            Some(window) if keyboard => platform::focus_window(window, token),
            Some(window) if !MOBILE => window.set_minimized(false),
            _ => {}
        }
    }

    /// Shows the windows that are no longer hidden, nor over a hidden one, and hides those that
    /// now are: the windows over another after it as they show, and before it as they hide.
    fn sync_visible(&mut self, event_loop: &ActiveEventLoop) {
        if MOBILE || cfg!(target_arch = "wasm32") {
            return;
        }
        let windows: Vec<_> = (self.parents().into_iter())
            .zip(self.views.iter().map(|v| v.hidden))
            .map(|((window, parent), hidden)| (window, parent, hidden))
            .collect();
        let visible = visible(&windows);
        for (view, &visible) in self.views.iter_mut().zip(&visible).rev() {
            if view.visible && !visible {
                view.hide();
            }
        }
        let showing: Vec<_> = (self.views.iter().zip(&visible))
            .filter(|(view, visible)| !view.visible && **visible)
            .map(|(view, _)| view.key)
            .collect();
        for key in showing {
            let Some(index) = self.index(key) else {
                continue;
            };
            self.views[index].unhide();
            self.draw_first(event_loop, index);
        }
    }

    /// Draws a window's first frame, which shows it, or asks for it where it must wait for the
    /// system.
    fn draw_first(&mut self, event_loop: &ActiveEventLoop, index: usize) {
        if platform::DRAW_ON_CREATE {
            self.frame(event_loop, index, false);
        } else {
            self.views[index].redraw();
        }
    }

    /// Creates the window and renderer of a view and draws the first frame.
    fn create(&mut self, event_loop: &ActiveEventLoop, index: usize) -> Result<(), Error> {
        let key = self.views[index].key;
        let main = key == Window::MAIN;
        let options = &self.views[index].options;
        let transparent = options.transparent && platform::shows_alpha(event_loop);
        let parent = (options.parent.filter(|&parent| parent != key))
            .and_then(|parent| self.views.iter().find(|v| v.key == parent))
            .and_then(|view| Some((view.key, Arc::clone(view.window()?))));
        let app_id = self.shared.app_id.as_deref();
        let mut attributes = self.views[index].attributes(event_loop, transparent, app_id);
        if let Some((_, parent)) = &parent {
            attributes = platform::parent_attributes(attributes, parent);
        }
        let window = event_loop.create_window(attributes);
        let window = Arc::new(window.map_err(|e| Error(e.to_string()))?);
        if let Some((_, parent)) = &parent {
            platform::set_parent(&window, parent);
        }
        // A window opened over a hidden one shows with it.
        let parent_visible = parent
            .as_ref()
            .is_none_or(|(parent, _)| self.views.iter().any(|v| v.key == *parent && v.visible));
        self.views[index].visible &= parent_visible;
        self.views[index].parent = parent.map(|(key, window)| (key, Arc::downgrade(&window)));
        if main {
            self.shared.mark("window created");
        }
        let view = &mut self.views[index];
        view.ctx.set_system_dark(platform::system_dark(&window));
        view.ctx.set_system_text_scale(platform::text_scale(&window));
        let background = view.ctx.theme().background;
        let shared = (self.views.iter()).find_map(|v| v.surface.as_ref().map(|s| &s.renderer));
        let renderer = match shared {
            Some(other) => Renderer::with_font_system(
                Arc::clone(&window),
                background,
                other.font_system().clone(),
            ),
            None => Renderer::new(Arc::clone(&window), background, &self.fonts),
        };
        let mut renderer = renderer.map_err(|e| Error(e.to_string()))?;
        renderer.set_transparent(transparent);
        if main {
            self.shared.mark("renderer created");
        }
        let proxy = self.shared.proxy.clone();
        platform::watch_desktop_text(&window, move || {
            let _ = proxy.send_event(Event::Settings);
        });
        // Windows share the fonts, which the first window gives the settings before drawing.
        let fonts = renderer.font_system();
        fonts.set_desktop_settings(platform::desktop_text(&window));
        fonts.set_text_contrast(platform::desktop_text_contrast());
        platform::attach_badge(&window);
        let native = Native::attach(&window);
        // Must attach before the window is first shown.
        let access = accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &window,
            self.shared.proxy.clone(),
        );
        if main {
            self.shared.mark("accessibility attached");
        }
        let view = &mut self.views[index];
        view.transparent = renderer.is_transparent();
        view.surface = Some(Surface {
            window,
            renderer,
            native,
            access,
        });
        if view.has_sizing_frame(view.transparent)
            && let Some(window) = view.window().cloned()
        {
            platform::keep_sizing_frame(&window);
            if view.options.fullscreen {
                window.set_fullscreen(Some(Fullscreen::Borderless(None)));
            } else if view.options.fills_screen() {
                window.set_maximized(true);
            }
            if let Some(surface) = &mut view.surface {
                surface.renderer.resize();
            }
        }
        view.set_click_through(Some(view.options.click_through));
        view.sync_insets();
        view.sync_position();
        view.sync_maximized();
        let focused = view.visible && view.window().is_some_and(|window| window.has_focus());
        view.ctx.set_window_focused(focused);
        if !view.visible {
            // Drawn once shown.
            if let Some(surface) = &mut view.surface {
                surface.renderer.set_occluded(true);
            }
            return Ok(());
        }
        self.draw_first(event_loop, index);
        Ok(())
    }

    /// Runs application frames after queued window events, without a winit user event per frame.
    #[cfg(windows)]
    fn draw_app_frames(&mut self, event_loop: &ActiveEventLoop) {
        let pending = |view: &View| {
            let surface = view.surface.as_ref()?;
            surface.native.clock.frame_pending().then(|| surface.window.id())
        };
        self.app_frames.clear();
        self.app_frames.extend(self.views.iter().filter_map(pending));
        for i in 0..self.app_frames.len() {
            if event_loop.exiting() {
                break;
            }
            if let Some(index) = self.find(self.app_frames[i])
                && pending(&self.views[index]).is_some()
            {
                self.redraw_frame(event_loop, index, true);
            }
        }
    }

    /// Reads native input that arrived between frames, for either redraw source.
    fn redraw_frame(&mut self, event_loop: &ActiveEventLoop, index: usize, app_frame: bool) {
        let view = &mut self.views[index];
        let window = view.window().cloned();
        platform::take_text(window.as_deref(), &mut view.ctx.input, self.shared.trace);
        view.read_touchpad();
        #[cfg(any(windows, target_os = "macos"))]
        view.read_drops();
        self.frame(event_loop, index, app_frame);
    }

    /// Draws a frame, then handles its requests that affect other windows or the app.
    fn frame(&mut self, event_loop: &ActiveEventLoop, index: usize, app_frame: bool) {
        // A window over another shows once that one has, where it was placed.
        let parent = self.views[index].parent.as_ref().map(|(parent, _)| *parent);
        let parent_shown =
            parent.is_none_or(|parent| self.views.iter().any(|v| v.key == parent && v.shown));
        let view = &mut self.views[index];
        let was_shown = view.shown;
        let Some(output) = view.frame(&mut self.app, &self.shared, parent_shown, app_frame) else {
            return;
        };
        if output.drawn {
            self.wake_redraw.on_frame_drawn();
        }
        let shown = !was_shown && view.shown;
        // The screens are watched once the app reads them.
        if !self.screens_watched && view.ctx.monitors.get().is_some() {
            self.screens_watched = true;
            let proxy = self.shared.proxy.clone();
            platform::watch_screens(move || {
                let _ = proxy.send_event(Event::Screens);
            });
        }
        let style = (
            view.ctx.themes().0,
            view.ctx.themes().1,
            view.ctx.appearance(),
            view.ctx.locale(),
            view.ctx.text_scale(),
            view.ctx.zoom(),
        );
        let touched = std::mem::take(&mut view.touched);
        let keymap = Arc::clone(view.ctx.shared_keymap());
        if !Arc::ptr_eq(&keymap, &self.keymap) {
            self.keymap = keymap;
            for other in &mut self.views {
                other.ctx.share_keymap(Arc::clone(&self.keymap));
            }
            self.redraw_all();
        }
        if style != self.style {
            self.style = style;
            for other in &mut self.views {
                let prev_zoom = other.ctx.zoom();
                other.ctx.set_themes(style.0, style.1);
                other.ctx.set_appearance(style.2);
                other.ctx.set_locale(style.3);
                other.ctx.set_text_scale(style.4);
                other.ctx.set_zoom(style.5);
                if other.ctx.zoom() != prev_zoom {
                    other.rescale_pointer(prev_zoom, other.ctx.zoom());
                    other.sync_insets();
                }
            }
            self.redraw_all();
        }
        // Input may have changed app state that other windows show.
        if touched {
            for (i, other) in self.views.iter().enumerate() {
                if i != index {
                    other.redraw();
                }
            }
        }
        if let Some(badge) = output.badge
            && badge != self.badge
        {
            self.badge = badge;
            let theme = self.views[index].ctx.theme();
            let (fill, ink) = (theme.danger, theme.danger_foreground);
            let windows = self.views.iter().filter_map(|v| v.window().map(|w| &**w));
            platform::set_badge(windows, self.badge.as_deref(), fill, ink);
        }
        let key = self.views[index].key;
        let requests = Requests {
            open: output.open_windows,
            close: output.close_window.then_some(key).into_iter().collect(),
            request_close: output.request_close.then_some(key).into_iter().collect(),
            show: output.hide_window.then_some((key, false)).into_iter().collect(),
            focus: Vec::new(),
            minimize: Vec::new(),
            quit: output.quit,
            skip_wake_redraw: false,
        };
        if self.apply(event_loop, requests) {
            let _ = self.update(event_loop, false);
        }
        // A first frame that resized the window shows it with the next, drawn at that size.
        if platform::DRAW_ON_CREATE
            && parent_shown
            && let Some(index) = self.index(key)
            && self.views[index].held
        {
            self.frame(event_loop, index, false);
        }
        // The windows over it that waited for it show now.
        if shown {
            let waiting: Vec<_> = (self.views.iter())
                .filter(|v| v.visible && !v.shown)
                .filter(|v| v.parent.as_ref().is_some_and(|(parent, _)| *parent == key))
                .map(|v| v.key)
                .collect();
            for window in waiting {
                if let Some(index) = self.index(window) {
                    self.draw_first(event_loop, index);
                }
            }
        }
    }

    /// Opens a window, or raises it if already open, showing it if hidden.
    fn open(&mut self, event_loop: &ActiveEventLoop, key: Window, options: Options) {
        if self.index(key).is_some() {
            self.focus(event_loop, key, false, None);
            return;
        }
        if MOBILE {
            return;
        }
        if self.shared.trace {
            eprintln!("cpui: window opened, {} open", self.views.len() + 1);
        }
        let mut view = View::new(key, options, self.style, &self.shared);
        view.ctx.share_keymap(Arc::clone(&self.keymap));
        self.views.push(view);
        self.sync_windows();
        let index = self.views.len() - 1;
        if let Err(error) = self.create(event_loop, index) {
            eprintln!("cpui: cannot open the window: {}", error.0);
            self.views.remove(index);
            self.sync_windows();
        }
        self.redraw_all();
    }

    /// Asks the app whether quitting is allowed, falling back to asking each window in turn.
    /// One that refuses keeps the application, and the windows asked before it, open.
    fn quit_requested(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(allow) = self.app.quit_requested() {
            if allow {
                event_loop.exit();
            }
            return;
        }
        for view in &self.views {
            if !self.app.close_requested(view.key) {
                view.redraw();
                return;
            }
        }
        event_loop.exit();
    }

    /// Closes a window, and the windows over it, if `App::close_requested` agrees for each, those
    /// asked first; returns whether they closed.
    fn close_if_agreed(&mut self, index: usize) -> bool {
        let closing = closing(&self.parents(), self.views[index].key);
        if closing.into_iter().all(|window| self.app.close_requested(window)) {
            self.remove(index);
            return true;
        }
        false
    }

    /// Each window and the window it is over.
    fn parents(&self) -> Vec<(Window, Option<Window>)> {
        let parent = |view: &View| view.parent.as_ref().map(|(parent, _)| *parent);
        self.views.iter().map(|view| (view.key, parent(view))).collect()
    }

    /// Closes a window and the windows over it, those first, freeing their windows and renderers.
    fn remove(&mut self, index: usize) {
        for window in closing(&self.parents(), self.views[index].key) {
            if let Some(index) = self.views.iter().position(|v| v.key == window) {
                if let Some(window) = self.views[index].window().cloned() {
                    platform::ime_close(&window);
                }
                self.views.remove(index);
            }
        }
        if self.shared.trace {
            eprintln!("cpui: window closed, {} open", self.views.len());
        }
        self.sync_windows();
        self.redraw_all();
    }
}

impl<A: App> Drop for Runner<A> {
    fn drop(&mut self) {
        // As the application exits, windows over another close before it, as when it closes: they
        // opened after it.
        while self.views.pop().is_some() {}
    }
}

/// Whether each window shows, given each window, the window it is over and whether it is hidden: a
/// window over a hidden one hides with it. Windows over another come after it, as they open after.
pub(super) fn visible(windows: &[(Window, Option<Window>, bool)]) -> Vec<bool> {
    let mut visible = Vec::with_capacity(windows.len());
    for &(_, parent, hidden) in windows {
        let parent = parent.and_then(|parent| windows.iter().position(|w| w.0 == parent));
        let parent_visible = parent.is_none_or(|at| visible.get(at).copied().unwrap_or(true));
        visible.push(!hidden && parent_visible);
    }
    visible
}

/// `window` and the windows over it in the order they close, the ones over another first, given
/// each window and the window it is over.
pub(super) fn closing(windows: &[(Window, Option<Window>)], window: Window) -> Vec<Window> {
    let mut closing = vec![window];
    let mut next = 0;
    while let Some(&parent) = closing.get(next) {
        let over = windows.iter().filter(|(_, over)| *over == Some(parent));
        closing.extend(over.map(|&(window, _)| window));
        next += 1;
    }
    closing.reverse();
    closing
}

impl<A: App> ApplicationHandler<Event> for Runner<A> {
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        let trace = self.shared.trace;
        match event {
            Event::Wake => {
                let skip = self.update(event_loop, false);
                if self.wake_redraw.on_wake(skip) {
                    self.redraw_all();
                }
            }
            #[cfg(target_os = "android")]
            Event::Redraw => self.redraw_all(),
            Event::Reopen => {
                let _ = self.update(event_loop, true);
            }
            Event::Settings => {
                self.views.iter_mut().for_each(View::system_appearance_changed);
                self.desktop_text_changed();
            }
            Event::Screens => {
                for view in &mut self.views {
                    if view.ctx.monitors.take().is_some() {
                        view.redraw();
                    }
                }
            }
            Event::FileDialog(key, request, paths) => {
                if let Some(view) = self.views.iter_mut().find(|v| v.key == key) {
                    view.file_dialog_closed(&request, paths, trace);
                }
            }
            Event::DragOut(key, end) => {
                if let Some(view) = self.views.iter_mut().find(|v| v.key == key) {
                    view.drag_out_ended(end);
                }
            }
            Event::Access(event) => {
                if let Some(index) = self.find(event.window_id) {
                    self.views[index].access_event(event.window_event, trace);
                }
            }
            Event::Quit => self.quit_requested(event_loop),
        }
    }

    fn suspended(&mut self, _: &ActiveEventLoop) {
        if !platform::SURFACE_LOST_ON_SUSPEND {
            return;
        }
        // The surface is going away: drop windows and renderers, keep interface state.
        for view in &mut self.views {
            view.surface = None;
            (view.shown, view.ime, view.ime_area, view.ime_target) = (false, None, None, None);
            view.cursor = CursorIcon::Default;
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.shared.mark("event loop running");
        // Read the appearance before creating windows, for the right first theme.
        let proxy = self.shared.proxy.clone();
        platform::watch_appearance(move || {
            let _ = proxy.send_event(Event::Settings);
        });
        let (quit, reopen) = (self.shared.proxy.clone(), self.shared.proxy.clone());
        platform::handle_app_events(
            move || {
                let _ = quit.send_event(Event::Quit);
            },
            move || {
                let _ = reopen.send_event(Event::Reopen);
            },
        );
        for index in 0..self.views.len() {
            if self.views[index].surface.is_some() {
                continue;
            }
            if let Err(error) = self.create(event_loop, index) {
                // `run` has already returned in a browser.
                #[cfg(target_arch = "wasm32")]
                platform::web::error(&error.0);
                self.error = Some(error);
                event_loop.exit();
                return;
            }
        }
        // Resumed again after a suspension on mobile: not a start.
        if !std::mem::replace(&mut self.started, true) {
            let _ = self.update(event_loop, false);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(index) = self.find(id) else {
            return;
        };
        let trace = self.shared.trace;
        let view = &mut self.views[index];
        if let Some(surface) = &mut view.surface {
            surface.access.process_event(&surface.window, &event);
        }
        if trace && !matches!(event, WindowEvent::RedrawRequested) {
            match &event {
                WindowEvent::Touch(t) => {
                    eprintln!("cpui: event Touch {:?} {:?}", t.phase, t.location)
                }
                WindowEvent::Focused(focused) => eprintln!("cpui: event Focused {focused}"),
                WindowEvent::Occluded(occluded) => eprintln!("cpui: event Occluded {occluded}"),
                _ => {
                    let name = format!("{event:?}");
                    eprintln!(
                        "cpui: event {}",
                        name.split([' ', '(', '{']).next().unwrap_or("")
                    );
                }
            }
        }
        match event {
            WindowEvent::CloseRequested => {
                // Run `App::update` whether the close was accepted or intercepted (e.g. close-to-tray),
                // then redraw only if the window remained open and visible.
                let key = self.views[index].key;
                let closed = self.close_if_agreed(index);
                let _ = self.update(event_loop, false);
                if !closed
                    && let Some(index) = self.index(key)
                    && self.views[index].visible
                {
                    self.views[index].redraw();
                }
            }
            WindowEvent::RedrawRequested => self.redraw_frame(event_loop, index, false),
            event => {
                let sized = matches!(event, WindowEvent::Resized(_));
                view.input(event, trace);
                if sized && view.draws_rescaled() {
                    self.frame(event_loop, index, false);
                }
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(windows)]
        self.draw_app_frames(event_loop);
        if platform::ime_poll() {
            self.redraw_all();
        }
        let now = Instant::now();
        let mut wake = self.views.iter_mut().filter_map(|view| view.poll(now)).min();
        if let Some(every) = platform::ime_polling() {
            let next = now + Duration::from_secs_f64(every.as_secs_f64());
            wake = Some(wake.map_or(next, |wake: Instant| wake.min(next)));
        }
        event_loop.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}
