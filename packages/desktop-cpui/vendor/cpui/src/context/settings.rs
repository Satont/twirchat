//! Interface settings: theme, appearance, locale, insets, keymap, waker and windows.

use std::sync::Arc;

use cpui_render::TextAntialias;

use super::Context;
use crate::action::Keymap;
use crate::app::{Appearance, TextScale, Waker};
use crate::locale::Locale;
use crate::motion::MotionEffect;
use crate::theme::{TEXT_SCALES, Theme};
use crate::window::Window;

impl Context {
    /// Returns the current theme.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme};
    ///
    /// let ctx = Context::new(Theme::light());
    /// assert_eq!(ctx.theme().accent, Theme::light().accent);
    /// ```
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Replaces the theme with `theme` for both light and dark appearance.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_theme(Theme::dark());
    /// assert!(ctx.theme().is_dark());
    /// ```
    pub fn set_theme(&mut self, theme: Theme) {
        self.set_themes(theme, theme);
    }

    /// Sets the light and dark themes. The appearance picks one of them.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_themes(Theme::light(), Theme::dark());
    /// ctx.set_system_dark(true);
    /// assert!(ctx.theme().is_dark());
    /// ```
    pub fn set_themes(&mut self, light: Theme, dark: Theme) {
        // Kept at a text scale of 1, the window's applied when shown.
        self.themes = [light, dark].map(|theme| theme.with_text_scale(1.0));
        self.resolve_theme();
    }

    /// Sets the window of this interface and the application's open windows.
    ///
    /// New interface state belongs to [`Window::MAIN`], the only window open.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme, Window};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// let settings = Window::named("settings");
    /// ctx.set_windows(settings, &[Window::MAIN, settings]);
    /// ```
    pub fn set_windows(&mut self, window: Window, open: &[Window]) {
        self.window = window;
        self.windows.clear();
        self.windows.extend_from_slice(open);
    }

    /// Sets the text the framework shows by itself. See [`Locale`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Locale, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_locale(Locale::zh_cn());
    /// assert_eq!(ctx.locale().cancel, "取消");
    /// ```
    pub fn set_locale(&mut self, locale: Locale) {
        self.settle |= locale != self.locale;
        self.locale = locale;
    }

    /// Returns the text the framework shows by itself.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Locale, Theme};
    ///
    /// let ctx = Context::new(Theme::light());
    /// assert_eq!(ctx.locale(), Locale::en());
    /// ```
    pub fn locale(&self) -> Locale {
        self.locale
    }

    /// Returns the interface zoom factor (1.0 for none).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme};
    ///
    /// let ctx = Context::new(Theme::light());
    /// assert_eq!(ctx.zoom(), 1.0);
    /// ```
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Sets the interface zoom factor (1.0 for none), scaling everything drawn: from 0.5 to 3, as
    /// the text size is, and 1 when not finite. Positions in [`Input`](crate::Input), such as the
    /// pointer, are in the zoomed interface's logical pixels: a host divides its own by the zoom.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_zoom(1.5);
    /// assert_eq!(ctx.zoom(), 1.5);
    /// ```
    pub fn set_zoom(&mut self, zoom: f32) {
        let zoom = zoom_within(zoom);
        if zoom != self.zoom {
            self.zoom = zoom;
            self.settle = true;
        }
    }

    pub(crate) fn themes(&self) -> (Theme, Theme) {
        (self.themes[0], self.themes[1])
    }

    /// Returns the current appearance setting.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Appearance, Context, Theme};
    ///
    /// let ctx = Context::new(Theme::light());
    /// assert_eq!(ctx.appearance(), Appearance::System);
    /// ```
    pub fn appearance(&self) -> Appearance {
        self.appearance
    }

    /// Sets the appearance: always light, always dark, or following the system.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Appearance, Context, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_themes(Theme::light(), Theme::dark());
    /// ctx.set_appearance(Appearance::Dark);
    /// assert!(ctx.theme().is_dark());
    /// ```
    pub fn set_appearance(&mut self, appearance: Appearance) {
        self.appearance = appearance;
        self.resolve_theme();
    }

    /// Returns the text size setting.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, TextScale, Theme};
    ///
    /// let ctx = Context::new(Theme::light());
    /// assert_eq!(ctx.text_scale(), TextScale::System);
    /// ```
    pub fn text_scale(&self) -> TextScale {
        self.text_scale
    }

    /// Sets the text size: the system's, as by default, or a fixed scale. The themes' text is
    /// scaled by it, as [`Theme::with_text_scale`] scales it.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, TextScale, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light().with_font_size(14));
    /// ctx.set_text_scale(TextScale::Fixed(1.5));
    /// assert_eq!(ctx.theme().font_size, 21.0);
    /// ```
    pub fn set_text_scale(&mut self, scale: TextScale) {
        self.text_scale = scale;
        self.resolve_theme();
    }

    /// Sets the system's text size, as a scale where 1 gives the platform's sizes. It applies
    /// when the text size follows the system. A window reads it from the platform; an
    /// [`Offscreen`](crate::Offscreen) target's stays 1 until this is called.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light().with_font_size(14));
    /// // Windows' text size at 150%.
    /// ctx.set_system_text_scale(1.5);
    /// assert_eq!(ctx.theme().font_size, 21.0);
    /// assert_eq!(ctx.theme().text_scale, 1.5);
    /// ```
    pub fn set_system_text_scale(&mut self, scale: f32) {
        self.system_text_scale = scale;
        self.resolve_theme();
    }

    /// The text scale the themes are shown at.
    pub(crate) fn text_scale_now(&self) -> f32 {
        match self.text_scale {
            TextScale::System => self.system_text_scale,
            TextScale::Fixed(scale) => scale,
        }
    }

    /// Sets how text is antialiased. A window follows the system until this is called.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, TextAntialias, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// // Grayscale whatever the system's settings.
    /// ctx.set_text_antialias(TextAntialias::Grayscale);
    /// ```
    pub fn set_text_antialias(&mut self, antialias: TextAntialias) {
        self.text_antialias = Some(antialias);
    }

    /// Sets whether the system currently uses a dark appearance.
    ///
    /// It applies when the appearance follows the system.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Appearance, Context, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_themes(Theme::light(), Theme::dark());
    /// ctx.set_system_dark(true);
    /// assert!(ctx.theme().is_dark());
    /// // A fixed light appearance does not follow the system.
    /// ctx.set_appearance(Appearance::Light);
    /// assert!(!ctx.theme().is_dark());
    /// ```
    pub fn set_system_dark(&mut self, dark: bool) {
        self.system_dark = dark;
        self.resolve_theme();
    }

    /// A change during a build triggers another pass.
    pub(super) fn resolve_theme(&mut self) {
        let dark = match self.appearance {
            Appearance::System => self.system_dark,
            Appearance::Light => false,
            Appearance::Dark => true,
        };
        let theme = self.themes[usize::from(dark)].with_text_scale(self.text_scale_now());
        // Within a scoped theme, the app's theme waits for the scope to end.
        let shown = self.app_theme.unwrap_or(self.theme);
        // Already there, or on the way.
        let heading = self.theme_fade.map_or(shown, |(_, to, _)| to);
        if theme == heading {
            return;
        }
        self.settle = true;
        // Once something is on screen, colors fade from what it shows; sizes change at once.
        let recolored = theme.blend(&shown, 0.0) != shown;
        let fades = theme.motion_enabled(MotionEffect::Feedback)
            && self.painted_with.is_some()
            && recolored;
        self.theme_fade = fades.then_some((shown, theme, 0.0));
        let next = if fades {
            shown.blend(&theme, 0.0)
        } else {
            theme
        };
        match &mut self.app_theme {
            Some(app) => *app = next,
            None => self.theme = next,
        }
    }

    /// Moves a theme fade on by the frame's time, over twice the theme's motion.
    pub(super) fn fade_theme(&mut self) {
        let Some((from, to, done)) = &mut self.theme_fade else {
            return;
        };
        *done += self.dt / (2.0 * to.motion);
        if *done >= 1.0 || !to.motion_enabled(MotionEffect::Feedback) {
            self.theme = *to;
            self.theme_fade = None;
        } else {
            // Fast at first, settling at the end, as other transitions.
            let eased = 1.0 - (1.0 - *done) * (1.0 - *done);
            self.theme = from.blend(to, eased);
        }
    }

    /// Sets the clear insets at the window edges in logical pixels, such as a safe area.
    ///
    /// The background still fills the window.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Edges, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_insets(Edges {
    ///     top: 44.0,
    ///     bottom: 34.0,
    ///     ..Edges::default()
    /// });
    /// ```
    pub fn set_insets(&mut self, insets: crate::style::Edges) {
        self.reveal_focus |= insets != self.insets && self.focus.is_some();
        self.insets = insets;
    }

    /// Sets where the window buttons of an integrated title bar are, in logical pixels, for
    /// [`Ui::title_bar_insets`](crate::Ui::title_bar_insets). Update it when the window resizes
    /// or enters full screen.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme, TitleBarInsets};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_title_bar_insets(TitleBarInsets::new(78.0, 0.0, 28.0));
    /// ```
    pub fn set_title_bar_insets(&mut self, insets: crate::window::TitleBarInsets) {
        self.title_bar_insets = insets;
    }

    /// Sets where the window is on the screen, which
    /// [`Ui::window_position`](crate::Ui::window_position) returns: its top left corner in logical
    /// pixels, or `None` if unknown. A host sets it when the window opens and whenever it moves.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_window_position(Some((120.0, 80.0)));
    /// ```
    pub fn set_window_position(&mut self, position: Option<(f32, f32)>) {
        self.window_position = position;
    }

    /// Sets whether the window is maximized, which
    /// [`Ui::window_maximized`](crate::Ui::window_maximized) returns; `false` until set. A host
    /// sets it when the window opens and whenever it resizes.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_window_maximized(true);
    /// ```
    pub fn set_window_maximized(&mut self, maximized: bool) {
        self.window_maximized = maximized;
    }

    /// Sets whether the window is full screen, which
    /// [`Ui::window_fullscreen`](crate::Ui::window_fullscreen) returns; `false` until set. A host
    /// sets it when the window opens and whenever it resizes.
    pub fn set_window_fullscreen(&mut self, fullscreen: bool) {
        self.window_fullscreen = fullscreen;
    }

    /// Sets whether the window has the keyboard, which
    /// [`Ui::window_focused`](crate::Ui::window_focused) returns; `true` until set. A host sets
    /// it when the window opens and whenever it gains or loses focus. A window in the back sees
    /// no release, so losing focus drops the press and drag it may have gone on with.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Theme};
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_window_focused(false);
    /// ```
    pub fn set_window_focused(&mut self, focused: bool) {
        self.window_focused = focused;
        if !focused {
            self.cancel_pointer();
        }
    }

    /// Returns the application's keymap. See [`Keymap`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Keymap, Theme};
    ///
    /// let ctx = Context::new(Theme::light());
    /// assert_eq!(ctx.keymap(), &Keymap::new());
    /// ```
    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    /// Replaces the keymap. See [`Ui::set_keymap`](crate::Ui::set_keymap).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Context, Keymap, Theme};
    ///
    /// cpui::actions! {
    ///     enum Command {
    ///         Save = "save",
    ///     }
    /// }
    ///
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_keymap(Keymap::new().bind("mod-s", Command::Save));
    /// assert_eq!(ctx.keymap().keys(Command::Save).count(), 1);
    /// ```
    pub fn set_keymap(&mut self, keymap: Keymap) {
        if *self.keymap != keymap {
            self.keymap = Arc::new(keymap);
            self.settle = true;
        }
    }

    pub(crate) fn shared_keymap(&self) -> &Arc<Keymap> {
        &self.keymap
    }

    /// Takes another window's keymap.
    pub(crate) fn share_keymap(&mut self, keymap: Arc<Keymap>) {
        self.keymap = keymap;
    }

    /// Sets how other threads request a redraw.
    ///
    /// The window layer connects it to the event loop.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::sync::Arc;
    /// use std::sync::atomic::{AtomicBool, Ordering};
    ///
    /// use cpui::{Context, Theme, Waker};
    ///
    /// let woken = Arc::new(AtomicBool::new(false));
    /// let flag = Arc::clone(&woken);
    /// let mut ctx = Context::new(Theme::light());
    /// ctx.set_waker(Waker::new(move || flag.store(true, Ordering::Relaxed)));
    /// ```
    pub fn set_waker(&mut self, waker: Waker) {
        self.waker = waker;
    }
}

/// The zoom kept within the range the text size has: 1 when not finite.
pub(crate) fn zoom_within(zoom: f32) -> f32 {
    match zoom.is_finite() {
        true => zoom.clamp(TEXT_SCALES.0, TEXT_SCALES.1),
        false => 1.0,
    }
}
