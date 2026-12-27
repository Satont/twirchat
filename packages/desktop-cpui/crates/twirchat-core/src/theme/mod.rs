pub mod color;
pub mod presets;

use cpui::Color;

use crate::model::{
    APP_FONT_SIZE_DEFAULT, APP_FONT_SIZE_MAX, APP_FONT_SIZE_MIN, AppSettings, CustomPalette,
    Platform, ThemeMode, ThemePreset, ThemeSelection,
};
use color::{
    BLACK, WHITE, contrast_foreground, contrast_ratio, hex_channels, hex_mix, mix_until_readable,
    normalize_palette_background, normalize_palette_color, parse_color, readable_on,
    relative_luminance, with_alpha,
};
use presets::{THEME_PRESETS, ThemePresetPaletteSpec, find_preset};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedAccent {
    pub primary: Color,
    pub light: Color,
    pub light_soft: Color,
    pub deep: Color,
    pub deep_hover: Color,
    pub deep02: Color,
    pub on_primary: Color,
    pub on_deep: Color,
    pub tint06: Color,
    pub tint10: Color,
    pub tint12: Color,
    pub tint15: Color,
    pub tint20: Color,
    pub tint25: Color,
    pub tint45: Color,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlatformColors {
    pub twitch: Color,
    pub youtube: Color,
    pub kick: Color,
    pub vkplay: Color,
    pub fallback: Color,
}

impl Default for PlatformColors {
    fn default() -> Self {
        Self {
            twitch: Color::hex(0x9146FF),
            youtube: Color::hex(0xFF0000),
            kick: Color::hex(0x53FC18),
            vkplay: Color::hex(0x0077FF),
            fallback: Color::hex(0x888888),
        }
    }
}

impl PlatformColors {
    pub fn for_platform(self, platform: Platform) -> Color {
        match platform {
            Platform::Twitch => self.twitch,
            Platform::YouTube => self.youtube,
            Platform::Kick => self.kick,
            Platform::VkPlay => self.vkplay,
            Platform::Plugin => self.fallback,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SemanticColors {
    pub success: Color,
    pub success_soft: Color,
    pub success_softer: Color,
    pub error: Color,
    pub error_text: Color,
    pub error_soft: Color,
    pub warning: Color,
    pub warning_soft: Color,
    pub info: Color,
    pub cyan: Color,
    pub seven_tv: Color,
    pub renamed: Color,
    pub first_message: Color,
    pub first_message_soft: Color,
    pub first_message_softer: Color,
    pub backdrop: Color,
}

impl Default for SemanticColors {
    fn default() -> Self {
        Self {
            success: Color::hex(0x22C55E),
            success_soft: Color::hex(0x4ADE80),
            success_softer: Color::hex(0x86EFAC),
            error: Color::hex(0xEF4444),
            error_text: Color::hex(0xF87171),
            error_soft: Color::hex(0xFCA5A5),
            warning: Color::hex(0xF59E0B),
            warning_soft: Color::hex(0xFBBF24),
            info: Color::hex(0x3B82F6),
            cyan: Color::hex(0x06B6D4),
            seven_tv: Color::hex(0x6441A5),
            renamed: Color::hex(0x818CF8),
            first_message: Color::hex(0xF59E0B),
            first_message_soft: Color::hex(0xFBBF24),
            first_message_softer: Color::hex(0xFCD34D),
            backdrop: Color::hex(0x000000).alpha(0.6),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedTheme {
    pub bg: Color,
    pub surface: Color,
    pub surface2: Color,
    pub border: Color,
    pub text: Color,
    pub text2: Color,
    pub nav_bg: Color,
    pub nav_text: Color,
    pub nav_active: Color,
    pub nav_hover: Color,
    pub nav_active_bg: Color,
    pub scrollbar: Color,
    pub divider: Color,
    pub row_hover: Color,
    pub link: Color,
    pub dialog: Color,
    pub dialog_border: Color,
    pub popover: Color,
    pub fill: Color,
    pub fill_hover: Color,
    pub hairline: Color,
    pub danger_text: Color,
    pub success_text: Color,
    pub warning_text: Color,
    pub accent: ResolvedAccent,
    pub platform_colors: PlatformColors,
    pub semantic: SemanticColors,
    pub is_light: bool,
    pub window_background: Option<Color>,
    pub system_text: Option<Color>,
    pub tab_background: Option<Color>,
    pub active_tab_background: Option<Color>,
    pub chat_header_background: Option<Color>,
    pub chat_input_background: Option<Color>,
}

pub fn legacy_accent() -> ResolvedAccent {
    ResolvedAccent {
        primary: Color::hex(0xA78BFA),
        light: Color::hex(0xFFFFFF),
        light_soft: Color::hex(0xF5F3FF),
        deep: Color::hex(0x7C3AED),
        deep_hover: Color::hex(0x6D28D9),
        deep02: Color::hex(0x2B2933),
        on_primary: Color::hex(0x000000),
        on_deep: Color::hex(0xFFFFFF),
        tint06: Color::hex(0xA78BFA).alpha(0.06),
        tint10: Color::hex(0xA78BFA).alpha(0.10),
        tint12: Color::hex(0xA78BFA).alpha(0.12),
        tint15: Color::hex(0xA78BFA).alpha(0.15),
        tint20: Color::hex(0xA78BFA).alpha(0.20),
        tint25: Color::hex(0xA78BFA).alpha(0.25),
        tint45: Color::hex(0xA78BFA).alpha(0.45),
    }
}

pub fn dark_theme() -> ResolvedTheme {
    ResolvedTheme {
        bg: Color::hex(0x17161C),
        surface: Color::hex(0x1C1B22),
        surface2: Color::hex(0x25242D),
        border: Color::hex(0x2F2D39),
        text: Color::hex(0xECEBF1),
        text2: Color::hex(0x9896A8),
        nav_bg: Color::hex(0x121116),
        nav_text: Color::hex(0xFFFFFF).alpha(0.45),
        nav_active: Color::hex(0xFFFFFF),
        nav_hover: Color::hex(0xFFFFFF).alpha(0.06),
        nav_active_bg: Color::hex(0xA78BFA).alpha(0.15),
        scrollbar: Color::hex(0xFFFFFF).alpha(0.12),
        divider: Color::hex(0xFFFFFF).alpha(0.045),
        row_hover: Color::hex(0xFFFFFF).alpha(0.035),
        link: Color::hex(0xA78BFA),
        dialog: Color::hex(0x211F28),
        dialog_border: Color::hex(0x34323F),
        popover: Color::hex(0x1F1E26),
        fill: Color::hex(0xFFFFFF).alpha(0.05),
        fill_hover: Color::hex(0xFFFFFF).alpha(0.09),
        hairline: Color::hex(0xFFFFFF).alpha(0.10),
        danger_text: Color::hex(0xFCA5A5),
        success_text: Color::hex(0x86EFAC),
        warning_text: Color::hex(0xFCD34D),
        accent: legacy_accent(),
        platform_colors: PlatformColors::default(),
        semantic: SemanticColors::default(),
        is_light: false,
        window_background: None,
        system_text: None,
        tab_background: None,
        active_tab_background: None,
        chat_header_background: None,
        chat_input_background: None,
    }
}

pub fn light_theme() -> ResolvedTheme {
    let ink = Color::hex(0x1C1B22);
    ResolvedTheme {
        bg: Color::hex(0xF0EFF4),
        surface: Color::hex(0xFAF9FC),
        surface2: Color::hex(0xE8E7ED),
        border: Color::hex(0xD8D6E0),
        text: ink,
        text2: Color::hex(0x6B6878),
        nav_bg: Color::hex(0xFAF9FC),
        nav_text: ink.alpha(0.45),
        nav_active: Color::hex(0x7C5AEA),
        nav_hover: ink.alpha(0.06),
        nav_active_bg: Color::hex(0x7C5AEA).alpha(0.12),
        scrollbar: ink.alpha(0.14),
        divider: ink.alpha(0.06),
        row_hover: ink.alpha(0.035),
        link: Color::hex(0x6D28D9),
        dialog: Color::hex(0xFFFFFF),
        dialog_border: Color::hex(0xD8D6E0),
        popover: Color::hex(0xFFFFFF),
        fill: ink.alpha(0.045),
        fill_hover: ink.alpha(0.08),
        hairline: ink.alpha(0.12),
        danger_text: Color::hex(0xB91C1C),
        success_text: Color::hex(0x15803D),
        warning_text: Color::hex(0xA16207),
        accent: legacy_accent(),
        platform_colors: PlatformColors::default(),
        semantic: SemanticColors::default(),
        is_light: true,
        window_background: None,
        system_text: None,
        tab_background: None,
        active_tab_background: None,
        chat_header_background: None,
        chat_input_background: None,
    }
}

/// Exact port of `deriveTheme()` from `packages/desktop/src/gpuix/theme/utils.ts`.
pub fn derive_theme(
    palette: &CustomPalette,
    semantic_overrides: Option<(Option<&str>, Option<&str>, Option<&str>)>,
) -> ResolvedTheme {
    let Some(norm_bg) = normalize_palette_background(&palette.background) else {
        return dark_theme();
    };
    let bg_hex = &norm_bg[..7];
    let Some(bg_rgb) = hex_channels(bg_hex) else {
        return dark_theme();
    };

    let surface_in =
        normalize_palette_color(&palette.surface).unwrap_or_else(|| bg_hex.to_string());
    let text_in = normalize_palette_color(&palette.text).unwrap_or_else(|| "#ecebf1".to_string());
    let muted_in = normalize_palette_color(&palette.muted).unwrap_or_else(|| "#9896a8".to_string());
    let accent_in =
        normalize_palette_color(&palette.accent).unwrap_or_else(|| "#a78bfa".to_string());

    let neutral = contrast_foreground(relative_luminance(bg_rgb));
    let is_light = neutral == BLACK;

    let surface_hex = readable_on(&surface_in, neutral);
    let surface2_hex = readable_on(&hex_mix(&surface_hex, neutral, 0.06), neutral);
    let nav_bg_hex = if is_light {
        surface_hex.clone()
    } else {
        hex_mix(bg_hex, BLACK, 0.15)
    };
    let dialog_hex = readable_on(
        &if is_light {
            hex_mix(&surface_hex, WHITE, 0.35)
        } else {
            hex_mix(&surface_hex, WHITE, 0.035)
        },
        neutral,
    );

    let bg_lums = [
        bg_hex,
        surface_hex.as_str(),
        surface2_hex.as_str(),
        nav_bg_hex.as_str(),
        dialog_hex.as_str(),
    ]
    .into_iter()
    .filter_map(hex_channels)
    .map(relative_luminance);

    let limiting_bg = if is_light {
        bg_lums.fold(f64::INFINITY, f64::min)
    } else {
        bg_lums.fold(f64::NEG_INFINITY, f64::max)
    };

    let foreground = |hex: &str| -> String {
        let Some(channels) = hex_channels(hex) else {
            return neutral.to_string();
        };
        let lightness = relative_luminance(channels);
        let right_side = if is_light {
            lightness < limiting_bg
        } else {
            lightness > limiting_bg
        };
        if right_side && contrast_ratio(lightness, limiting_bg) >= 4.5 {
            hex.to_string()
        } else {
            mix_until_readable(channels, limiting_bg, neutral)
        }
    };

    let primary_hex = foreground(&accent_in);
    let deep_hex = hex_mix(&primary_hex, &surface_hex, 0.15);
    let deep_lum = hex_channels(&deep_hex)
        .map(relative_luminance)
        .unwrap_or(0.0);
    let on_deep_hex = contrast_foreground(deep_lum);
    let primary_lum = hex_channels(&primary_hex)
        .map(relative_luminance)
        .unwrap_or(0.0);
    let on_primary_hex = contrast_foreground(primary_lum);

    let deep_hover_hex = hex_mix(
        &deep_hex,
        if on_deep_hex == WHITE { BLACK } else { WHITE },
        0.12,
    );

    let accent = ResolvedAccent {
        primary: parse_hex_or(&primary_hex, Color::hex(0xA78BFA)),
        light: parse_hex_or(&hex_mix(&primary_hex, WHITE, 0.92), Color::hex(0xFFFFFF)),
        light_soft: parse_hex_or(&hex_mix(&primary_hex, WHITE, 0.84), Color::hex(0xF5F3FF)),
        deep: parse_hex_or(&deep_hex, Color::hex(0x7C3AED)),
        deep_hover: parse_hex_or(&deep_hover_hex, Color::hex(0x6D28D9)),
        deep02: if is_light {
            Color::hex(0x2B2933)
        } else {
            Color::hex(0x3A3745)
        },
        on_primary: parse_hex_or(on_primary_hex, Color::hex(0x000000)),
        on_deep: parse_hex_or(on_deep_hex, Color::hex(0xFFFFFF)),
        tint06: with_alpha(&accent_in, 0.06),
        tint10: with_alpha(&accent_in, 0.10),
        tint12: with_alpha(&accent_in, 0.12),
        tint15: with_alpha(&accent_in, 0.15),
        tint20: with_alpha(&accent_in, 0.20),
        tint25: with_alpha(&accent_in, 0.25),
        tint45: with_alpha(&accent_in, 0.45),
    };

    let muted_hex = foreground(&muted_in);
    let muted_color = parse_hex_or(&muted_hex, Color::hex(0x9896A8));

    let (success_override, warning_override, danger_override) =
        semantic_overrides.unwrap_or((None, None, None));
    let default_danger = if is_light { "#b91c1c" } else { "#fca5a5" };
    let default_success = if is_light { "#15803d" } else { "#86efac" };
    let default_warning = if is_light { "#a16207" } else { "#fcd34d" };

    let danger_hex = foreground(danger_override.unwrap_or(default_danger));
    let success_hex = foreground(success_override.unwrap_or(default_success));
    let warning_hex = foreground(warning_override.unwrap_or(default_warning));

    let link_color = palette
        .link
        .as_deref()
        .and_then(normalize_palette_color)
        .map(|h| parse_hex_or(&foreground(&h), accent.primary))
        .unwrap_or(accent.primary);

    let system_text = palette
        .system_text
        .as_deref()
        .and_then(normalize_palette_color)
        .map(|h| parse_hex_or(&foreground(&h), muted_color));

    let window_background = if norm_bg.len() == 9 && !norm_bg.ends_with("ff") {
        parse_color(&norm_bg)
    } else {
        None
    };

    let dialog_color = parse_hex_or(&dialog_hex, Color::hex(0x211F28));

    ResolvedTheme {
        bg: parse_hex_or(bg_hex, Color::hex(0x17161C)),
        surface: parse_hex_or(&surface_hex, Color::hex(0x1C1B22)),
        surface2: parse_hex_or(&surface2_hex, Color::hex(0x25242D)),
        border: parse_hex_or(&hex_mix(&surface_hex, neutral, 0.13), Color::hex(0x2F2D39)),
        text: parse_hex_or(&foreground(&text_in), Color::hex(0xECEBF1)),
        text2: muted_color,
        nav_bg: parse_hex_or(&nav_bg_hex, Color::hex(0x121116)),
        nav_text: muted_color,
        nav_active: accent.primary,
        nav_hover: with_alpha(neutral, 0.06),
        nav_active_bg: accent.tint15,
        scrollbar: with_alpha(neutral, 0.14),
        divider: with_alpha(neutral, 0.06),
        row_hover: with_alpha(neutral, 0.035),
        link: link_color,
        dialog: dialog_color,
        dialog_border: parse_hex_or(&hex_mix(&dialog_hex, neutral, 0.14), Color::hex(0x34323F)),
        popover: dialog_color,
        fill: with_alpha(neutral, 0.05),
        fill_hover: with_alpha(neutral, 0.09),
        hairline: with_alpha(neutral, 0.12),
        danger_text: parse_hex_or(&danger_hex, Color::hex(0xFCA5A5)),
        success_text: parse_hex_or(&success_hex, Color::hex(0x86EFAC)),
        warning_text: parse_hex_or(&warning_hex, Color::hex(0xFCD34D)),
        accent,
        platform_colors: PlatformColors::default(),
        semantic: SemanticColors::default(),
        is_light,
        window_background,
        system_text,
        tab_background: palette.tab_background.as_deref().and_then(parse_color),
        active_tab_background: palette
            .active_tab_background
            .as_deref()
            .and_then(parse_color),
        chat_header_background: palette
            .chat_header_background
            .as_deref()
            .and_then(parse_color),
        chat_input_background: palette
            .chat_input_background
            .as_deref()
            .and_then(parse_color),
    }
}

fn derive_from_spec(spec: ThemePresetPaletteSpec) -> ResolvedTheme {
    derive_theme(
        &spec.to_custom_palette(),
        Some((spec.success, spec.warning, spec.danger)),
    )
}

pub fn resolve_preset(preset: ThemePreset, mode: ThemeMode) -> ResolvedTheme {
    match preset {
        ThemePreset::Dark => dark_theme(),
        ThemePreset::Light => light_theme(),
        other => {
            let def = find_preset(other);
            let spec = match mode {
                ThemeMode::Light => def.light.unwrap_or(def.dark),
                ThemeMode::Dark => def.dark,
            };
            derive_from_spec(spec)
        }
    }
}

pub fn resolve_theme(
    selection: ThemeSelection,
    mode: ThemeMode,
    custom_palette: Option<&CustomPalette>,
) -> ResolvedTheme {
    match selection {
        ThemeSelection::Preset(preset) => resolve_preset(preset, mode),
        ThemeSelection::Custom => match custom_palette {
            Some(palette) => derive_theme(palette, None),
            None => dark_theme(),
        },
    }
}

pub fn resolve_theme_from_settings(settings: &AppSettings) -> ResolvedTheme {
    resolve_theme(
        settings.theme,
        settings.theme_mode,
        settings.custom_palette.as_ref(),
    )
}

pub fn all_presets() -> &'static [presets::ThemePresetDefinition] {
    &THEME_PRESETS
}

impl ResolvedTheme {
    pub fn to_cpui_theme(&self, app_font_size: f32) -> cpui::Theme {
        let clamped_font =
            app_font_size.clamp(f32::from(APP_FONT_SIZE_MIN), f32::from(APP_FONT_SIZE_MAX));
        let base = if self.is_light {
            cpui::Theme::light()
        } else {
            cpui::Theme::dark()
        }
        .with_accent(self.accent.primary)
        .with_font_size(clamped_font)
        .with_radius(6.0);

        cpui::Theme {
            background: self.window_background.unwrap_or(self.bg),
            foreground: self.text,
            surface: self.surface,
            muted: self.surface2,
            muted_foreground: self.text2,
            border: self.border,
            border_strong: self.dialog_border,
            accent: self.accent.primary,
            accent_hover: self.accent.deep,
            accent_active: self.accent.deep_hover,
            accent_foreground: self.accent.on_primary,
            switch_thumb_off: self.text2,
            secondary: self.fill,
            secondary_foreground: self.text,
            danger: self.semantic.error,
            danger_foreground: Color::hex(0xFFFFFF),
            success: self.semantic.success,
            success_foreground: Color::hex(0x000000),
            warning: self.semantic.warning,
            warning_foreground: Color::hex(0x000000),
            ring: self.accent.primary.alpha(0.45),
            scrim: self.semantic.backdrop,
            tooltip: self.popover,
            tooltip_foreground: self.text,
            font_size_sm: (clamped_font - 1.0).max(11.0),
            ..base
        }
    }
}

pub fn clamp_app_font_size(value: u16) -> u16 {
    value.clamp(APP_FONT_SIZE_MIN, APP_FONT_SIZE_MAX)
}

pub fn scale_ui_font_size(base: f32, app_font_size: u16) -> f32 {
    if app_font_size == APP_FONT_SIZE_DEFAULT {
        return base;
    }
    ((base * f32::from(app_font_size)) / f32::from(APP_FONT_SIZE_DEFAULT))
        .round()
        .max(8.0)
}

fn parse_hex_or(hex: &str, fallback: Color) -> Color {
    parse_color(hex).unwrap_or(fallback)
}
