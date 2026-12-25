//! One window of the app: interface state, the system window and renderer, and event and output
//! syncing. See `runner` for multiple windows.

use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::Duration;

use cpui_render::{Font, Rect, Renderer};
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::{Key as WinitKey, ModifiersState, NamedKey};
use winit::window::{
    Fullscreen, ResizeDirection, Theme as WinitTheme, Window as WinitWindow, WindowLevel,
};

use super::runner::Event;
use super::touch::Touch;
use super::{App, Appearance, Options, TextScale, Waker};
use crate::context::{Context, FrameOutput, MOMENTUM_HANDOFF};
#[cfg(any(windows, target_os = "macos"))]
use crate::drag_out::drag_image;
use crate::drag_out::{DragEnd, DragOut};
use crate::id::Id;
use crate::input::{CursorIcon, Key, KeyCode, Shortcut};
use crate::locale::Locale;
use crate::platform::{self, Instant, MOBILE, Native, screens};
use crate::theme::Theme;
use crate::window::{Attention, Window};
use crate::wrap;

/// Whether a window without decorations is resized by its edges here, in [`EDGE`]. macOS does
/// it itself, and the web and mobile have no windows to resize.
const RESIZES_BY_EDGES: bool =
    !MOBILE && cfg!(not(any(target_os = "macos", target_arch = "wasm32")));

/// Logical pixels along the edges of a window without decorations where a press resizes it.
const EDGE: f32 = 5.0;

/// Logical pixels along an edge, from a corner, where a press resizes by that corner.
const CORNER: f32 = 14.0;

/// Android: interval for re-reading the insets.
#[cfg(target_os = "android")]
const INSETS_POLL: Duration = Duration::from_millis(250);

/// Android: keeps re-reading after the input method closes, to cover the keyboard animation.
#[cfg(target_os = "android")]
const INSETS_SETTLE: Duration = Duration::from_secs(1);

fn winit_cursor(cursor: CursorIcon) -> winit::window::CursorIcon {
    use winit::window::CursorIcon as W;
    match cursor {
        CursorIcon::Default => W::Default,
        CursorIcon::Pointer => W::Pointer,
        CursorIcon::Text => W::Text,
        CursorIcon::VerticalText => W::VerticalText,
        CursorIcon::Grab => W::Grab,
        CursorIcon::Grabbing => W::Grabbing,
        CursorIcon::ResizeHorizontal => W::EwResize,
        CursorIcon::ResizeVertical => W::NsResize,
        CursorIcon::ResizeNwse => W::NwseResize,
        CursorIcon::ResizeNesw => W::NeswResize,
        CursorIcon::ResizeColumn => W::ColResize,
        CursorIcon::ResizeRow => W::RowResize,
        CursorIcon::Move => W::Move,
        CursorIcon::AllScroll => W::AllScroll,
        CursorIcon::Crosshair => W::Crosshair,
        CursorIcon::Cell => W::Cell,
        CursorIcon::Progress => W::Progress,
        CursorIcon::Wait => W::Wait,
        CursorIcon::Copy => W::Copy,
        CursorIcon::Alias => W::Alias,
        CursorIcon::ContextMenu => W::ContextMenu,
        CursorIcon::Help => W::Help,
        CursorIcon::ZoomIn => W::ZoomIn,
        CursorIcon::ZoomOut => W::ZoomOut,
        CursorIcon::NotAllowed => W::NotAllowed,
    }
}

/// Title bar theme; `None` follows the system.
fn window_theme(appearance: Appearance) -> Option<WinitTheme> {
    match appearance {
        // winit does not know the system appearance on Linux (X11 treats `None` as dark; Wayland
        // blocks querying the portal at window creation), and on Windows a window created without
        // a theme has the system's title bar restored over a theme set later: pass the value read.
        Appearance::System => platform::system_dark_hint().map(|dark| match dark {
            true => WinitTheme::Dark,
            false => WinitTheme::Light,
        }),
        Appearance::Light => Some(WinitTheme::Light),
        Appearance::Dark => Some(WinitTheme::Dark),
    }
}

/// The edge or corner by which a press at `at` resizes a `size` window, in logical pixels.
fn edge_at(at: (f32, f32), size: (f32, f32)) -> Option<ResizeDirection> {
    use ResizeDirection as To;
    let ((x, y), (w, h)) = (at, size);
    let within = |reach: f32| (x < reach, x >= w - reach, y < reach, y >= h - reach);
    let (left, right, top, bottom) = within(EDGE);
    if !(left || right || top || bottom) || !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
        return None;
    }
    // Along an edge, the ends reach further than the edge is thick.
    let (left, right, top, bottom) = within(CORNER);
    Some(match (left, right, top, bottom) {
        (true, _, true, _) => To::NorthWest,
        (_, true, true, _) => To::NorthEast,
        (true, _, _, true) => To::SouthWest,
        (_, true, _, true) => To::SouthEast,
        (true, ..) => To::West,
        (_, true, ..) => To::East,
        (_, _, true, _) => To::North,
        _ => To::South,
    })
}

fn window_level(always_on_top: bool) -> WindowLevel {
    if always_on_top {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::Normal
    }
}

/// Light theme, dark theme, appearance, locale, text size and zoom.
pub(super) type Style = (Theme, Theme, Appearance, Locale, TextScale, f32);

pub(super) struct Shared {
    pub(super) proxy: EventLoopProxy<Event>,
    /// Set by `CPUI_TRACE`: log events and frames to stderr to find needless redraws.
    pub(super) trace: bool,
    /// Origin of startup logs.
    pub(super) started: Instant,
    /// The application's identity, from the options given to `run`.
    pub(super) app_id: Option<String>,
}

impl Shared {
    pub(super) fn mark(&self, step: &str) {
        if self.trace {
            let ms = self.started.elapsed().as_secs_f64() * 1000.0;
            eprintln!("cpui: {step} at {ms:.1} ms");
        }
    }
}

/// Destroyed on mobile suspend and rebuilt on resume.
pub(super) struct Surface {
    pub(super) window: Arc<WinitWindow>,
    pub(super) renderer: Renderer,
    pub(super) native: Native,
    pub(super) access: accesskit_winit::Adapter,
}

pub(super) struct View {
    pub(super) key: Window,
    pub(super) options: Options,
    pub(super) ctx: Context,
    /// Keeps the window the parent of its open file dialog; dropped before the window, declared
    /// before it.
    dialog_parent: platform::DialogParent,
    pub(super) surface: Option<Surface>,
    /// Cursor the interface last asked for, sent to the window unless an [`Self::edge`] shows
    /// its own.
    pub(super) cursor: CursorIcon,
    /// Whether the window keeps alpha: asked for in the options and shown by the system.
    pub(super) transparent: bool,
    /// The decoration setting, initially from the options and then as last requested.
    decorations: bool,
    /// The decoration setting last sent to the window. It trails `decorations` while full
    /// screen, where the change waits for the window to leave.
    applied_decorations: bool,
    /// Whether the pointer goes through the window, as last sent to it.
    click_through: bool,
    /// The edge of a window without decorations under the pointer, which a press resizes by.
    edge: Option<ResizeDirection>,
    dialog_open: Option<Arc<Id>>,
    /// Appearance last sent to the window.
    pub(super) appearance: Appearance,
    pub(super) modifiers: ModifiersState,
    /// Shown on the screen: after the first frame, and again after each frame that ends being
    /// hidden.
    pub(super) shown: bool,
    /// Hidden by the app, or opened so.
    pub(super) hidden: bool,
    /// Not hidden, nor over a window that is: drawn and shown.
    pub(super) visible: bool,
    /// Showing waits for a frame at the size the first one asked for.
    pub(super) held: bool,
    /// Take the keyboard once shown.
    pub(super) focus_on_show: bool,
    /// Activation token (Wayland) to forward when focusing on show.
    pub(super) focus_token: Option<String>,
    /// Move to the middle before it first shows.
    center: bool,
    /// The maximize button of a title bar of the app's own as last sent, in physical pixels.
    maximize_button: Option<Rect>,
    /// Where to show it again, where the system would not keep its place while hidden.
    hidden_at: Option<winit::dpi::Position>,
    /// The window it opened over and stays over, while that is open.
    pub(super) parent: Option<(Window, Weak<WinitWindow>)>,
    /// The bounds of the screen the window was last on, in physical pixels.
    screen: Option<Rect>,
    /// Continuous drawing requested.
    pub(super) animating: bool,
    pub(super) wake: Option<Instant>,
    /// When the last frame started, from which the animation timer counts.
    pub(super) last_frame: Instant,
    /// IME state last sent to the window.
    pub(super) ime: Option<bool>,
    /// Candidate window area last sent, with the scale it was sent at: Windows and X11 turn it into
    /// pixels at once, so a new scale must send it again. Forgotten when the IME is switched, the
    /// window gains focus or the IME starts, as the input method may have moved it.
    pub(super) ime_area: Option<(Rect, f64)>,
    /// IME target of the previous frame.
    pub(super) ime_target: Option<Id>,
    /// Whether the platform handled the IME on the previous frame (iOS, Android, and CPUI's XIM
    /// client on X11); false means winit does.
    ime_handled: bool,
    pub(super) touch: Touch,
    /// A finger just lifted: clear the pointer after this frame, as touch has no hover.
    pub(super) lifted: bool,
    /// When a trackpad gesture last ended, where the platform tells.
    wheel_ended: Option<Instant>,
    /// Whether the window is minimized. Keep the layout and scroll positions until it returns.
    minimized: bool,
    /// Whether the system reported the window as fully occluded.
    occluded: bool,
    /// The scale changed and no frame was drawn since.
    rescaled: bool,
    /// Android: last IME state change and last inset read.
    #[cfg(target_os = "android")]
    pub(super) insets_polled: (Instant, Instant),
    /// Android: whether system bar icons are set for the dark theme.
    #[cfg(target_os = "android")]
    pub(super) bars_dark: Option<bool>,
    /// Android: whether system back is intercepted for an open popup or dialog.
    #[cfg(target_os = "android")]
    pub(super) back_handled: Option<bool>,
    /// Got input that may change app state: redraw the other windows too.
    pub(super) touched: bool,
    attention: Asked,
}

/// The attention a window asked the system for, so that asking again every frame does not
/// restart the request.
#[derive(Debug, Default)]
struct Asked {
    /// Asked for and not yet ended by focus.
    on: Option<Attention>,
    focused: bool,
}

impl Asked {
    /// What to ask the system after a frame that asked for `wanted`, if anything. A focused
    /// window does not ask.
    fn ask(&mut self, wanted: Option<Attention>) -> Option<Option<Attention>> {
        if wanted == self.on || (wanted.is_some() && self.focused) {
            return None;
        }
        self.on = wanted;
        Some(wanted)
    }

    /// Focus ends a request.
    fn focus(&mut self, focused: bool) {
        self.focused = focused;
        if focused {
            self.on = None;
        }
    }
}

/// Filters repeated requests and windows whose decorations cannot change.
fn decoration_change(current: bool, wanted: Option<bool>, transparent: bool) -> Option<bool> {
    wanted.filter(|&value| {
        value != current
            && !MOBILE
            && !cfg!(target_arch = "wasm32")
            && !(cfg!(windows) && transparent)
    })
}

impl View {
    /// The system window is created later.
    pub(super) fn new(key: Window, options: Options, style: Style, shared: &Shared) -> View {
        let (light, dark, appearance, locale, text_scale, zoom) = style;
        let mut ctx = Context::new(light);
        ctx.set_themes(light, dark);
        ctx.set_appearance(appearance);
        ctx.set_locale(locale);
        ctx.set_text_scale(text_scale);
        ctx.set_zoom(zoom);
        let wake = shared.proxy.clone();
        ctx.set_waker(Waker::new(move || {
            let _ = wake.send_event(Event::Wake);
        }));
        let desktop = !MOBILE && !cfg!(target_arch = "wasm32");
        let hidden = desktop && !options.visible;
        // A maximized window is not moved to the middle.
        let center =
            desktop && options.centered && options.position.is_none() && !options.fills_screen();
        View {
            key,
            decorations: options.decorations,
            applied_decorations: options.decorations,
            options,
            ctx,
            surface: None,
            cursor: CursorIcon::Default,
            transparent: false,
            click_through: false,
            edge: None,
            dialog_open: None,
            dialog_parent: Default::default(),
            appearance,
            modifiers: ModifiersState::empty(),
            shown: false,
            hidden,
            visible: !hidden,
            held: false,
            focus_on_show: false,
            focus_token: None,
            center,
            maximize_button: None,
            hidden_at: None,
            parent: None,
            screen: None,
            animating: false,
            wake: None,
            last_frame: Instant::now(),
            ime: None,
            ime_area: None,
            ime_target: None,
            ime_handled: false,
            touch: Touch::default(),
            lifted: false,
            wheel_ended: None,
            minimized: false,
            occluded: false,
            rescaled: false,
            touched: false,
            attention: Asked::default(),
            #[cfg(target_os = "android")]
            insets_polled: (Instant::now(), Instant::now()),
            #[cfg(target_os = "android")]
            bars_dark: None,
            #[cfg(target_os = "android")]
            back_handled: None,
        }
    }

    pub(super) fn window(&self) -> Option<&Arc<WinitWindow>> {
        self.surface.as_ref().map(|s| &s.window)
    }

    /// Physical pixels per logical interface pixel, including the zoom.
    fn input_scale(&self) -> f64 {
        self.window().map_or(1.0, |w| w.scale_factor()) * f64::from(self.ctx.zoom())
    }

    /// Keeps the logical pointer over the same physical pixel when zoom changes.
    pub(super) fn rescale_pointer(&mut self, from: f32, to: f32) {
        if let Some((x, y)) = &mut self.ctx.input.pointer {
            let ratio = from / to;
            (*x, *y) = (*x * ratio, *y * ratio);
        }
    }

    pub(super) fn redraw(&self) {
        if self.visible
            && let Some(window) = self.window()
        {
            window.request_redraw();
        }
    }

    /// Whether the size the window has just taken came with a new scale and is to be drawn at
    /// once. Windows gives a window that size before it asks for a frame, and until one is drawn
    /// shows what the window held at the old scale, with the rest of it empty.
    pub(super) fn draws_rescaled(&self) -> bool {
        cfg!(windows) && self.rescaled && self.shown
    }

    /// Re-reads the appearance and the text size, and updates the title bar.
    pub(super) fn system_appearance_changed(&mut self) {
        let Some(window) = self.window().cloned() else {
            return;
        };
        self.ctx.set_system_dark(platform::system_dark(&window));
        self.ctx.set_system_text_scale(platform::text_scale(&window));
        window.set_theme(window_theme(self.appearance));
        window.request_redraw();
    }

    pub(super) fn has_frame_clock(&self) -> bool {
        (self.surface.as_ref()).is_some_and(|s| s.native.has_frame_clock())
    }

    /// Whether the content extends into the title bar, which a window has only with decorations.
    fn integrated(&self) -> bool {
        self.options.integrated_title_bar && self.decorations
    }

    /// Whether the window has the system's title bar and border. Windows shows a `transparent`
    /// window, which keeps alpha, from a bitmap that covers all of it.
    fn decorated(&self, transparent: bool) -> bool {
        self.decorations && !(cfg!(windows) && transparent)
    }

    /// Whether the window keeps the system's sizing frame outside its content: on Windows, one
    /// without decorations that the user may resize, unless it keeps alpha.
    pub(super) fn has_sizing_frame(&self, transparent: bool) -> bool {
        cfg!(windows) && !self.decorations && self.options.resizable && !transparent
    }

    /// Created invisible; shown after the first frame. `transparent` tells whether the window
    /// is to keep alpha; `app_id` identifies the application, if the options set it.
    #[cfg_attr(
        not(all(unix, not(any(target_vendor = "apple", target_os = "android")))),
        allow(unused_variables)
    )]
    pub(super) fn attributes(
        &self,
        event_loop: &ActiveEventLoop,
        transparent: bool,
        app_id: Option<&str>,
    ) -> winit::window::WindowAttributes {
        let options = &self.options;
        let mut attributes = WinitWindow::default_attributes()
            .with_title(options.title.clone())
            .with_resizable(options.resizable)
            .with_decorations(self.decorated(transparent))
            // Windows needs no transparency from winit for its bitmap.
            .with_transparent(transparent && !cfg!(windows))
            .with_active(options.focused)
            .with_visible(false)
            .with_theme(window_theme(self.appearance))
            .with_window_level(window_level(options.always_on_top));
        if let Some((w, h)) = options.min_size {
            attributes = attributes.with_min_inner_size(LogicalSize::new(w, h));
        }
        if let Some((w, h)) = options.max_size {
            attributes = attributes.with_max_inner_size(LogicalSize::new(w, h));
        }
        // A window with a sizing frame fills the screen once it has the frame, to come back to it.
        if !self.has_sizing_frame(transparent) {
            if options.fullscreen {
                attributes = attributes.with_fullscreen(Some(Fullscreen::Borderless(None)));
            } else if options.fills_screen() {
                attributes = attributes.with_maximized(true);
            }
        }
        let icon = options.icon.as_ref().and_then(|icon| {
            let (w, h) = icon.size();
            winit::window::Icon::from_rgba(icon.rgba().to_vec(), w, h).ok()
        });
        attributes = attributes.with_window_icon(icon);
        // Mobile windows fill the screen.
        if !MOBILE {
            let (w, h) = options.size;
            attributes = attributes.with_inner_size(LogicalSize::new(w, h));
            if let Some((x, y)) = options.position {
                let (monitors, primary) = (
                    event_loop.available_monitors(),
                    event_loop.primary_monitor(),
                );
                attributes =
                    attributes.with_position(screens::position_at(monitors, primary, (x, y)));
            }
        }
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::WindowAttributesExtMacOS;
            if self.integrated() {
                attributes = attributes
                    .with_titlebar_transparent(true)
                    .with_fullsize_content_view(true)
                    .with_title_hidden(true);
            }
            // The system would draw a shadow around what the first frame showed.
            attributes = attributes.with_has_shadow(!transparent);
        }
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            // The window takes drops of its own, which also tell where the pointer is.
            attributes =
                attributes.with_skip_taskbar(options.skip_taskbar).with_drag_and_drop(false);
        }
        #[cfg(all(unix, not(any(target_vendor = "apple", target_os = "android"))))]
        {
            // Both the Wayland and the X11 name. X11 would take the executable's without one, so
            // Wayland takes it too.
            use winit::platform::wayland::WindowAttributesExtWayland;
            let executable = || {
                let path = std::env::args_os().next()?;
                Some(std::path::Path::new(&path).file_name()?.to_str()?.to_owned())
            };
            if let Some(id) = app_id.map(str::to_owned).or_else(executable) {
                attributes = attributes.with_name(id.clone(), id);
            }
        }
        #[cfg(target_arch = "wasm32")]
        let attributes = platform::web::attach(attributes, options.canvas.as_deref());
        attributes
    }

    /// The result, chosen paths, empty if cancelled, or `None` if the dialog could not be shown, is
    /// read next frame by `Ui::file_dialog_outcome`.
    pub(super) fn file_dialog_closed(
        &mut self,
        request: &Arc<Id>,
        paths: Option<Vec<PathBuf>>,
        trace: bool,
    ) {
        let Some(id) = finish_file_dialog(&mut self.dialog_open, request) else {
            return;
        };
        self.dialog_parent = Default::default();
        if trace {
            match &paths {
                Some(paths) => eprintln!("cpui: file dialog closed, {} paths", paths.len()),
                None => eprintln!("cpui: file dialog unavailable"),
            }
        }
        match paths {
            Some(paths) => self.ctx.input.file_dialog = Some((id, paths)),
            None => self.ctx.input.file_dialog_unavailable = Some(id),
        }
        self.touched = true;
        self.redraw();
    }

    /// Hands the drag of `out`, which the pointer held down began, to the system.
    fn start_drag_out(
        &mut self,
        window: &Arc<winit::window::Window>,
        out: &DragOut,
        shared: &Shared,
    ) {
        // The pointer is in the interface's pixels; the system takes those of the window.
        let zoom = self.ctx.zoom();
        let at = self.ctx.input.pointer.map_or((0.0, 0.0), |(x, y)| (x * zoom, y * zoom));
        let (proxy, key) = (shared.proxy.clone(), self.key);
        let done = move |end| {
            let _ = proxy.send_event(Event::DragOut(key, end));
        };
        #[cfg(any(windows, target_os = "macos"))]
        let started = {
            let theme = *self.ctx.theme();
            let scale = window.scale_factor() as f32;
            let image = drag_image(&out.label(), theme, &self.options.fonts, scale, zoom);
            platform::drag_out(window, out, image.as_ref(), at, Box::new(done))
        };
        #[cfg(not(any(windows, target_os = "macos")))]
        let started = {
            let _ = (window, out, at, done);
            false
        };
        // The release belongs to the system now, which keeps the pointer until it ends.
        self.ctx.input.down = false;
        if !started {
            self.drag_out_ended(DragEnd::Cancelled);
        }
    }

    /// A drag out of the window ended, which the interface reads in its next frame.
    pub(super) fn drag_out_ended(&mut self, end: DragEnd) {
        self.ctx.input.drag_ended = Some(end);
        self.touched = true;
        self.redraw();
    }

    /// Draws and presents a frame and syncs the window, which shows once the window it is over, if
    /// any, has (`parent_shown`). `None` without a window.
    pub(super) fn frame<A: App>(
        &mut self,
        app: &mut A,
        shared: &Shared,
        parent_shown: bool,
        app_frame: bool,
    ) -> Option<FrameOutput> {
        let trace = shared.trace;
        let startup = trace && !self.shown && self.key == Window::MAIN;
        let View { ctx, surface, .. } = self;
        let surface = surface.as_mut()?;
        #[cfg(windows)]
        surface.native.clock.clear_frame();
        if self.minimized || !self.visible || self.occluded {
            return None;
        }
        if startup {
            shared.mark("first frame started");
        }
        self.rescaled = false;
        // The timer counts from the start, so that drawing does not lengthen the interval.
        self.last_frame = Instant::now();
        let tapped = self.lifted && ctx.input.pressed && !ctx.input.cancel;
        let zoom_before = ctx.zoom();
        ctx.native = Some(Arc::clone(&surface.window));
        let mut output = ctx.draw(&mut surface.renderer, app, app_frame);
        ctx.native = None;
        let zoom_after = ctx.zoom();
        #[cfg(target_arch = "wasm32")]
        platform::web::frame_drawn(self.last_frame.elapsed(), output.drawn, output.damaged);
        // Build the accessibility tree only when assistive technology is active.
        if output.drawn {
            surface.access.update_if_active(|| ctx.accessibility());
        }
        // Clear the pointer after a lift and redraw to drop hover.
        let lifted = std::mem::take(&mut self.lifted);
        if lifted {
            ctx.input.pointer = None;
        }
        if trace {
            eprintln!(
                "cpui: frame drawn={} damaged={:.0} repaint={}",
                output.drawn, output.damaged, output.repaint
            );
        }
        let window = Arc::clone(&surface.window);
        if startup {
            shared.mark("first frame drawn");
        }
        // Apply before a size request so it includes the right frame.
        if let Some(decorations) =
            decoration_change(self.decorations, output.decorations, self.transparent)
        {
            self.decorations = decorations;
            self.track_edge(None);
            self.apply_decorations(&window);
        }
        // Placed before it shows, so as not to show where it was first.
        if let Some((x, y)) = output.window_position.filter(|_| !MOBILE) {
            let (monitors, primary) = (window.available_monitors(), window.primary_monitor());
            let position = screens::position_at(monitors, primary, (x, y));
            platform::move_window(&window, position, self.shown);
        }
        let mut resized = false;
        if let Some((w, h)) = output.window_size.filter(|_| !MOBILE) {
            let before = window.inner_size();
            // `true` where it applies at once with no resize event to follow. Elsewhere it may
            // still apply at once, so the size tells.
            let unreported = platform::request_inner_size(&window, LogicalSize::new(w, h));
            resized = window.inner_size() != before;
            if unreported || resized {
                self.resized();
            }
        }
        // Resized by its first frame, it shows with the next, drawn at that size; only once, for
        // a frame that resizes it each time.
        let wait = !self.shown && resized && !self.held;
        self.held |= wait;
        if !self.shown && !wait && parent_shown {
            self.show(&window);
            if startup {
                shared.mark("window shown");
            }
        }
        if output.cursor != self.cursor {
            if self.edge.is_none() {
                window.set_cursor(winit_cursor(output.cursor));
            }
            self.cursor = output.cursor;
            if trace {
                eprintln!("cpui: cursor {:?}", output.cursor);
            }
        }
        if let Some(title) = &output.title {
            window.set_title(title);
        }
        if let Some(fullscreen) = output.fullscreen {
            window.set_fullscreen(fullscreen.then_some(Fullscreen::Borderless(None)));
        }
        if let Some(always_on_top) = output.always_on_top {
            window.set_window_level(window_level(always_on_top));
        }
        self.set_click_through(output.click_through);
        if output.minimize_window && !MOBILE {
            platform::minimize(&window);
        }
        if let Some(maximized) = output.window_maximized.filter(|_| !MOBILE) {
            window.set_maximized(maximized);
        }
        if output.focus_window {
            platform::focus_window(&window, None);
        }
        if let Some(wanted) = output.attention
            && let Some(attention) = self.attention.ask(wanted)
        {
            platform::request_attention(&window, attention);
        }
        if output.drag_window {
            let _ = window.drag_window();
            // The system moves the window and keeps the release.
            self.ctx.input.down = false;
        }
        if let Some(out) = output.drag_out.take() {
            self.start_drag_out(&window, &out, shared);
        }
        if output.title_bar_double_click {
            platform::title_bar_double_click(&window);
        }
        // Physical pixels of the content, as hit testing counts them; only for a title bar of the
        // app's own, as the system's has its own button, and a window the user may resize.
        let scale = self.input_scale() as f32;
        let button = (self.ctx.maximize_button())
            .filter(|_| self.options.resizable && !self.decorated(self.transparent))
            .map(|r| Rect::new(r.x * scale, r.y * scale, r.w * scale, r.h * scale));
        if button != self.maximize_button {
            platform::set_maximize_button(&window, button);
            self.maximize_button = button;
        }
        if let Some((x, y)) = output.window_menu {
            let zoom = self.ctx.zoom();
            platform::show_window_menu(&window, (x * zoom, y * zoom));
        }
        // One file dialog per window at a time.
        if let Some((id, dialog)) = output.file_dialog.take()
            && self.dialog_open.is_none()
        {
            let request = Arc::new(id);
            self.dialog_open = Some(Arc::clone(&request));
            if trace {
                eprintln!("cpui: file dialog {:?}", dialog.kind);
            }
            let (proxy, key) = (shared.proxy.clone(), self.key);
            let done = move |paths| {
                let _ = proxy.send_event(Event::FileDialog(key, request, paths));
            };
            self.dialog_parent = platform::show_file_dialog(&window, dialog, Box::new(done));
        }
        let appearance = self.ctx.appearance();
        if appearance != self.appearance {
            self.appearance = appearance;
            window.set_theme(window_theme(appearance));
            (self.ctx).set_system_dark(platform::system_dark(&window));
            window.request_redraw();
        }
        if zoom_after != zoom_before {
            self.rescale_pointer(zoom_before, zoom_after);
            if self.sync_insets() {
                window.request_redraw();
            }
        }
        self.sync_ime(&output, tapped, trace);
        let gesturing = (self.surface.as_ref()).is_some_and(|s| s.native.touchpad_running());
        self.animating = output.repaint || !output.drawn || lifted || gesturing;
        if let Some(text) = &output.clipboard {
            platform::set_clipboard_text(text);
            if trace {
                eprintln!("cpui: clipboard set, {} chars", text.chars().count());
            }
        }
        if let (Some(image), Some(write)) = (&output.clipboard_image, self.ctx.write_image) {
            write(image);
            if trace {
                let (width, height) = image.size();
                eprintln!("cpui: clipboard set, {width} x {height} image");
            }
        }
        self.wake = output.wake;
        #[cfg(target_os = "android")]
        {
            let dark = self.ctx.theme().is_dark();
            if self.bars_dark != Some(dark) {
                platform::android::set_bar_appearance(dark);
                self.bars_dark = Some(dark);
            }
            let back = self.ctx.has_closer();
            if self.back_handled != Some(back) {
                platform::android::set_back_handled(back);
                self.back_handled = Some(back);
            }
        }
        // Animation frames come from the display link, or the timer in `poll`. Requesting a redraw
        // here would draw continuously.
        let animating = self.animating;
        if let Some(surface) = &mut self.surface {
            surface.native.set_animating(animating);
            // Showing the window or setting its state may have undone what shows its alpha.
            surface.renderer.window_changed();
        }
        Some(output)
    }

    /// Shows the window, centered first if it opens so, over its parent if any.
    fn show(&mut self, window: &WinitWindow) {
        if std::mem::take(&mut self.center) {
            self.move_to_middle(window);
        }
        if let Some(at) = self.hidden_at.take() {
            platform::move_window(window, at, false);
        }
        let parent = self.parent.as_ref().and_then(|(_, parent)| parent.upgrade());
        platform::show_window(window, self.options.focused, parent.as_deref());
        if std::mem::take(&mut self.focus_on_show) {
            let token = self.focus_token.take();
            platform::focus_window(window, token.as_deref());
        } else {
            self.focus_token = None;
        }
        (self.shown, self.held) = (true, false);
    }

    /// Moves the window, with its title bar and border, to the middle of its parent, or else of the
    /// main screen's work area.
    fn move_to_middle(&self, window: &WinitWindow) {
        let outer = |window: &WinitWindow| {
            let size = window.outer_size().to_logical::<f32>(window.scale_factor());
            (size.width, size.height)
        };
        let (monitors, _) = platform::monitors(window);
        let Some(main) = monitors.iter().find(|m| m.primary).or(monitors.first()) else {
            return;
        };
        let parent = self.parent.as_ref().and_then(|(_, parent)| parent.upgrade());
        let parent = parent.and_then(|parent| {
            let (x, y) = screens::position_of(&parent)?;
            let (w, h) = outer(&parent);
            Some(Rect::new(x, y, w, h))
        });
        let area = parent.unwrap_or(main.work_area);
        // Kept on the screen the middle is on.
        let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        let screen = monitors.iter().find(|m| m.work_area.contains(cx, cy)).unwrap_or(main);
        let at = middle(area, outer(window), screen.work_area);
        let (monitors, primary) = (window.available_monitors(), window.primary_monitor());
        platform::move_window(window, screens::position_at(monitors, primary, at), false);
    }

    /// Hides the window, which keeps its interface state and draws nothing until shown again.
    pub(super) fn hide(&mut self) {
        self.visible = false;
        (self.held, self.focus_on_show) = (false, false);
        self.focus_token = None;
        // Shown again where the pointer then is, with no press carried over.
        self.ctx.input.pointer = None;
        self.edge = None;
        self.ctx.set_window_focused(false);
        let Some(surface) = &mut self.surface else {
            return;
        };
        surface.native.set_animating(false);
        surface.renderer.set_occluded(true);
        if std::mem::take(&mut self.shown) {
            self.hidden_at = platform::hide_window(&surface.window);
        }
    }

    /// Makes a hidden window draw again, from scratch, to show with its next frame.
    pub(super) fn unhide(&mut self) {
        self.visible = true;
        self.occluded = false;
        if let Some(surface) = &mut self.surface {
            surface.renderer.set_occluded(false);
            surface.renderer.invalidate();
        }
    }

    /// Lets the pointer through the window or not, if asked and not already so.
    pub(super) fn set_click_through(&mut self, click_through: Option<bool>) {
        if let Some(click_through) = click_through.filter(|&wanted| wanted != self.click_through)
            && let Some(window) = self.window()
        {
            platform::set_click_through(window, click_through, self.transparent);
            self.click_through = click_through;
        }
    }

    /// Follows a new size or scale of the window.
    fn resized(&mut self) {
        // Keep the layout while minimized.
        self.minimized = self.window().is_some_and(|window| {
            let size = window.inner_size();
            size.width == 0
                || size.height == 0
                || (cfg!(windows) && window.is_minimized() == Some(true))
        });
        if self.minimized {
            #[cfg(windows)]
            if let Some(surface) = &mut self.surface {
                // A posted app wake reaches the loop even when Windows does not paint the window.
                surface.native.set_animating(false);
            }
            return;
        }
        if let Some(window) = self.window().cloned() {
            self.apply_decorations(&window);
        }
        if let Some(surface) = &mut self.surface {
            surface.renderer.resize();
        }
        // Android configuration changes, including dark mode and the font size, arrive as scale
        // changes.
        if let Some(window) = self.window() {
            let (dark, scale) = (platform::system_dark(window), platform::text_scale(window));
            self.ctx.set_system_dark(dark);
            self.ctx.set_system_text_scale(scale);
        }
        self.sync_insets();
        self.sync_position();
        self.sync_maximized();
        self.redraw();
    }

    /// Tells the interface where the window is; returns whether that changed for an interface
    /// that reads it.
    pub(super) fn sync_position(&mut self) -> bool {
        let position = self.window().and_then(|window| screens::position_of(window));
        let changed = position != self.ctx.window_position;
        self.ctx.set_window_position(position);
        changed && self.ctx.position_read.get()
    }

    /// The width of a character and the distance between lines of the theme's body text, in
    /// logical pixels: what a wheel scrolls by the character and the line.
    fn text_unit(&self) -> (f32, f32) {
        // Already at the text scale.
        let size = self.ctx.theme.font_size;
        let surface = self.surface.as_ref();
        let metrics = surface.map(|s| s.renderer.font_system().metrics(Font::ui(size)));
        let (char, glyphs) = metrics.map_or((size / 2.0, size), |m| {
            (m.cell, (m.ascent + m.descent).ceil())
        });
        (char, wrap::line_advance(glyphs, size))
    }

    /// Tells the interface whether the window is maximized or full screen, which comes with a
    /// resize.
    pub(super) fn sync_maximized(&mut self) {
        let maximized =
            !MOBILE && self.window().is_some_and(|window| platform::is_maximized(window));
        let fullscreen =
            !MOBILE && self.window().is_some_and(|window| platform::is_fullscreen(window));
        self.ctx.set_window_maximized(maximized);
        self.ctx.set_window_fullscreen(fullscreen);
    }

    /// Sends a decoration change to the window. A window that is full screen takes it when it
    /// leaves, as winit restores the style mask as it exits and would drop the change.
    fn apply_decorations(&mut self, window: &WinitWindow) {
        if self.decorations == self.applied_decorations || platform::is_fullscreen(window) {
            return;
        }
        self.applied_decorations = self.decorations;
        #[cfg(windows)]
        if self.options.resizable {
            platform::set_sizing_frame(window, !self.decorations);
        }
        window.set_decorations(self.decorations);
        if let Some(surface) = &mut self.surface {
            surface.renderer.resize();
        }
        if self.options.integrated_title_bar {
            self.sync_insets();
        }
        window.request_redraw();
    }

    /// Whether a press on an edge resizes the window: one without decorations that the user may
    /// resize, not while it fills the screen or a mouse button is held.
    fn resizes_by_edges(&self) -> bool {
        RESIZES_BY_EDGES
            && !self.decorated(self.transparent)
            && self.options.resizable
            && !self.ctx.input.down
            && !self.ctx.input.middle_down
            && (self.window()).is_some_and(|w| w.fullscreen().is_none() && !w.is_maximized())
    }

    /// Follows the pointer at `at` onto and off the edges that resize the window, which show
    /// their own cursor. Returns whether it is on one: the interface then has no pointer.
    fn track_edge(&mut self, at: Option<(f32, f32)>) -> bool {
        let at = at.filter(|_| self.resizes_by_edges());
        let Some(window) = self.window().filter(|_| at.is_some() || self.edge.is_some()).cloned()
        else {
            return false;
        };
        let scale = self.input_scale();
        // The system's frame has the edges of a window that keeps one, but the top.
        let framed = self.has_sizing_frame(self.transparent);
        let edge = at.and_then(|at| {
            let size = window.inner_size().to_logical::<f32>(scale);
            // A button in a title bar keeps all of itself, as the close button its corner.
            edge_at(at, (size.width, size.height))
                .filter(|_| !framed || at.1 < EDGE)
                .filter(|_| !self.ctx.title_bar_widget_at(at.0, at.1))
        });
        if edge != self.edge {
            self.edge = edge;
            match edge {
                Some(edge) => window.set_cursor(winit::window::CursorIcon::from(edge)),
                None => window.set_cursor(winit_cursor(self.cursor)),
            }
        }
        if edge.is_some() && self.ctx.input.pointer.take().is_some() && self.ctx.hover_changed() {
            self.redraw();
        }
        edge.is_some()
    }

    /// Enables the IME for a focused target and places the candidate window.
    pub(super) fn sync_ime(&mut self, output: &FrameOutput, tapped: bool, trace: bool) {
        let Some(window) = self.window().map(Arc::clone) else {
            return;
        };
        let changed = self.ime != Some(output.ime);
        // Focus moved between targets: reset the IME so preedit does not carry over.
        let target = self.ctx.ime.map(|target| target.id);
        let switched = output.ime && !changed && target != self.ime_target;
        self.ime_target = target;
        if switched && !self.ctx.input.preedit.is_empty() {
            self.ctx.input.preedit.clear();
            window.request_redraw();
        }
        // Android: tapping the focused input reopens a keyboard closed by the back key.
        #[cfg(target_os = "android")]
        if tapped && output.ime && !changed {
            platform::android::show_keyboard();
        }
        #[cfg(not(target_os = "android"))]
        let _ = tapped;
        if changed {
            if trace {
                eprintln!("cpui: ime allowed={}", output.ime);
            }
            self.ime = Some(output.ime);
            #[cfg(target_os = "android")]
            {
                self.insets_polled.0 = Instant::now();
            }
            self.ime_area = None;
        }
        if !output.ime {
            self.ctx.input.preedit.clear();
        }
        let zoom = self.ctx.zoom();
        let ime_area = output
            .ime_area
            .map(|a| Rect::new(a.x * zoom, a.y * zoom, a.w * zoom, a.h * zoom));
        let handled = platform::sync_text_field(&window, output.ime, ime_area, switched);
        // The platform stopped handling the IME (for example, CPUI's XIM connection failed):
        // winit may still have it disabled, so sync it again.
        let resumed = std::mem::replace(&mut self.ime_handled, handled) && !handled;
        if handled {
            return;
        }
        if changed || switched || resumed {
            if trace && switched {
                eprintln!("cpui: ime reset");
            }
            if switched {
                window.set_ime_allowed(false);
                self.ime_area = None;
            }
            if resumed {
                self.ime_area = None;
            }
            window.set_ime_allowed(output.ime);
        }
        if let Some(area) = ime_area {
            let sent = Some((area, self.input_scale()));
            if self.ime_area != sent {
                window.set_ime_cursor_area(
                    LogicalPosition::new(area.x, area.y),
                    LogicalSize::new(area.w, area.h),
                );
                platform::place_ime_composition(&window, area);
                self.ime_area = sent;
            }
            // Place the composition window on every frame that the IME is active: a keyboard
            // layout switch does not change `ime_area`, so the cache above would skip it.
            platform::place_ime_composition(&window, area);
        }
    }

    /// Applies the mobile safe area and integrated title-bar insets, returning whether they
    /// changed.
    pub(super) fn sync_insets(&mut self) -> bool {
        let Some(window) = self.window().cloned() else {
            return false;
        };
        let mut changed = false;
        let zoom = self.ctx.zoom();
        if self.options.integrated_title_bar {
            let bar = if self.integrated() {
                platform::title_bar_insets(&window)
            } else {
                Default::default()
            };
            let bar = if zoom != 1.0 {
                crate::window::TitleBarInsets::new(
                    bar.left / zoom,
                    bar.right / zoom,
                    bar.height / zoom,
                )
            } else {
                bar
            };
            if self.ctx.title_bar_insets != bar {
                self.ctx.set_title_bar_insets(bar);
                changed = true;
            }
        }
        if !MOBILE {
            return changed;
        }
        let scale = self.input_scale();
        let px = |v: i64| (v.max(0) as f64 / scale) as f32;
        #[cfg(target_os = "android")]
        let sides = platform::android::insets().map(|s| s.map(i64::from));
        #[cfg(not(target_os = "android"))]
        let sides = (window.inner_position().ok()).zip(window.outer_position().ok()).map(
            |(inner, outer)| {
                let (size, full) = (window.inner_size(), window.outer_size());
                let (left, top) = (i64::from(inner.x - outer.x), i64::from(inner.y - outer.y));
                let right = i64::from(full.width) - i64::from(size.width) - left;
                let bottom = i64::from(full.height) - i64::from(size.height) - top;
                [left, top, right, bottom]
            },
        );
        let Some([left, top, right, bottom]) = sides else {
            return changed;
        };
        let insets = crate::style::Edges {
            left: px(left),
            right: px(right),
            top: px(top),
            bottom: px(bottom),
        };
        if self.ctx.insets != insets {
            self.ctx.set_insets(insets);
            changed = true;
        }
        changed
    }

    pub(super) fn access_event(&mut self, event: accesskit_winit::WindowEvent, trace: bool) {
        match event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                if trace {
                    eprintln!("cpui: access tree requested");
                }
                self.redraw();
            }
            accesskit_winit::WindowEvent::ActionRequested(request) => {
                let (action, node) = (request.action, request.target_node);
                let supported = self.ctx.accessibility_action(request);
                if trace {
                    eprintln!("cpui: access {action:?} on {node:?}, supported={supported}");
                }
                if supported {
                    self.touched = true;
                    self.redraw();
                }
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => {
                if trace {
                    eprintln!("cpui: access deactivated");
                }
            }
        }
    }

    /// A scroll of `x` and `y`, which Shift turns horizontal.
    fn turned(&self, x: f32, y: f32) -> (f32, f32) {
        if self.modifiers.shift_key() && x == 0.0 {
            (y, 0.0)
        } else {
            (x, y)
        }
    }

    /// Adds what a touchpad did since the last frame to the input, where the system follows its
    /// gestures itself: a pan scrolls, and a pinch zooms about the pointer.
    pub(super) fn read_touchpad(&mut self) {
        let motion = (self.surface.as_ref()).and_then(|s| s.native.touchpad_motion());
        let Some(motion) = motion else {
            return;
        };
        let scale = self.input_scale() as f32;
        let (x, y) = self.turned(-motion.pan.0 / scale, -motion.pan.1 / scale);
        let input = &mut self.ctx.input;
        input.scroll_began |= motion.began;
        input.scroll_ended |= motion.ended;
        if (x, y) != (0.0, 0.0) {
            input.scroll_x += x;
            input.scroll += y;
            input.scroll_at.get_or_insert(Instant::now());
        }
        if motion.zoom != 1.0
            && let Some(at) = input.pointer
        {
            input.pinch_by(motion.zoom, at);
        }
    }

    /// Adds what other programs dragged over the window or dropped on it since the last frame to
    /// the input, where the window takes drops itself (Windows and macOS). Where the pointer is
    /// while they are over, and where they dropped, is the pointer's place.
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn read_drops(&mut self) {
        let drops = (self.surface.as_ref()).and_then(|s| s.native.take_drops());
        let Some(drops) = drops else {
            return;
        };
        let input = &mut self.ctx.input;
        let (hover, was_over) = (drops.hover, input.file_hover || input.text_hover);
        input.file_hover = hover.is_some_and(|h| h.kinds.files);
        input.text_hover = hover.is_some_and(|h| h.kinds.text);
        match hover.map(|h| h.at).or(drops.at) {
            Some(at) => input.pointer = Some(at),
            // What was over the window has left, and the pointer with it.
            None if was_over => input.pointer = None,
            None => {}
        }
        if !drops.files.is_empty() || drops.text.is_some() {
            input.dropped.extend(drops.files);
            input.dropped_text = drops.text;
            self.touched = true;
        }
    }

    pub(super) fn input(&mut self, event: WindowEvent, trace: bool) {
        let scale = self.input_scale();
        match event {
            WindowEvent::Resized(_) => self.resized(),
            WindowEvent::ScaleFactorChanged { .. } => {
                // The screens changed, or the window went to another.
                self.ctx.monitors.take();
                self.rescaled = true;
                self.resized();
            }
            WindowEvent::Moved(_) => {
                // An app that keeps the position sees the new one, and one that reads the screens
                // the window's new screen; others draw nothing.
                let screen = self.window().and_then(|w| w.current_monitor());
                let screen = screen.map(|monitor| screens::bounds(&monitor));
                let crossed = std::mem::replace(&mut self.screen, screen) != screen;
                let read = crossed && self.ctx.monitors.get().is_some();
                if self.sync_position() || read {
                    self.redraw();
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let p = position.to_logical::<f32>(scale);
                if self.track_edge(Some((p.x, p.y))) {
                    return;
                }
                self.ctx.input.pointer = Some((p.x, p.y));
                self.ctx.pointer_outside = false;
                // A mouse moved after a touch hovers again.
                let was_touch = std::mem::take(&mut self.ctx.input.touch);
                if was_touch || self.ctx.pointer_moved() {
                    self.redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.track_edge(None);
                self.ctx.pointer_left();
                if self.ctx.hover_changed() || self.ctx.is_dragging() {
                    self.redraw();
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                // The system resizes the window and keeps the release.
                if let Some(edge) = self.edge {
                    if state == ElementState::Pressed
                        && let Some(window) = self.window()
                    {
                        let _ = window.drag_resize_window(edge);
                    }
                    return;
                }
                let input = &mut self.ctx.input;
                input.touch = false;
                match state {
                    ElementState::Pressed => (input.pressed, input.down) = (true, true),
                    ElementState::Released => (input.released, input.down) = (true, false),
                }
                self.touched = true;
                self.redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                (self.ctx.input.secondary, self.ctx.input.touch) = (true, false);
                if trace {
                    eprintln!("cpui: secondary press at {:?}", self.ctx.input.pointer);
                }
                self.touched = true;
                self.redraw();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Middle,
                ..
            } => {
                if state == ElementState::Pressed {
                    self.track_edge(None);
                }
                let input = &mut self.ctx.input;
                input.touch = false;
                match state {
                    ElementState::Pressed => {
                        (input.middle_pressed, input.middle_down) = (true, true);
                    }
                    ElementState::Released => {
                        (input.middle_released, input.middle_down) = (true, false);
                    }
                }
                self.touched = true;
                self.redraw();
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: button @ (MouseButton::Back | MouseButton::Forward),
                ..
            } => {
                let input = &mut self.ctx.input;
                match button {
                    MouseButton::Back => input.back = true,
                    _ => input.forward = true,
                }
                input.touch = false;
                self.touched = true;
                self.redraw();
            }
            WindowEvent::Touch(touch) => {
                let p = touch.location.to_logical::<f32>(scale);
                let (id, at) = (touch.id, (p.x, p.y));
                self.ctx.input.touch = true;
                match touch.phase {
                    TouchPhase::Started => self.touch.start(id, at, Instant::now(), &mut self.ctx),
                    TouchPhase::Moved => self.touch.moved(id, at, &mut self.ctx.input),
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        let cancelled = touch.phase == TouchPhase::Cancelled;
                        let now = Instant::now();
                        self.lifted |= self.touch.end(id, at, cancelled, now, &mut self.ctx);
                    }
                }
                self.touched = true;
                self.redraw();
            }
            WindowEvent::PinchGesture { delta, .. } => {
                // Reported for macOS trackpads; elsewhere pinches come as touches, from
                // `read_touchpad`, or as Control with the wheel.
                if let Some(at) = self.ctx.input.pointer {
                    self.ctx.input.pinch_by(1.0 + delta as f32, at);
                    self.redraw();
                }
            }
            WindowEvent::MouseWheel { delta, phase, .. } => {
                let (x, y) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        // A page keeps an eighth of the last in view, as browsers do.
                        let size = self.window().map(|w| w.inner_size().to_logical::<f32>(scale));
                        let size = size.map_or((0.0, 0.0), |s| (s.width, s.height));
                        let page = (size.0 * 0.875, size.1 * 0.875);
                        let (char, line) = self.text_unit();
                        let (across, down) = platform::wheel_step(char, line, page);
                        (-x * across, -y * down)
                    }
                    MouseScrollDelta::PixelDelta(p) => {
                        let p = p.to_logical::<f32>(scale);
                        (-p.x, -p.y)
                    }
                };
                let (x, y) = self.turned(x, y);
                // A finger touching a trackpad starts a gesture, where the platform tells; the
                // momentum that starts as it lifts goes on with it.
                let now = Instant::now();
                let handoff = phase == TouchPhase::Started
                    && (self.wheel_ended)
                        .is_some_and(|at| now.saturating_duration_since(at) < MOMENTUM_HANDOFF);
                self.ctx.input.scroll_began |= phase == TouchPhase::Started && !handoff;
                self.ctx.input.scroll_ended |=
                    matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled);
                if phase == TouchPhase::Ended {
                    self.wheel_ended = Some(now);
                }
                self.ctx.input.scroll_at.get_or_insert(now);
                self.ctx.input.scroll_x += x;
                self.ctx.input.scroll += y;
                self.ctx.input.scroll_notches |= matches!(
                    delta,
                    MouseScrollDelta::LineDelta(x, y) if platform::wheel_notches(x, y)
                );
                self.ctx.input.wheel_control |= platform::wheel_control();
                self.redraw();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                let command = match platform::apple_keys() {
                    true => self.modifiers.super_key(),
                    false => self.modifiers.control_key(),
                };
                let held = (
                    self.modifiers.shift_key(),
                    self.modifiers.control_key(),
                    self.modifiers.alt_key(),
                    self.modifiers.super_key(),
                    command,
                );
                // What is shown may follow them, such as a hint while Shift is held.
                let input = &mut self.ctx.input;
                if (input.shift, input.ctrl, input.alt, input.meta, input.command) != held {
                    (input.shift, input.ctrl, input.alt, input.meta, input.command) = held;
                    self.redraw();
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                let event = platform::key_event(event);
                // The input method CPUI owns (X11) sees the key first and may consume it.
                if !is_synthetic
                    && let Some(window) = self.window().cloned()
                    && platform::ime_key(&window, event.state == ElementState::Pressed)
                {
                    self.touched = true;
                    self.redraw();
                    return;
                }
                // Alt + Space shows the window menu, which winit keeps from the system (Windows).
                let space = winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::Space);
                let window_menu = cfg!(windows)
                    && self.modifiers == ModifiersState::ALT
                    && event.physical_key == space;
                if window_menu && event.state == ElementState::Pressed {
                    if let Some(window) = self.window() {
                        platform::show_window_menu(window, (0.0, 0.0));
                    }
                    return;
                }
                // On gaining focus winit reports keys still held as presses (Windows, X11), before
                // their modifiers: the Enter that closed a file dialog would act again, and the W
                // of the Ctrl + W that closed another window would be typed.
                if event.state == ElementState::Pressed && !is_synthetic {
                    self.key(&event);
                    self.touched = true;
                    self.redraw();
                }
            }
            WindowEvent::Ime(ime) => {
                match ime {
                    Ime::Preedit(text, cursor) => {
                        (self.ctx.input.preedit, self.ctx.input.preedit_cursor) = (text, cursor);
                    }
                    Ime::Commit(text) => {
                        self.ctx.input.preedit.clear();
                        self.ctx.input.text.push_str(&text);
                        self.touched = true;
                    }
                    Ime::Disabled => self.ctx.input.preedit.clear(),
                    // The IME starts, for a composition or on focus: place the candidates again,
                    // as another window may have moved them.
                    Ime::Enabled => self.ime_area = None,
                }
                self.redraw();
            }
            WindowEvent::Focused(focused) => {
                // winit 0.30 on macOS may send `Focused(true)` before the queued creation-time
                // `Focused(false)` and no `true` after it: ask the window instead.
                #[cfg(target_os = "macos")]
                let focused = self.window().map_or(focused, |window| window.has_focus());
                self.attention.focus(focused);
                // Screens may have changed unannounced, as on Wayland, while it was in the back.
                self.ctx.monitors.take();
                if focused != self.ctx.window_focused {
                    // Losing it drops a press or drag the window may never see the end of.
                    self.ctx.set_window_focused(focused);
                    self.redraw();
                }
                if let Some(window) = self.window().cloned() {
                    platform::ime_focus(&window, focused);
                }
                // Activated while a file dialog is open (taskbar, Alt+Tab): raise the dialog.
                #[cfg(windows)]
                if focused && let Some(window) = self.window() {
                    platform::raise_file_dialog(window);
                }
                if let Some(surface) = &mut self.surface {
                    surface.renderer.set_foreground(focused);
                }
                // The text size is changed in the Settings app, so it is read again on return.
                #[cfg(any(target_os = "ios", target_os = "android"))]
                if focused && let Some(window) = self.window() {
                    let scale = platform::text_scale(window);
                    self.ctx.set_system_text_scale(scale);
                    self.redraw();
                }
                // On Windows all windows of a thread share one input context: place the
                // candidates again, as another window may have moved them.
                if focused && self.ime_area.take().is_some() {
                    self.redraw();
                }
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                if let Some(surface) = &mut self.surface {
                    if occluded {
                        surface.native.set_animating(false);
                    }
                    surface.renderer.set_occluded(occluded || !self.visible);
                }
                if !occluded {
                    self.redraw();
                }
            }
            WindowEvent::HoveredFile(_) => {
                self.ctx.input.file_hover = true;
                self.redraw();
            }
            WindowEvent::HoveredFileCancelled => {
                self.ctx.input.file_hover = false;
                self.redraw();
            }
            WindowEvent::DroppedFile(path) => {
                self.ctx.input.file_hover = false;
                self.ctx.input.dropped.push(path);
                self.touched = true;
                self.redraw();
            }
            WindowEvent::ThemeChanged(theme) => {
                self.ctx.set_system_dark(theme == WinitTheme::Dark);
                self.redraw();
            }
            _ => {}
        }
    }

    pub(super) fn key(&mut self, event: &winit::event::KeyEvent) {
        let modifiers = self.modifiers;
        let input = &mut self.ctx.input;
        match event.logical_key {
            WinitKey::Named(NamedKey::BrowserBack) => input.back = true,
            WinitKey::Named(NamedKey::BrowserForward) => input.forward = true,
            _ => {}
        }
        let command = modifiers.control_key() || modifiers.super_key();
        let code = match &event.logical_key {
            WinitKey::Named(named) => named_key(*named).map(KeyCode::Named),
            WinitKey::Character(_) => platform::shortcut_key(event)
                .map(|c| KeyCode::Char(platform::shortcut_char(c, event.physical_key, command)))
                .or_else(|| {
                    command
                        .then(|| platform::physical_shortcut_char(event.physical_key))
                        .flatten()
                        .map(KeyCode::Char)
                }),
            WinitKey::Unidentified(_) | WinitKey::Dead(_) if command => {
                platform::physical_shortcut_char(event.physical_key).map(KeyCode::Char)
            }
            _ => None,
        };
        if let Some(key) = code {
            let shortcut = Shortcut {
                mods: platform::mods(modifiers),
                key,
            };
            input.push_shortcut(shortcut);
            if shortcut.pastes() {
                if let Some(text) = platform::clipboard_text() {
                    input.text.push_str(&text);
                }
                return;
            }
            if shortcut.editing().is_some() {
                return;
            }
        }
        if code.is_none_or(|code| matches!(code, KeyCode::Char(_)))
            && !(modifiers.control_key() || modifiers.super_key())
            && let Some(text) = &event.text
            && !text.chars().any(char::is_control)
        {
            // IME composed text arrives through `Ime::Commit`.
            input.text.push_str(text);
        }
    }

    /// Runs due timed work and returns the next wake time.
    pub(super) fn poll(&mut self, now: Instant) -> Option<Instant> {
        let mut wake: Option<Instant> = None;
        let mut at = |time: Instant| wake = Some(wake.map_or(time, |w: Instant| w.min(time)));
        // Release idle presentation buffers without waiting for a frame.
        if let Some(surface) = &mut self.surface
            && let Some(time) = surface.renderer.purgeable_at()
        {
            if now >= time {
                surface.renderer.make_idle_purgeable();
            } else {
                at(time);
            }
        }
        // A hidden, occluded, or minimized window draws nothing, so it needs no timer for it.
        if !self.visible || self.occluded || self.minimized {
            return wake;
        }
        // The Android IME delivers text from the UI thread.
        #[cfg(target_os = "android")]
        if platform::android::text_pending() {
            self.redraw();
        }
        // `CpuiActivity` pushes the insets, such as when the keyboard shows or hides.
        #[cfg(target_os = "android")]
        if platform::android::take_insets_changed() && self.sync_insets() {
            self.redraw();
        }
        // A resting finger, a long press and the end of a tap.
        let (changed, check) = self.touch.poll(now, &mut self.ctx);
        if changed {
            self.redraw();
        }
        if let Some(time) = check {
            at(time);
        }
        // Without `CpuiActivity`, Android does not report keyboard show or hide: poll the insets
        // while an input is focused and briefly after.
        #[cfg(target_os = "android")]
        if !platform::android::cpui_activity() {
            let (changed, polled) = self.insets_polled;
            if self.ime == Some(true) || now < changed + INSETS_SETTLE {
                let next = polled + INSETS_POLL;
                if now >= next {
                    self.insets_polled.1 = now;
                    if self.sync_insets() {
                        self.redraw();
                    }
                    at(now + INSETS_POLL);
                } else {
                    at(next);
                }
            }
        }
        let mut timer_due = self.wake.take_if(|time| now >= *time).is_some();
        if let Some(time) = self.wake {
            at(time);
        }
        // A browser draws a requested redraw with its next frame, in step with the display; a
        // timer there would only add its wait to the frame's.
        #[cfg(target_arch = "wasm32")]
        if self.animating {
            self.redraw();
            return wake;
        }
        // Without a display link, animate on a timer at the refresh rate. Not while minimized:
        // frames are skipped then, so the timer would only ask for frames that draw nothing.
        if self.animating && !self.minimized && !self.has_frame_clock() {
            let rate = (self.window())
                .and_then(|w| w.current_monitor())
                .and_then(|m| m.refresh_rate_millihertz());
            let next = self.last_frame + frame_interval(rate);
            if now >= next {
                timer_due = true;
            } else {
                at(next);
            }
        }
        if timer_due {
            #[cfg(windows)]
            if let Some(surface) = &self.surface {
                surface.native.clock.request_frame(&surface.window);
            }
            #[cfg(not(windows))]
            self.redraw();
        }
        wake
    }
}

/// Where a window of `size` goes to be in the middle of `area`, with its top left corner kept in
/// `within` and as much of the rest as fits.
fn middle(area: Rect, (w, h): (f32, f32), within: Rect) -> (f32, f32) {
    let x = (area.x + (area.w - w) / 2.0).min(within.right() - w).max(within.x);
    let y = (area.y + (area.h - h) / 2.0).min(within.bottom() - h).max(within.y);
    (x, y)
}

/// A late answer can arrive after another window took the same name and opened the same dialog.
fn finish_file_dialog(pending: &mut Option<Arc<Id>>, request: &Arc<Id>) -> Option<Id> {
    pending.take_if(|current| Arc::ptr_eq(current, request)).map(|id| *id)
}

/// Time between frames at a refresh rate in millihertz. Windows reports 0 or 1 Hz for the
/// hardware default and Wayland 0 for an unknown rate: use 60 Hz below 20 Hz.
fn frame_interval(millihertz: Option<u32>) -> Duration {
    let rate = millihertz.filter(|&mhz| mhz >= 20_000).unwrap_or(60_000);
    Duration::from_micros(1_000_000_000 / u64::from(rate))
}

fn named_key(key: NamedKey) -> Option<Key> {
    Some(match key {
        NamedKey::Backspace => Key::Backspace,
        NamedKey::Delete => Key::Delete,
        NamedKey::Insert => Key::Insert,
        NamedKey::ArrowLeft => Key::Left,
        NamedKey::ArrowRight => Key::Right,
        NamedKey::ArrowUp => Key::Up,
        NamedKey::ArrowDown => Key::Down,
        NamedKey::Home => Key::Home,
        NamedKey::End => Key::End,
        NamedKey::Enter => Key::Enter,
        NamedKey::Tab => Key::Tab,
        NamedKey::Space => Key::Space,
        NamedKey::Escape => Key::Escape,
        NamedKey::PageUp => Key::PageUp,
        NamedKey::PageDown => Key::PageDown,
        NamedKey::F1 => Key::F1,
        NamedKey::F2 => Key::F2,
        NamedKey::F3 => Key::F3,
        NamedKey::F4 => Key::F4,
        NamedKey::F5 => Key::F5,
        NamedKey::F6 => Key::F6,
        NamedKey::F7 => Key::F7,
        NamedKey::F8 => Key::F8,
        NamedKey::F9 => Key::F9,
        NamedKey::F10 => Key::F10,
        NamedKey::F11 => Key::F11,
        NamedKey::F12 => Key::F12,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decorations_change_only_when_the_setting_changes() {
        assert_eq!(decoration_change(true, None, false), None);
        for current in [true, false] {
            assert_eq!(decoration_change(current, Some(current), false), None);
            let supported = !MOBILE && !cfg!(target_arch = "wasm32");
            assert_eq!(
                decoration_change(current, Some(!current), false),
                supported.then_some(!current)
            );
            assert_eq!(
                decoration_change(current, Some(!current), true),
                (supported && !cfg!(windows)).then_some(!current)
            );
        }
    }

    #[test]
    fn an_old_dialog_cannot_consume_a_new_request_with_the_same_id() {
        let id = Id::ROOT.with("open");
        let old = Arc::new(id);
        let current = Arc::new(id);
        let mut pending = Some(Arc::clone(&current));
        assert_eq!(finish_file_dialog(&mut pending, &old), None);
        assert_eq!(finish_file_dialog(&mut pending, &current), Some(id));
        assert_eq!(finish_file_dialog(&mut pending, &current), None);
    }

    #[test]
    fn asking_for_attention_every_frame_asks_once_until_the_window_is_focused() {
        let mut asked = Asked::default();
        let (critical, passing) = (Some(Attention::Critical), Some(Attention::Informational));
        assert_eq!(asked.ask(critical), Some(critical));
        assert_eq!(asked.ask(critical), None, "not restarted");
        assert_eq!(asked.ask(passing), Some(passing));
        asked.focus(true);
        assert_eq!(asked.ask(passing), None, "a focused window does not ask");
        asked.focus(false);
        assert_eq!(asked.ask(passing), Some(passing), "focus ended it");
        assert_eq!(asked.ask(None), Some(None));
        assert_eq!(asked.ask(None), None);
    }

    #[test]
    fn the_edges_of_a_window_resize_by_the_nearest_edge_or_corner() {
        use ResizeDirection as To;
        let at = |x, y| edge_at((x, y), (400.0, 300.0));
        assert_eq!(at(200.0, 150.0), None);
        assert_eq!(at(200.0, EDGE), None, "just inside the top edge");
        assert_eq!(at(200.0, 2.0), Some(To::North));
        assert_eq!(at(398.0, 150.0), Some(To::East));
        // A corner reaches along both edges.
        assert_eq!(at(2.0, 10.0), Some(To::NorthWest));
        assert_eq!(at(390.0, 298.0), Some(To::SouthEast));
        assert_eq!(at(-1.0, 150.0), None, "outside the window");
    }

    #[test]
    fn a_centered_window_stays_on_the_screen() {
        let screen = Rect::new(0.0, 0.0, 1600.0, 1000.0);
        assert_eq!(middle(screen, (800.0, 600.0), screen), (400.0, 200.0));
        // Over a parent near the right edge, and larger than the screen.
        let parent = Rect::new(1300.0, 100.0, 300.0, 200.0);
        assert_eq!(middle(parent, (400.0, 300.0), screen), (1200.0, 50.0));
        assert_eq!(middle(screen, (2000.0, 1200.0), screen), (0.0, 0.0));
    }

    #[test]
    fn frame_interval_falls_back_for_unknown_rates() {
        let sixty = Duration::from_micros(16_666);
        for rate in [None, Some(0), Some(1), Some(1_000)] {
            assert_eq!(frame_interval(rate), sixty);
        }
        assert_eq!(frame_interval(Some(120_000)), Duration::from_micros(8_333));
    }
}
