use cpui::{ButtonVariant, Color, CursorIcon, Key, Place, Rect, Response, Theme, Tone, Ui};
use unicode_segmentation::UnicodeSegmentation;

use crate::assets::{IconCache, UiIcon};
use crate::cosmetics::ImageCache;
use crate::model::{ChatAuthor, Platform};
use crate::theme::ResolvedTheme;
use crate::theme::color::{parse_color, readable_color_on};

/// Renders a crisp HiDPI-aware rasterized monochrome GPUIX SVG icon from `IconCache`.
pub fn ui_icon(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    icon: UiIcon,
    size_px: f32,
    color: Color,
) -> Option<Response> {
    let scale = ui.scale_factor();
    match icon_cache.get_color(icon, size_px, scale, color) {
        Ok(bmp) => Some(ui.image(&bmp).size(size_px, size_px).response()),
        Err(_) => None,
    }
}

/// Renders a platform logo icon tinted with its brand color.
pub fn platform_icon(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    theme: &ResolvedTheme,
    platform: Platform,
    size_px: f32,
) -> Option<Response> {
    let color = theme.platform_colors.for_platform(platform);
    ui_icon(
        ui,
        icon_cache,
        UiIcon::for_platform(platform),
        size_px,
        color,
    )
}

/// 1px horizontal hairline divider backed by native `cpui::Ui::separator`.
pub fn hairline_h(ui: &mut Ui<'_>, color: Color) {
    let base = ui.theme();
    if base.border == color {
        ui.separator();
    } else {
        ui.with_theme(
            Theme {
                border: color,
                ..base
            },
            |ui| {
                ui.separator();
            },
        );
    }
}

/// 1px vertical hairline divider backed by native `cpui::Ui::vertical_separator`.
pub fn hairline_v(ui: &mut Ui<'_>, height: f32, color: Color) {
    let base = ui.theme();
    ui.column().h(height).children(|ui| {
        if base.border == color {
            ui.vertical_separator();
        } else {
            ui.with_theme(
                Theme {
                    border: color,
                    ..base
                },
                |ui| {
                    ui.vertical_separator();
                },
            );
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionButtonVariant {
    Default,
    Accent,
    Danger,
    Ghost,
}

fn action_button_colors(
    theme: &ResolvedTheme,
    variant: ActionButtonVariant,
) -> (Color, Color, Color, Option<Color>) {
    match variant {
        ActionButtonVariant::Default => {
            (theme.fill, theme.fill_hover, theme.text, Some(theme.border))
        }
        ActionButtonVariant::Accent => (
            theme.accent.tint15,
            theme.accent.tint25,
            theme.link,
            Some(theme.accent.tint45),
        ),
        ActionButtonVariant::Danger => (
            theme.semantic.error.alpha(0.16),
            theme.semantic.error.alpha(0.28),
            theme.danger_text,
            Some(theme.semantic.error.alpha(0.45)),
        ),
        ActionButtonVariant::Ghost => (
            Color::hex(0x000000).alpha(0.0),
            theme.fill_hover,
            theme.text2,
            None,
        ),
    }
}

/// Renders a native `cpui::Ui::button` with exact custom background, hover, foreground, border,
/// padding, font size, corner radius, and optional leading icon bitmap.
#[allow(clippy::too_many_arguments)]
pub fn styled_button(
    ui: &mut Ui<'_>,
    label: &str,
    bg: Color,
    hover_bg: Color,
    fg: Color,
    border: Option<Color>,
    pad_x: f32,
    pad_y: f32,
    font_size: f32,
    radius: f32,
    disabled: bool,
    full_width: bool,
    icon: Option<&cpui::Bitmap>,
) -> Response {
    let base = ui.theme();
    let scaled_font = base.text_size(font_size);
    let height = (pad_y * 2.0 + scaled_font * 1.25).round().max(18.0);
    // `Button` uses `Size::Medium` padding = `t.spacing * 1.75` and icon gap = `t.spacing * 0.75`.
    let spacing = (pad_x / 1.75).max(2.0);
    let (variant, scoped) = if let Some(bc) = border {
        (
            ButtonVariant::Outline,
            Theme {
                surface: bg,
                muted: hover_bg,
                foreground: fg,
                border_strong: bc,
                font_size: scaled_font,
                control_height: height,
                spacing,
                radius,
                disabled_opacity: 0.45,
                ..base
            },
        )
    } else if bg.a <= 0.0 {
        (
            ButtonVariant::Ghost,
            Theme {
                muted: hover_bg,
                foreground: fg,
                font_size: scaled_font,
                control_height: height,
                spacing,
                radius,
                disabled_opacity: 0.45,
                ..base
            },
        )
    } else {
        (
            ButtonVariant::Primary,
            Theme {
                accent: bg,
                accent_hover: hover_bg,
                accent_active: hover_bg,
                accent_foreground: fg,
                font_size: scaled_font,
                control_height: height,
                spacing,
                radius,
                disabled_opacity: 0.45,
                ..base
            },
        )
    };

    let resp = ui.with_theme(scoped, |ui| {
        ui.button(label)
            .variant(variant)
            .disabled(disabled)
            .when(full_width, |b| b.w_fill())
            .when_some(icon, |b, bmp| b.icon(bmp))
            .response()
    });
    if !disabled && resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp
}

/// GPUIX-styled button backed by native `cpui::Ui::button`.
pub fn action_button(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    label: &str,
    variant: ActionButtonVariant,
    disabled: bool,
) -> Response {
    action_button_with_padding(ui, theme, label, variant, disabled, 12.0, 8.0)
}

/// Same as [`action_button`] with explicit horizontal/vertical padding.
pub fn action_button_with_padding(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    label: &str,
    variant: ActionButtonVariant,
    disabled: bool,
    pad_x: f32,
    pad_y: f32,
) -> Response {
    let (bg, hover_bg, fg, border_color) = action_button_colors(theme, variant);
    styled_button(
        ui,
        label,
        bg,
        hover_bg,
        fg,
        border_color,
        pad_x,
        pad_y,
        12.0,
        7.0,
        disabled,
        false,
        None,
    )
}

/// Full-width action button backed by native `cpui::Ui::button`.
pub fn action_button_fill(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    label: &str,
    variant: ActionButtonVariant,
    disabled: bool,
) -> Response {
    let (bg, hover_bg, fg, border_color) = action_button_colors(theme, variant);
    styled_button(
        ui,
        label,
        bg,
        hover_bg,
        fg,
        border_color,
        12.0,
        8.0,
        12.0,
        7.0,
        disabled,
        true,
        None,
    )
}

/// GPUIX-styled button with a leading monochrome icon, backed by native `cpui::Ui::button`.
#[allow(clippy::too_many_arguments)]
pub fn action_button_with_icon(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    theme: &ResolvedTheme,
    icon: UiIcon,
    label: &str,
    variant: ActionButtonVariant,
    disabled: bool,
    full_width: bool,
) -> Response {
    let (bg, hover_bg, fg, border_color) = action_button_colors(theme, variant);
    let scale = ui.scale_factor();
    let bmp = icon_cache.get_color(icon, 14.0, scale, fg).ok();
    styled_button(
        ui,
        label,
        bg,
        hover_bg,
        fg,
        border_color,
        12.0,
        8.0,
        12.0,
        7.0,
        disabled,
        full_width,
        bmp.as_ref(),
    )
}

/// Square icon button (`w x h`, `rounded(radius)`) backed by native `cpui::Ui::button`.
#[allow(clippy::too_many_arguments)]
pub fn icon_button(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    theme: &ResolvedTheme,
    icon: UiIcon,
    box_size: f32,
    icon_size: f32,
    radius: f32,
    active: bool,
    disabled: bool,
    tooltip: Option<&str>,
) -> Response {
    let bg = if active {
        theme.accent.tint15
    } else {
        Color::hex(0x000000).alpha(0.0)
    };
    let fg = if active { theme.link } else { theme.text2 };
    let hover_bg = if active {
        theme.accent.tint20
    } else {
        theme.fill_hover
    };
    icon_button_colored(
        ui, icon_cache, icon, box_size, icon_size, radius, bg, hover_bg, fg, None, disabled,
        tooltip,
    )
}

/// Fully styled square icon button backed by native `cpui::Ui::button`.
#[allow(clippy::too_many_arguments)]
pub fn icon_button_colored(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    icon: UiIcon,
    box_size: f32,
    icon_size: f32,
    radius: f32,
    bg: Color,
    hover_bg: Color,
    fg: Color,
    border: Option<Color>,
    disabled: bool,
    tooltip: Option<&str>,
) -> Response {
    let scale = ui.scale_factor();
    let bmp = icon_cache.get_color(icon, icon_size, scale, fg).ok();
    let base = ui.theme();
    // Native `Button` draws its icon at `font_size + 2.0`.
    let icon_font = (icon_size - 2.0).max(4.0);
    let (variant, scoped) = if let Some(bc) = border {
        (
            ButtonVariant::Outline,
            Theme {
                surface: bg,
                muted: hover_bg,
                foreground: fg,
                border_strong: bc,
                control_height: box_size,
                font_size: icon_font,
                radius,
                disabled_opacity: 0.4,
                ..base
            },
        )
    } else if bg.a <= 0.0 {
        (
            ButtonVariant::Ghost,
            Theme {
                muted: hover_bg,
                foreground: fg,
                control_height: box_size,
                font_size: icon_font,
                radius,
                disabled_opacity: 0.4,
                ..base
            },
        )
    } else {
        (
            ButtonVariant::Primary,
            Theme {
                accent: bg,
                accent_hover: hover_bg,
                accent_active: hover_bg,
                accent_foreground: fg,
                control_height: box_size,
                font_size: icon_font,
                radius,
                disabled_opacity: 0.4,
                ..base
            },
        )
    };

    let aria_label = tooltip.unwrap_or("");
    let resp = ui.with_theme(scoped, |ui| {
        if let Some(bmp) = bmp.as_ref() {
            if let Some(tip) = tooltip {
                ui.button(tip)
                    .variant(variant)
                    .icon(bmp)
                    .icon_only()
                    .disabled(disabled)
                    .tooltip(tip)
                    .response()
            } else {
                ui.button(aria_label)
                    .variant(variant)
                    .icon(bmp)
                    .icon_only()
                    .disabled(disabled)
                    .tooltip(format!("{icon:?}"))
                    .response()
            }
        } else {
            ui.button(aria_label)
                .variant(variant)
                .disabled(disabled)
                .when_some(tooltip, |b, tip| b.tooltip(tip))
                .response()
        }
    });
    if !disabled && resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp
}

/// GPUIX `ChatPaneHeader` `22x22` action button (`rounded(4)`, `14px` icon) backed by native
/// `cpui::Ui::button`.
pub fn header_icon_button(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    theme: &ResolvedTheme,
    icon: UiIcon,
    active: bool,
    tooltip: &str,
) -> Response {
    let bg = if active {
        theme.fill_hover
    } else {
        Color::hex(0x000000).alpha(0.0)
    };
    let fg = if active {
        theme.accent.primary
    } else {
        theme.text2
    };
    icon_button_colored(
        ui,
        icon_cache,
        icon,
        22.0,
        14.0,
        4.0,
        bg,
        theme.fill_hover,
        fg,
        None,
        false,
        Some(tooltip),
    )
}

/// GPUIX-styled switch toggle backed by native `cpui::Ui::switch`.
pub fn switch_toggle(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    value: &mut bool,
    _small: bool,
) -> bool {
    let base = ui.theme();
    let scoped = Theme {
        accent: theme.accent.primary,
        accent_hover: theme.accent.primary,
        accent_foreground: theme.accent.on_primary,
        border_strong: theme.scrollbar,
        muted_foreground: theme.text2,
        switch_thumb_off: theme.text2,
        ..base
    };
    let resp = ui.with_theme(scoped, |ui| ui.switch(value, "").response());
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.changed()
}

/// Interactive horizontal slider bar (`min..=max`) backed by native `cpui::Ui::slider`.
pub fn slider_bar(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    value: &mut f32,
    min: f32,
    max: f32,
    width: f32,
) -> bool {
    let base = ui.theme();
    let scoped = Theme {
        muted: theme.surface2,
        accent: theme.accent.primary,
        surface: Color::hex(0xFFFFFF),
        border_strong: theme.border,
        ..base
    };
    let resp = ui.with_theme(scoped, |ui| {
        ui.slider(value, min..=max).w(width).min_h(20.0).response()
    });
    if resp.hovered() || resp.pressed() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp.changed()
}

/// Progress bar (`0.0..=1.0`) backed by native `cpui::Ui::progress`.
pub fn progress_bar(ui: &mut Ui<'_>, theme: &ResolvedTheme, fraction: f64, width: f32) {
    let base = ui.theme();
    let scoped = Theme {
        muted: theme.fill,
        accent: theme.accent.primary,
        ..base
    };
    ui.with_theme(scoped, |ui| {
        ui.progress(fraction.clamp(0.0, 1.0)).w(width);
    });
}

/// Segmented toggle group (`&[(value, label)]`) backed by native `cpui::Ui::segmented`.
pub fn toggle_group<T: Copy + PartialEq>(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let base = ui.theme();
    let font_px = base.text_size(12.0);
    let height = (font_px * 1.25 + 12.0).round().max(26.0);
    let scoped = Theme {
        muted: theme.surface2,
        surface: theme.accent.tint20,
        foreground: theme.accent.primary,
        muted_foreground: theme.text2,
        shadow: Color::hex(0x000000).alpha(0.0),
        font_size_sm: font_px,
        control_height_sm: height,
        spacing: 7.0,
        radius: 7.0,
        radius_sm: 6.0,
        ..base
    };
    let mut changed = false;
    let mut hovered = false;
    ui.row().rounded(8).border(1, theme.border).children(|ui| {
        ui.with_theme(scoped, |ui| {
            changed = ui.segmented(current).small().children(|group| {
                for &(val, label) in options {
                    hovered |= group.item(val, label).hovered();
                }
            });
        });
    });
    if hovered {
        ui.set_cursor(CursorIcon::Pointer);
    }
    changed
}

fn form_input_theme(ui: &Ui<'_>, theme: &ResolvedTheme, radius: f32) -> Theme {
    let base = ui.theme();
    Theme {
        surface: theme.surface2,
        border: theme.border,
        border_strong: theme.border,
        accent: theme.link,
        foreground: theme.text,
        muted_foreground: theme.text2,
        ring: theme.link.alpha(0.22),
        radius,
        control_height: (base.font_size * 1.25 + 12.0).round().max(28.0),
        spacing: 8.0,
        ..base
    }
}

/// Framed GPUIX `FormInput` backed directly by native framed `cpui::Ui::text_input`.
pub fn form_input(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    value: &mut String,
    placeholder: &str,
) -> Response {
    let scoped = form_input_theme(ui, theme, 6.0);
    ui.with_theme(scoped, |ui| {
        ui.text_input(value)
            .placeholder(placeholder)
            .w_fill()
            .response()
    })
}

/// Framed GPUIX `FormInput` with `.autofocus()` and optional one-shot focus trigger on open.
pub fn form_input_autofocus(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    value: &mut String,
    placeholder: &str,
    focus_now: &mut bool,
) -> Response {
    let scoped = form_input_theme(ui, theme, 6.0);
    let resp = ui.with_theme(scoped, |ui| {
        ui.text_input(value)
            .placeholder(placeholder)
            .autofocus()
            .w_fill()
            .response()
    });
    if *focus_now {
        *focus_now = false;
        ui.focus(&resp);
    }
    resp
}

/// Framed search input with leading search icon and built-in clear button, backed by native
/// `cpui::Ui::text_input`.
#[allow(clippy::too_many_arguments)]
pub fn search_input(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    theme: &ResolvedTheme,
    value: &mut String,
    placeholder: &str,
    radius: f32,
    autofocus: bool,
) -> Response {
    let scale = ui.scale_factor();
    let search_bmp = icon_cache
        .get_color(UiIcon::Search, 15.0, scale, theme.text2)
        .ok();
    let scoped = Theme {
        accent: theme.accent.primary,
        ..form_input_theme(ui, theme, radius)
    };
    ui.with_theme(scoped, |ui| {
        ui.text_input(value)
            .placeholder(placeholder)
            .when_some(search_bmp.as_ref(), |i, bmp| i.icon(bmp))
            .clearable()
            .when(autofocus, |i| i.autofocus())
            .w_fill()
            .response()
    })
}

/// Framed password input with built-in reveal toggle, backed by native `cpui::Ui::text_input`.
pub fn password_input(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    value: &mut String,
    placeholder: &str,
) -> Response {
    let scoped = form_input_theme(ui, theme, 6.0);
    ui.with_theme(scoped, |ui| {
        ui.text_input(value)
            .placeholder(placeholder)
            .password()
            .revealable()
            .w_fill()
            .response()
    })
}

/// Native `cpui::Ui::checkbox` styled with TwirChat's theme tokens.
pub fn checkbox_input(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    checked: &mut bool,
    label: &str,
) -> Response {
    let base = ui.theme();
    let scoped = Theme {
        surface: theme.bg,
        border_strong: theme.border,
        muted_foreground: theme.text2,
        accent: theme.accent.primary,
        accent_hover: theme.accent.primary,
        accent_foreground: theme.accent.on_primary,
        foreground: theme.text,
        radius_sm: 4.0,
        font_size: base.text_size(12.0),
        ..base
    };
    let resp = ui.with_theme(scoped, |ui| ui.checkbox(checked, label).response());
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp
}

/// Native `cpui::Ui::badge` styled with explicit pill colors and optional 1px border.
pub fn badge_pill(
    ui: &mut Ui<'_>,
    text: &str,
    bg: Color,
    fg: Color,
    border: Option<Color>,
    font_size: f32,
) -> Response {
    let base = ui.theme();
    let scoped = Theme {
        muted: bg,
        foreground: fg,
        font_size_sm: base.text_size(font_size),
        ..base
    };
    if let Some(bc) = border {
        ui.row()
            .rounded_full()
            .border(1, bc)
            .children(|ui| ui.with_theme(scoped, |ui| ui.badge(text).response()))
    } else {
        ui.with_theme(scoped, |ui| ui.badge(text).response())
    }
}

/// Native `cpui::Ui::alert` styled to TwirChat's theme colors.
pub fn alert_banner(ui: &mut Ui<'_>, theme: &ResolvedTheme, tone: Tone, text: &str) -> Response {
    let base = ui.theme();
    let scoped = Theme {
        background: theme.bg,
        foreground: theme.text,
        muted: theme.surface2,
        accent: theme.accent.primary,
        success: theme.semantic.success,
        warning: theme.semantic.warning,
        danger: theme.semantic.error,
        font_size: base.text_size(12.0),
        radius: 8.0,
        ..base
    };
    ui.with_theme(scoped, |ui| ui.alert(text).tone(tone).response())
}

/// Returns a `cpui::Theme` tailored for native `dropdown_menu` / `context_menu` popups.
pub fn dropdown_menu_theme(ui: &Ui<'_>, theme: &ResolvedTheme) -> Theme {
    let base = ui.theme();
    Theme {
        surface: theme.popover,
        border: theme.border,
        muted: theme.fill_hover,
        foreground: theme.text,
        muted_foreground: theme.text2,
        danger: theme.danger_text,
        accent: theme.accent.primary,
        radius: 8.0,
        radius_sm: 4.0,
        row_height: 28.0,
        font_size: base.text_size(12.0),
        font_size_sm: base.text_size(11.0),
        disabled_opacity: 0.4,
        ..base
    }
}

/// Native `cpui::Ui::color_picker` + hex input + quick preset swatches for tab colors, highlights,
/// and custom themes.
pub fn color_picker_widget(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    hex_value: &mut String,
    presets: &[&str],
) -> bool {
    let mut changed = false;
    let preset_colors: Vec<Color> = presets.iter().filter_map(|hex| parse_color(hex)).collect();
    let mut picked = parse_color(hex_value).unwrap_or(theme.accent.primary);
    let picker_theme = form_input_theme(ui, theme, 6.0);

    ui.column().w_fill().gap(6).children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let picker_resp = ui.with_theme(picker_theme, |ui| {
                ui.color_picker(&mut picked)
                    .presets(&preset_colors)
                    .response()
            });
            if picker_resp.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if picker_resp.changed() {
                *hex_value = format_hex_rgb(picked);
                changed = true;
            }
            let r = form_input(ui, theme, hex_value, "#a78bfa");
            if r.changed() {
                changed = true;
            }
        });
        ui.flow().w_fill().gap(5).children(|ui| {
            for &swatch_hex in presets {
                let swatch = parse_color(swatch_hex).unwrap_or(theme.accent.primary);
                let selected = hex_value.eq_ignore_ascii_case(swatch_hex);
                let (_, resp) = ui
                    .row()
                    .size(20, 20)
                    .rounded(5)
                    .bg(swatch)
                    .border(
                        if selected { 2 } else { 1 },
                        if selected {
                            Color::hex(0xFFFFFF)
                        } else {
                            theme.hairline
                        },
                    )
                    .children_with_response(|_| {});
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() {
                    *hex_value = swatch_hex.to_string();
                    changed = true;
                }
            }
        });
    });
    changed
}

/// Formats a `cpui::Color` as lowercase `#rrggbb`.
pub fn format_hex_rgb(color: Color) -> String {
    let r = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Formats a `cpui::Color` as lowercase `#rrggbb` (or `#rrggbbaa` when translucent).
pub fn format_hex_rgba(color: Color) -> String {
    let r = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = (color.a.clamp(0.0, 1.0) * 255.0).round() as u8;
    if a == 255 {
        format!("#{r:02x}{g:02x}{b:02x}")
    } else {
        format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}

/// Returns `true` when the primary mouse button was pressed outside every rect in `rects`.
///
/// Use this instead of `ui.input().pressed && !resp.hovered()` for `ui.overlay` / `ui.overlay_for`
/// popups, because CPUI's `Mode::Overlay` does not propagate child widget hover into the overlay's
/// `Response::hovered()`.
pub fn clicked_outside_rects(ui: &Ui<'_>, rects: &[Rect]) -> bool {
    if !ui.input().pressed {
        return false;
    }
    if rects.first().is_some_and(|r| r.w <= 0.0 || r.h <= 0.0) {
        return false;
    }
    ui.input()
        .pointer
        .is_some_and(|(px, py)| !rects.iter().any(|r| r.contains(px, py)))
}

/// Modal dialog wrapper with `rgba(0,0,0,0.6)` dimming scrim, centered `#211f28` `rounded(14)` card,
/// `#34323f` border, and Escape / backdrop-click dismissal. Returns `true` if dismissed.
pub fn modal_backdrop_and_card(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    width: f32,
    title: &str,
    icon_cache: &mut IconCache,
    body: impl FnOnce(&mut Ui<'_>, &mut IconCache),
) -> bool {
    let mut dismissed = ui.take_key(Key::Escape);
    let (win_w, win_h) = ui.window_size();
    let card_w = width.min((win_w - 32.0).max(260.0));
    let max_h = (win_h * 0.85).max(200.0);

    ui.overlay(Place::Fill)
        .fill()
        .bg(theme.semantic.backdrop)
        .center()
        .children(|ui| {
            let (_, card_resp) = ui
                .column()
                .w(card_w)
                .max_h(max_h)
                .bg(theme.dialog)
                .border(1, theme.dialog_border)
                .rounded(14)
                .shadow_lg()
                .overflow_hidden()
                .children_with_response(|ui| {
                    // Header
                    ui.row()
                        .w_fill()
                        .px(16)
                        .py(12)
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.text(title)
                                .text_size(14)
                                .font_semibold()
                                .text_color(theme.text);
                            let close_resp = icon_button(
                                ui,
                                icon_cache,
                                theme,
                                UiIcon::Close,
                                24.0,
                                14.0,
                                5.0,
                                false,
                                false,
                                Some("Close"),
                            );
                            if close_resp.clicked() {
                                dismissed = true;
                            }
                        });
                    hairline_h(ui, theme.border);
                    body(ui, icon_cache);
                });
            if clicked_outside_rects(ui, &[card_resp.rect()]) {
                dismissed = true;
            }
        });
    dismissed
}

/// Reusable context/dropdown menu item row (`icon 14px + label 12px`).
pub fn menu_item_row(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    theme: &ResolvedTheme,
    icon: Option<UiIcon>,
    label: &str,
    danger: bool,
) -> Response {
    menu_item_row_enabled(ui, icon_cache, theme, icon, label, danger, true)
}

/// Reusable context/dropdown menu item row with explicit enabled/disabled state.
pub fn menu_item_row_enabled(
    ui: &mut Ui<'_>,
    icon_cache: &mut IconCache,
    theme: &ResolvedTheme,
    icon: Option<UiIcon>,
    label: &str,
    danger: bool,
    enabled: bool,
) -> Response {
    let fg = if danger {
        theme.danger_text
    } else {
        theme.text
    };
    let icon_fg = if danger {
        theme.danger_text
    } else {
        theme.text2
    };
    let hover_bg = if danger {
        theme.semantic.error.alpha(0.15)
    } else {
        theme.fill_hover
    };
    let mut row = ui
        .row()
        .w_fill()
        .px(10)
        .py(6)
        .gap(8)
        .rounded(4)
        .items_center();
    if enabled {
        row = row.hover(|s| s.bg(hover_bg));
    } else {
        row = row.opacity(0.4);
    }
    let (_, resp) = row.children_with_response(|ui| {
        if let Some(ic) = icon {
            ui_icon(ui, icon_cache, ic, 14.0, icon_fg);
        }
        ui.text(label).text_size(12).text_color(fg).truncate();
    });
    if enabled && resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp
}

/// Renders a circular avatar (either pre-masked decoded bitmap from `ImageCache` or native
/// `cpui::Ui::avatar` circle with centered initials).
#[allow(clippy::too_many_arguments)]
pub fn avatar_circle(
    ui: &mut Ui<'_>,
    image_cache: &mut ImageCache,
    rt_handle: Option<&tokio::runtime::Handle>,
    avatar_url: Option<&str>,
    author_name: &str,
    author_color: Option<&str>,
    size_px: f32,
) {
    let scale = ui.scale_factor();
    let req_px = ((size_px * scale).round() as u32).clamp(16, 128);
    if let Some(url) = avatar_url
        && !url.is_empty()
        && let Some(bmp) = image_cache.get_or_request_avatar(url, req_px, rt_handle)
    {
        ui.image(&bmp).size(size_px, size_px);
        return;
    }

    let bg = author_color
        .and_then(parse_color)
        .unwrap_or_else(|| fallback_avatar_color(author_name));
    let initials = avatar_initials(author_name);
    ui.avatar(initials)
        .size(size_px)
        .bg(bg)
        .text_color(Color::hex(0xFFFFFF).alpha(0.92))
        .aria_label(author_name);
}

fn avatar_initials(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return "?".to_string();
    }
    let mut chars = trimmed.chars();
    chars.next().unwrap_or('?').to_uppercase().to_string()
}

fn fallback_avatar_color(name: &str) -> Color {
    const PALETTE: [u32; 8] = [
        0xE04F5F, 0x3B82F6, 0x10B981, 0xD97706, 0x8B5CF6, 0xEC4899, 0x06B6D4, 0x6366F1,
    ];
    let mut hash = 0usize;
    for b in name.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(usize::from(b));
    }
    Color::hex(PALETTE[hash % PALETTE.len()])
}

/// Formats a reply preview snippet, truncating messages longer than 80 graphemes to 80 graphemes
/// followed by `"..."` (matching GPUIX's reply preview bar).
pub fn format_reply_preview_snippet(text: &str) -> String {
    let mut graphemes = text.graphemes(true);
    let head: String = graphemes.by_ref().take(80).collect();
    if graphemes.next().is_some() {
        format!("{head}...")
    } else {
        head
    }
}

pub use crate::domain::{format_author_name, format_timestamp, format_viewer_count};

/// Resolves a WCAG AA 4.5:1 contrast-lifted author color against `theme.bg`.
pub fn resolve_author_color(author: &ChatAuthor, theme: &ResolvedTheme) -> Color {
    match author.color.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(hex) => readable_color_on(hex, theme.bg),
        None => theme.text,
    }
}
