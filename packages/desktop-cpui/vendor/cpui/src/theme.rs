//! Design tokens.

use cpui_render::Color;

use crate::motion::{MotionEffect, MotionEffects};
use crate::style::Length;

/// Design tokens.
///
/// New fields may be added: end struct literals with `..Theme::light()` or `..Theme::dark()`.
///
/// # Examples
///
/// ```
/// use cpui::{Color, Theme};
///
/// let theme = Theme {
///     radius: 8.0,
///     ..Theme::light()
///         .with_accent(Color::hex(0x16a34a))
///         .with_font_size(15.0)
/// };
/// assert_eq!(theme.spacing, Theme::light().spacing);
/// assert!(!theme.is_dark());
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// Window background.
    pub background: Color,
    /// Body text.
    pub foreground: Color,
    /// Cards, inputs and other raised surfaces.
    pub surface: Color,
    /// Subtle fill: hover, groups, panels.
    pub muted: Color,
    /// Secondary text, placeholders.
    pub muted_foreground: Color,
    /// Dividers, card and input borders.
    pub border: Color,
    /// Hover border.
    pub border_strong: Color,
    /// Primary buttons, selection, caret.
    pub accent: Color,
    /// Hovered accent.
    pub accent_hover: Color,
    /// Pressed accent.
    pub accent_active: Color,
    /// Text on accent.
    pub accent_foreground: Color,
    /// The switch thumb when off (white by default). On, it uses [`Theme::accent_foreground`].
    pub switch_thumb_off: Color,
    /// Neutral buttons and badges.
    pub secondary: Color,
    /// Text on [`Theme::secondary`].
    pub secondary_foreground: Color,
    /// Destructive actions.
    pub danger: Color,
    /// Hovered danger.
    pub danger_hover: Color,
    /// Pressed danger.
    pub danger_active: Color,
    /// Text on danger.
    pub danger_foreground: Color,
    /// Success.
    pub success: Color,
    /// Text on success.
    pub success_foreground: Color,
    /// Warning.
    pub warning: Color,
    /// Text on warning.
    pub warning_foreground: Color,
    /// Focus ring.
    pub ring: Color,
    /// Shadow.
    pub shadow: Color,
    /// Dims the window under a dialog.
    pub scrim: Color,
    /// Tooltip background.
    pub tooltip: Color,
    /// Tooltip text.
    pub tooltip_foreground: Color,
    /// Selected text background.
    pub selection: Color,

    /// Body text, in logical pixels: 13 on macOS, as in its own interface, and 14 elsewhere.
    /// [`Theme::with_font_size`] sets the same size on every platform.
    pub font_size: f32,
    /// Notes.
    pub font_size_sm: f32,
    /// Headings.
    pub font_size_heading: f32,
    /// Titles.
    pub font_size_title: f32,
    /// The text size the font sizes and the control and row heights include, as a factor of the
    /// sizes at 1; see [`Theme::with_text_scale`]. The themes a window shows include the system's
    /// text size.
    pub text_scale: f32,

    /// Checkboxes, tags.
    pub radius_sm: f32,
    /// Buttons, inputs.
    pub radius: f32,
    /// Cards, panels.
    pub radius_lg: f32,
    /// Small controls.
    pub control_height_sm: f32,
    /// Buttons, inputs, selects and tab bars.
    pub control_height: f32,
    /// Large controls.
    pub control_height_lg: f32,
    /// Rows in menus, lists, tables, trees, sidebars and accordions.
    pub row_height: f32,
    /// Base unit of spacing.
    pub spacing: f32,
    /// Transition seconds; 0 disables all motion. Individual effects can be turned off with
    /// [`Theme::with_motion_effect`].
    pub motion: f32,
    /// Which built-in motion effects play when [`Theme::motion`] is not 0.
    pub motion_effects: MotionEffects,
    /// Disabled opacity (0–1).
    pub disabled_opacity: f32,
}

impl Theme {
    /// Returns the light theme. Its font sizes follow the platform; see
    /// [`font_size`](Theme::font_size).
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Theme;
    ///
    /// let theme = Theme::light();
    /// assert!(!theme.is_dark());
    /// ```
    pub fn light() -> Theme {
        Theme {
            background: Color::hex(0xffffff),
            foreground: Color::hex(0x18181b),
            surface: Color::hex(0xffffff),
            muted: Color::hex(0xf4f4f5),
            muted_foreground: Color::hex(0x6d6d76),
            border: Color::hex(0xe4e4e7),
            border_strong: Color::hex(0xc4c4cc),
            accent: Color::hex(0x2563eb),
            accent_hover: Color::hex(0x1d4ed8),
            accent_active: Color::hex(0x1e40af),
            accent_foreground: Color::hex(0xffffff),
            secondary: Color::hex(0xe9e9eb),
            secondary_foreground: Color::hex(0x18181b),
            danger: Color::hex(0xdc2626),
            danger_hover: Color::hex(0xb91c1c),
            danger_active: Color::hex(0x991b1b),
            danger_foreground: Color::hex(0xffffff),
            success: Color::hex(0x16a34a),
            success_foreground: Color::hex(0x052e16),
            warning: Color::hex(0xd97706),
            warning_foreground: Color::hex(0x451a03),
            ring: Color::hex(0x2563eb).alpha(0.28),
            shadow: Color::hex(0x000000).alpha(0.07),
            scrim: Color::hex(0x000000).alpha(0.32),
            tooltip: Color::hex(0x18181b),
            tooltip_foreground: Color::hex(0xfafafa),
            selection: Color::hex(0x2563eb).alpha(0.22),
            ..Theme::sizes()
        }
    }

    /// Returns the dark theme. Its font sizes follow the platform, as in [`Theme::light`].
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Theme;
    ///
    /// let theme = Theme::dark();
    /// assert!(theme.is_dark());
    /// ```
    pub fn dark() -> Theme {
        Theme {
            background: Color::hex(0x18181b),
            foreground: Color::hex(0xf4f4f5),
            surface: Color::hex(0x1f1f23),
            muted: Color::hex(0x27272a),
            muted_foreground: Color::hex(0xa1a1aa),
            border: Color::hex(0x2e2e33),
            border_strong: Color::hex(0x46464e),
            accent: Color::hex(0x3b82f6),
            accent_hover: Color::hex(0x5b95f7),
            accent_active: Color::hex(0x2563eb),
            accent_foreground: Color::hex(0x000000),
            secondary: Color::hex(0x333337),
            secondary_foreground: Color::hex(0xf4f4f5),
            danger: Color::hex(0xef4444),
            danger_hover: Color::hex(0xf26363),
            danger_active: Color::hex(0xdc2626),
            danger_foreground: Color::hex(0x000000),
            success: Color::hex(0x22c55e),
            success_foreground: Color::hex(0x052e16),
            warning: Color::hex(0xf59e0b),
            warning_foreground: Color::hex(0x451a03),
            ring: Color::hex(0x3b82f6).alpha(0.4),
            shadow: Color::hex(0x000000).alpha(0.35),
            scrim: Color::hex(0x000000).alpha(0.6),
            tooltip: Color::hex(0xf4f4f5),
            tooltip_foreground: Color::hex(0x18181b),
            selection: Color::hex(0x3b82f6).alpha(0.38),
            ..Theme::sizes()
        }
    }

    /// Sizes shared by both themes.
    fn sizes() -> Theme {
        let none = Color::hex(0);
        let [font_size, font_size_sm, font_size_heading, font_size_title] = TYPE_SCALE;
        Theme {
            background: none,
            foreground: none,
            surface: none,
            muted: none,
            muted_foreground: none,
            border: none,
            border_strong: none,
            accent: none,
            accent_hover: none,
            accent_active: none,
            accent_foreground: none,
            switch_thumb_off: Color::hex(0xffffff),
            secondary: none,
            secondary_foreground: none,
            danger: none,
            danger_hover: none,
            danger_active: none,
            danger_foreground: none,
            success: none,
            success_foreground: none,
            warning: none,
            warning_foreground: none,
            ring: none,
            shadow: none,
            scrim: none,
            tooltip: none,
            tooltip_foreground: none,
            selection: none,
            font_size,
            font_size_sm,
            font_size_heading,
            font_size_title,
            text_scale: 1.0,
            radius_sm: 4.0,
            radius: 6.0,
            radius_lg: 10.0,
            control_height_sm: 24.0,
            control_height: 32.0,
            control_height_lg: 40.0,
            row_height: 28.0,
            spacing: 8.0,
            motion: 0.12,
            motion_effects: MotionEffects::all(),
            disabled_opacity: 0.5,
        }
    }

    /// Returns whether the background luminance is below one half.
    ///
    /// # Examples
    ///
    /// ```
    /// # use cpui::Rect;
    /// # cpui::doctest::show(move |ui| {
    /// let dark = ui.theme().is_dark();
    /// ui.canvas(16, 16).paint(|p| {
    ///     let color = if dark { p.theme().foreground } else { p.theme().muted_foreground };
    ///     p.rounded(Rect::new(0.0, 0.0, 16.0, 16.0), 8.0, color);
    /// });
    /// # });
    /// ```
    pub fn is_dark(&self) -> bool {
        luminance(self.background) < 0.5
    }

    /// Whether the built-in motion `effect` plays: false when [`motion`](Self::motion) is 0 or
    /// the effect is turned off. Custom controls can follow it to match the built-in ones.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{MotionEffect, Theme};
    ///
    /// let theme = Theme::light().with_motion_effect(MotionEffect::Scroll, false);
    /// assert!(!theme.motion_enabled(MotionEffect::Scroll));
    /// assert!(theme.motion_enabled(MotionEffect::Feedback));
    /// assert!(!Theme { motion: 0.0, ..theme }.motion_enabled(MotionEffect::Feedback));
    /// ```
    pub fn motion_enabled(&self, effect: MotionEffect) -> bool {
        self.motion > 0.0 && self.motion_effects.enabled(effect)
    }

    /// Turns the built-in motion `effect` on or off, keeping the others. The theme's
    /// [`motion`](Self::motion) duration still turns all of them off when it is 0; setting it back
    /// restores these preferences.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{MotionEffect, Theme};
    ///
    /// let theme = Theme::light().with_motion_effect(MotionEffect::Scroll, false);
    /// assert!(!theme.motion_enabled(MotionEffect::Scroll));
    /// assert!(theme.motion_enabled(MotionEffect::Feedback));
    /// ```
    #[must_use]
    pub fn with_motion_effect(self, effect: MotionEffect, on: bool) -> Theme {
        let mut motion_effects = self.motion_effects;
        match effect {
            MotionEffect::Scroll => motion_effects.scroll = on,
            MotionEffect::Reorder => motion_effects.reorder = on,
            MotionEffect::Popup => motion_effects.popup = on,
            MotionEffect::Feedback => motion_effects.feedback = on,
        }
        Theme {
            motion_effects,
            ..self
        }
    }

    /// Sets which built-in motion effects play. The theme's [`motion`](Self::motion) duration
    /// still turns all of them off when it is 0.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{MotionEffect, MotionEffects, Theme};
    ///
    /// let effects = MotionEffects {
    ///     scroll: false,
    ///     ..MotionEffects::all()
    /// };
    /// let theme = Theme::light().with_motion_effects(effects);
    /// assert!(!theme.motion_enabled(MotionEffect::Scroll));
    /// assert!(theme.motion_enabled(MotionEffect::Reorder));
    /// ```
    #[must_use]
    pub fn with_motion_effects(self, motion_effects: MotionEffects) -> Theme {
        Theme {
            motion_effects,
            ..self
        }
    }

    /// Sets the grays: backgrounds, text, borders and muted fills, from one of the Tailwind gray
    /// families. A dark theme takes the family's dark grays. The accent and the danger, success
    /// and warning colors stay as they are; [`with_accent`](Self::with_accent) sets the accent.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{BaseColor, Color, Theme};
    ///
    /// let slate = Theme::light().with_base_color(BaseColor::Slate);
    /// assert_eq!(slate.foreground, Color::hex(0x0f172a));
    /// // The default themes are zinc.
    /// assert_eq!(Theme::dark().with_base_color(BaseColor::Zinc), Theme::dark());
    /// ```
    #[must_use]
    pub fn with_base_color(self, base: BaseColor) -> Theme {
        let hex = Color::hex;
        if self.is_dark() {
            let [
                background,
                foreground,
                surface,
                muted,
                muted_foreground,
                border,
                strong,
                secondary,
            ] = base.dark().map(hex);
            Theme {
                background,
                foreground,
                surface,
                muted,
                muted_foreground,
                border,
                border_strong: strong,
                secondary,
                secondary_foreground: foreground,
                tooltip: foreground,
                tooltip_foreground: background,
                ..self
            }
        } else {
            let [
                foreground,
                muted,
                muted_foreground,
                border,
                strong,
                secondary,
                lightest,
            ] = base.light().map(hex);
            Theme {
                background: hex(0xffffff),
                foreground,
                surface: hex(0xffffff),
                muted,
                muted_foreground,
                border,
                border_strong: strong,
                secondary,
                secondary_foreground: foreground,
                tooltip: foreground,
                tooltip_foreground: lightest,
                ..self
            }
        }
    }

    /// The colors of `self` moved `t` of the way (0–1) towards those of `to`; everything else is
    /// `to`'s. For fading from one theme to another.
    pub(crate) fn blend(&self, to: &Theme, t: f32) -> Theme {
        let mix = |from: Color, to: Color| from.mix(to, t);
        Theme {
            background: mix(self.background, to.background),
            foreground: mix(self.foreground, to.foreground),
            surface: mix(self.surface, to.surface),
            muted: mix(self.muted, to.muted),
            muted_foreground: mix(self.muted_foreground, to.muted_foreground),
            border: mix(self.border, to.border),
            border_strong: mix(self.border_strong, to.border_strong),
            accent: mix(self.accent, to.accent),
            accent_hover: mix(self.accent_hover, to.accent_hover),
            accent_active: mix(self.accent_active, to.accent_active),
            accent_foreground: mix(self.accent_foreground, to.accent_foreground),
            switch_thumb_off: mix(self.switch_thumb_off, to.switch_thumb_off),
            secondary: mix(self.secondary, to.secondary),
            secondary_foreground: mix(self.secondary_foreground, to.secondary_foreground),
            danger: mix(self.danger, to.danger),
            danger_hover: mix(self.danger_hover, to.danger_hover),
            danger_active: mix(self.danger_active, to.danger_active),
            danger_foreground: mix(self.danger_foreground, to.danger_foreground),
            success: mix(self.success, to.success),
            success_foreground: mix(self.success_foreground, to.success_foreground),
            warning: mix(self.warning, to.warning),
            warning_foreground: mix(self.warning_foreground, to.warning_foreground),
            ring: mix(self.ring, to.ring),
            shadow: mix(self.shadow, to.shadow),
            scrim: mix(self.scrim, to.scrim),
            tooltip: mix(self.tooltip, to.tooltip),
            tooltip_foreground: mix(self.tooltip_foreground, to.tooltip_foreground),
            selection: mix(self.selection, to.selection),
            ..*to
        }
    }

    /// Sets the accent and derives its states, ring and selection, and the color of text on it:
    /// white or black, whichever reads better, so that it reaches the 4.5:1 contrast of WCAG.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::{Color, Theme};
    ///
    /// let green = Theme::light().with_accent(Color::hex(0x16a34a));
    /// assert_eq!(green.accent, Color::hex(0x16a34a));
    /// assert_eq!(green.accent_foreground, Color::hex(0x000000));
    /// assert_ne!(green.accent_hover, green.accent);
    /// ```
    #[must_use]
    pub fn with_accent(self, accent: Color) -> Theme {
        let (white, black) = (Color::hex(0xffffff), Color::hex(0x000000));
        let (hover, active) = if self.is_dark() {
            (accent.mix(white, 0.16), accent.mix(black, 0.16))
        } else {
            (accent.mix(black, 0.14), accent.mix(black, 0.28))
        };
        let accent_foreground = if contrast(accent, white) >= contrast(accent, black) {
            white
        } else {
            black
        };
        Theme {
            accent,
            accent_hover: hover,
            accent_active: active,
            accent_foreground,
            ring: accent.alpha(self.ring.a),
            selection: accent.alpha(self.selection.a),
            ..self
        }
    }

    /// Sets the body font size and scales the other font sizes in proportion, to whole pixels.
    /// Control and row heights are made for text up to 14 px: they grow with larger text and stay
    /// with smaller, so `with_font_size(13)` gives the same controls on every platform.
    ///
    /// `size` is at a text scale of 1: a theme with a larger [`text_scale`](Theme::text_scale),
    /// such as [`Ui::theme`](crate::Ui::theme) when the system's text is larger, keeps it.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Theme;
    ///
    /// let large = Theme::light().with_font_size(16.0);
    /// assert_eq!(large.font_size, 16.0);
    /// assert!(large.font_size_heading > Theme::light().font_size_heading);
    /// assert!(large.control_height > Theme::light().control_height);
    ///
    /// // The macOS scale, on any platform.
    /// let small = Theme::light().with_font_size(13);
    /// let sizes = (small.font_size_sm, small.font_size_heading, small.font_size_title);
    /// assert_eq!(sizes, (11.0, 17.0, 22.0));
    /// assert_eq!(small.control_height, 32.0);
    /// ```
    #[must_use]
    pub fn with_font_size(self, size: impl Length) -> Theme {
        let size = size.px();
        let base = self.with_text_scale(1.0);
        let ratio = size / base.font_size;
        let grow = size.max(HEIGHTS_FOR) / base.font_size.max(HEIGHTS_FOR);
        let theme = Theme {
            font_size: size,
            font_size_sm: (base.font_size_sm * ratio).round(),
            font_size_heading: (base.font_size_heading * ratio).round(),
            font_size_title: (base.font_size_title * ratio).round(),
            ..base.with_heights(|h| even(h * grow))
        };
        theme.with_text_scale(self.text_scale)
    }

    /// Scales text as a system's text size setting does: by `scale`, from 0.5 to 3, where 1 gives
    /// the sizes of [`Theme::light`] and [`Theme::with_font_size`].
    ///
    /// Body text and smaller sizes scale in proportion, and larger sizes grow by as many pixels as
    /// body text, so that headings grow less, as on Windows and Android. Control and row heights
    /// grow by as many pixels too, so that controls keep their padding, and do not shrink with
    /// smaller text; spacing and radii stay.
    ///
    /// The scale replaces the theme's [`text_scale`](Theme::text_scale) rather than adding to
    /// it, so a theme taken from [`Ui::theme`](crate::Ui::theme), which includes the system's
    /// text size, is not scaled twice. A window applies [`TextScale`](crate::TextScale) to its
    /// themes with this.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Theme;
    ///
    /// let theme = Theme::light().with_font_size(14).with_text_scale(1.5);
    /// assert_eq!(theme.font_size, 21.0);
    /// // A heading grows by as much as body text, 7 px.
    /// assert_eq!(theme.font_size_heading, 25.0);
    /// // Controls too, to an even height.
    /// assert_eq!(theme.control_height, 40.0);
    /// assert_eq!(theme.spacing, Theme::light().spacing);
    /// // Scaling again replaces the scale.
    /// assert_eq!(theme.with_text_scale(1.0), Theme::light().with_font_size(14));
    /// ```
    #[must_use]
    pub fn with_text_scale(self, scale: f32) -> Theme {
        let scale = match scale.is_finite() {
            true => scale.clamp(TEXT_SCALES.0, TEXT_SCALES.1),
            false => 1.0,
        };
        match scale == self.text_scale {
            true => self,
            // Back to 1, then on to `scale`, so that scales never compound.
            false => self.unscaled().scaled(scale),
        }
    }

    /// The theme, at a text scale of 1, at `scale`.
    fn scaled(self, scale: f32) -> Theme {
        if scale == 1.0 {
            return self;
        }
        let (base, body) = (self.font_size, snap(self.font_size * scale, 1024.0));
        let size = |v: f32| scale_size(v, (base, body), scale);
        let more = taller_by(base, body);
        Theme {
            font_size: body,
            font_size_sm: size(self.font_size_sm),
            font_size_heading: size(self.font_size_heading),
            font_size_title: size(self.font_size_title),
            text_scale: scale,
            ..self.with_heights(|h| match more == 0.0 {
                true => h,
                false => even(h + more),
            })
        }
    }

    /// The theme at a text scale of 1, undoing [`Theme::scaled`].
    fn unscaled(self) -> Theme {
        let scale = self.text_scale;
        if scale == 1.0 {
            return self;
        }
        let (body, base) = (self.font_size, self.base_font_size());
        let size = |v: f32| match v <= body {
            true => snap(v / scale, 64.0),
            false => snap(v - (body - base), 64.0),
        };
        Theme {
            font_size: base,
            font_size_sm: size(self.font_size_sm),
            font_size_heading: size(self.font_size_heading),
            font_size_title: size(self.font_size_title),
            text_scale: 1.0,
            ..self.with_heights(|h| self.base_height(h))
        }
    }

    /// The body text size at a text scale of 1. Coarser than the scaled sizes, so that their
    /// rounding comes back out.
    fn base_font_size(&self) -> f32 {
        snap(self.font_size / self.text_scale, 64.0)
    }

    /// The control or row height at a text scale of 1 that grew to `height`.
    fn base_height(&self, height: f32) -> f32 {
        let more = taller_by(self.base_font_size(), self.font_size);
        if more == 0.0 {
            return height;
        }
        // Scaled heights are even: take the even height that grows to them, as heights at 1 are.
        let below = ((height - more) / 2.0).floor() * 2.0;
        [below, below + 2.0]
            .into_iter()
            .find(|&base| even(base + more) == height)
            .unwrap_or(snap(height - more, 64.0))
    }

    /// The control and row heights mapped by `f`.
    fn with_heights(self, f: impl Fn(f32) -> f32) -> Theme {
        Theme {
            control_height_sm: f(self.control_height_sm),
            control_height: f(self.control_height),
            control_height_lg: f(self.control_height_lg),
            row_height: f(self.row_height),
            ..self
        }
    }

    /// Returns `size`, a font size at a text scale of 1, at the theme's
    /// [`text_scale`](Theme::text_scale), as [`Theme::with_text_scale`] scales the theme's own
    /// sizes. Text sizes set on text and containers go through it; text drawn on a canvas can too.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Theme;
    ///
    /// let theme = Theme::light().with_font_size(14).with_text_scale(1.5);
    /// // Smaller than body text: in proportion.
    /// assert_eq!(theme.text_size(12), 18.0);
    /// // Larger: by as much as body text grew.
    /// assert_eq!(theme.text_size(20), 27.0);
    /// assert_eq!(Theme::light().text_size(20), 20.0);
    /// ```
    pub fn text_size(&self, size: impl Length) -> f32 {
        let (size, scale) = (size.px(), self.text_scale);
        if scale == 1.0 {
            return size;
        }
        scale_size(size, (self.base_font_size(), self.font_size), scale)
    }

    /// `height`, made for a line of text at a text scale of 1, grown as control heights grow.
    pub(crate) fn taller(&self, height: f32) -> f32 {
        match self.text_scale == 1.0 {
            true => height,
            false => even(height + taller_by(self.base_font_size(), self.font_size)),
        }
    }

    /// `height`, made for rows at a text scale of 1, grown as rows grow, so that as many fit.
    pub(crate) fn taller_rows(&self, height: f32) -> f32 {
        match self.text_scale == 1.0 {
            true => height,
            false => even(height * self.row_height / self.base_height(self.row_height)),
        }
    }

    /// The theme for content on a tooltip: its grays lie between the tooltip's two colors, so
    /// that muted text, key caps and separators show on it as they do on the window.
    pub(crate) fn on_tooltip(&self) -> Theme {
        let (surface, text) = (self.tooltip, self.tooltip_foreground);
        Theme {
            background: surface,
            foreground: text,
            muted: surface.mix(text, 0.1),
            muted_foreground: surface.mix(text, 0.6),
            border: surface.mix(text, 0.15),
            ..*self
        }
    }

    /// `width`, made for lines of text at a text scale of 1, grown with the text, so that a line
    /// holds as much.
    pub(crate) fn wider(&self, width: f32) -> f32 {
        match self.text_scale == 1.0 {
            true => width,
            false => even(width * self.font_size / self.base_font_size()),
        }
    }

    /// Sets the control radius, scaling small and large radii with it. 0 gives square corners.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Theme;
    ///
    /// let soft = Theme::light().with_radius(9.0);
    /// assert_eq!((soft.radius_sm, soft.radius, soft.radius_lg), (6.0, 9.0, 15.0));
    /// let square = Theme::light().with_radius(0.0);
    /// assert_eq!(square.radius_lg, 0.0);
    /// ```
    #[must_use]
    pub fn with_radius(self, radius: impl Length) -> Theme {
        let radius = radius.px().max(0.0);
        Theme {
            radius_sm: (radius * 2.0 / 3.0).round(),
            radius,
            radius_lg: (radius * 5.0 / 3.0).round(),
            ..self
        }
    }

    /// Returns a denser variant: controls and rows about 1/8 lower, spacing 1/4 smaller, same
    /// fonts.
    ///
    /// # Examples
    ///
    /// ```
    /// use cpui::Theme;
    ///
    /// let dense = Theme::light().compact();
    /// assert_eq!((dense.control_height, dense.spacing), (28.0, 6.0));
    /// assert_eq!(dense.row_height, 24.0);
    /// assert_eq!(dense.font_size, Theme::light().font_size);
    /// ```
    #[must_use]
    pub fn compact(self) -> Theme {
        let base = self.with_text_scale(1.0);
        let dense = Theme {
            spacing: (self.spacing * 0.75).round(),
            ..base.with_heights(|h| even(h * 0.875))
        };
        dense.with_text_scale(self.text_scale)
    }
}

/// Body, note, heading and title sizes: the platform's own on macOS, a size larger elsewhere,
/// where Windows and GNOME set body text at about 14 px.
const TYPE_SCALE: [f32; 4] = if cfg!(target_os = "macos") {
    [13.0, 11.0, 17.0, 22.0]
} else {
    [14.0, 12.0, 18.0, 24.0]
};

/// Body text size the control and row heights are made for.
const HEIGHTS_FOR: f32 = 14.0;

/// The smallest and largest text scales: GNOME's range, which covers those of Windows (1–2.25)
/// and Android (0.85–2).
pub(crate) const TEXT_SCALES: (f32, f32) = (0.5, 3.0);

/// The font size `size`, at a text scale of 1, at `scale`, where body text goes from `body.0` to
/// `body.1`: smaller sizes in proportion, larger ones by as many pixels as body text.
fn scale_size(size: f32, body: (f32, f32), scale: f32) -> f32 {
    match size <= body.0 {
        true => snap(size * scale, 1024.0),
        false => snap(size + (body.1 - body.0), 1024.0),
    }
}

/// How many pixels control heights grow when body text goes from `base` to `body`: as many as the
/// text, beyond the 14 px they are made for. Smaller text keeps them, and the controls as easy to
/// hit.
fn taller_by(base: f32, body: f32) -> f32 {
    (body.max(HEIGHTS_FOR) - base.max(HEIGHTS_FOR)).max(0.0)
}

/// `v` rounded to `1 / steps` of a pixel, so that sizes scaled and scaled back are exact.
fn snap(v: f32, steps: f32) -> f32 {
    (v * steps).round() / steps
}

/// Even control heights keep centered text off half pixels.
fn even(v: f32) -> f32 {
    (v / 2.0).round() * 2.0
}

/// Rec. 709 luminance (0–1).
fn luminance(c: Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

/// WCAG contrast ratio of two opaque colors, from 1 to 21.
pub(crate) fn contrast(a: Color, b: Color) -> f32 {
    let linear = |v: f32| match v <= 0.04045 {
        true => v / 12.92,
        false => ((v + 0.055) / 1.055).powf(2.4),
    };
    let relative = |c: Color| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
    let (a, b) = (relative(a), relative(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `text`, moved toward `foreground` until it reads on `background` at the 4.5:1 contrast WCAG
/// asks of body text.
pub(crate) fn readable(text: Color, background: Color, foreground: Color) -> Color {
    (0..=10)
        .map(|step| text.mix(foreground, step as f32 / 10.0))
        .find(|&c| contrast(c, background) >= 4.5)
        .unwrap_or(foreground)
}

/// A family of grays for [`Theme::with_base_color`], after Tailwind's. The default themes are
/// [`Zinc`](BaseColor::Zinc).
///
/// # Examples
///
/// ```
/// use cpui::{BaseColor, Color, Theme};
///
/// let warm = Color::hex(0xea580c);
/// let light = Theme::light().with_base_color(BaseColor::Stone).with_accent(warm);
/// let dark = Theme::dark().with_base_color(BaseColor::Stone).with_accent(warm);
/// assert!(dark.is_dark() && !light.is_dark());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum BaseColor {
    /// Pure gray.
    Neutral,
    /// Gray with a hint of warmth.
    Stone,
    /// Gray with a hint of blue, the default.
    #[default]
    Zinc,
    /// Gray with a little more blue.
    Gray,
    /// Blue-gray.
    Slate,
}

impl BaseColor {
    /// Light theme: foreground, muted, muted foreground, border, strong border, secondary, and
    /// the lightest gray. The steps between Tailwind's are those the zinc themes use.
    fn light(self) -> [u32; 7] {
        match self {
            BaseColor::Neutral => [
                0x171717, 0xf5f5f5, 0x737373, 0xe5e5e5, 0xc5c5c5, 0xeaeaea, 0xfafafa,
            ],
            BaseColor::Stone => [
                0x1c1917, 0xf5f5f4, 0x78716c, 0xe7e5e4, 0xc8c4c2, 0xebeae9, 0xfafaf9,
            ],
            BaseColor::Zinc => [
                0x18181b, 0xf4f4f5, 0x71717a, 0xe4e4e7, 0xc4c4cc, 0xe9e9eb, 0xfafafa,
            ],
            BaseColor::Gray => [
                0x111827, 0xf3f4f6, 0x6b7280, 0xe5e7eb, 0xc1c6ce, 0xe9ebee, 0xf9fafb,
            ],
            BaseColor::Slate => [
                0x0f172a, 0xf1f5f9, 0x64748b, 0xe2e8f0, 0xbbc6d5, 0xe7ecf3, 0xf8fafc,
            ],
        }
    }

    /// Dark theme: background, foreground, surface, muted, muted foreground, border, strong
    /// border and secondary.
    fn dark(self) -> [u32; 8] {
        match self {
            BaseColor::Neutral => [
                0x171717, 0xf5f5f5, 0x1e1e1e, 0x262626, 0xa3a3a3, 0x2e2e2e, 0x474747, 0x333333,
            ],
            BaseColor::Stone => [
                0x1c1917, 0xf5f5f4, 0x221f1d, 0x292524, 0xa8a29e, 0x312d2b, 0x4b4743, 0x363230,
            ],
            BaseColor::Zinc => [
                0x18181b, 0xf4f4f5, 0x1f1f23, 0x27272a, 0xa1a1aa, 0x2e2e33, 0x46464e, 0x333337,
            ],
            BaseColor::Gray => [
                0x111827, 0xf3f4f6, 0x18202f, 0x1f2937, 0x9ca3af, 0x26303f, 0x3e4858, 0x2b3544,
            ],
            BaseColor::Slate => [
                0x0f172a, 0xf1f5f9, 0x162032, 0x1e293b, 0x94a3b8, 0x243043, 0x3a485c, 0x283548,
            ],
        }
    }
}

#[cfg(test)]
mod tests;
