use chrono::{Local, TimeZone, Utc};
use cpui::{Color, CursorIcon, Key, Place, Rect, Response, Ui};
use unicode_segmentation::UnicodeSegmentation;

use crate::assets::{IconCache, UiIcon};
use crate::cosmetics::ImageCache;
use crate::model::{ChatAuthor, Platform, TimestampFormat, UsernameDisplayMode};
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

/// 1px horizontal hairline divider (workaround for CPUI's 4-sided-only `Style.border`).
pub fn hairline_h(ui: &mut Ui<'_>, color: Color) {
    ui.row().w_fill().h(1).bg(color);
}

/// 1px vertical hairline divider.
pub fn hairline_v(ui: &mut Ui<'_>, height: f32, color: Color) {
    ui.column().w(1).h(height).bg(color);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionButtonVariant {
    Default,
    Accent,
    Danger,
    Ghost,
}

/// GPUIX-styled button (`fill`/`fillHover` default, `accent.tint15` + `accent.tint45` border for accent).
pub fn action_button(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    label: &str,
    variant: ActionButtonVariant,
    disabled: bool,
) -> Response {
    let (bg, hover_bg, fg, border_color) = match variant {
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
    };

    let mut box_el = ui.row().px(12).py(6).gap(6).rounded(7).bg(bg).center();
    if let Some(bc) = border_color {
        box_el = box_el.border(1, bc);
    }
    if disabled {
        box_el = box_el.opacity(0.45);
    } else {
        box_el = box_el.hover(|s| s.bg(hover_bg));
    }
    let (_, resp) = box_el.children_with_response(|ui| {
        ui.text(label).text_size(12).font_medium().text_color(fg);
    });
    if !disabled && resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp
}

/// Square icon button (`w x h`, `rounded(radius)`).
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

    let mut container = ui
        .row()
        .size(box_size, box_size)
        .rounded(radius)
        .bg(bg)
        .center();
    if disabled {
        container = container.opacity(0.4);
    } else {
        container = container.hover(|s| s.bg(hover_bg));
    }
    let (_, resp) = container.children_with_response(|ui| {
        ui_icon(ui, icon_cache, icon, icon_size, fg);
    });
    if !disabled && resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    if let Some(tip) = tooltip {
        ui.tooltip(&resp, tip);
    }
    resp
}

/// GPUIX `ChatPaneHeader` `22x22` action button (`rounded(4)`, `14px` icon).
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
    let (_, resp) = ui
        .row()
        .size(22, 22)
        .rounded(4)
        .bg(bg)
        .center()
        .hover(|s| s.bg(theme.fill_hover))
        .children_with_response(|ui| {
            ui_icon(ui, icon_cache, icon, 14.0, fg);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tooltip);
    resp
}

/// GPUIX-styled switch toggle (`40x22` default or `34x19` compact).
pub fn switch_toggle(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    value: &mut bool,
    small: bool,
) -> bool {
    let (w, h, knob) = if small {
        (34.0, 19.0, 13.0)
    } else {
        (40.0, 22.0, 16.0)
    };
    let pad = (h - knob) * 0.5;
    let track_bg = if *value {
        theme.accent.primary
    } else {
        theme.scrollbar
    };
    let knob_bg = if *value {
        theme.accent.on_primary
    } else {
        theme.text2
    };
    let knob_x = if *value { w - knob - pad } else { pad };
    let (_, resp) = ui
        .stack()
        .size(w, h)
        .rounded_full()
        .bg(track_bg)
        .children_with_response(|ui| {
            ui.row()
                .absolute()
                .left(knob_x)
                .top(pad)
                .size(knob, knob)
                .rounded_full()
                .bg(knob_bg);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    if resp.clicked() {
        *value = !*value;
        true
    } else {
        false
    }
}

/// Interactive horizontal slider bar (`min..=max`).
pub fn slider_bar(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    value: &mut f32,
    min: f32,
    max: f32,
    width: f32,
) -> bool {
    let span = (max - min).max(1e-5);
    let ratio = ((*value - min) / span).clamp(0.0, 1.0);
    let fill_w = (width * ratio).clamp(0.0, width);
    let (_, resp) = ui
        .stack()
        .size(width, 20.0)
        .items_center()
        .children_with_response(|ui| {
            ui.row().w(width).h(4).rounded_full().bg(theme.surface2);
            ui.row()
                .absolute()
                .left(0)
                .top(8)
                .w(fill_w)
                .h(4)
                .rounded_full()
                .bg(theme.accent.primary);
            ui.row()
                .absolute()
                .left((fill_w - 6.0).clamp(0.0, width - 12.0))
                .top(4)
                .size(12, 12)
                .rounded_full()
                .bg(Color::hex(0xFFFFFF))
                .border(1, theme.accent.primary);
        });
    if resp.hovered() || resp.pressed() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    if resp.pressed()
        && let Some((px, _)) = ui.input().pointer
    {
        let rect = resp.rect();
        if rect.w > 1.0 {
            let t = ((px - rect.x) / rect.w).clamp(0.0, 1.0);
            let next = min + t * span;
            if (next - *value).abs() > 1e-4 {
                *value = next;
                return true;
            }
        }
    }
    false
}

/// Segmented toggle group (`&[(value, label)]`) matching GPUIX `ToggleGroup`.
pub fn toggle_group<T: Copy + PartialEq>(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    let count = options.len();
    ui.row()
        .rounded(8)
        .bg(theme.surface2)
        .border(1, theme.border)
        .items_stretch()
        .children(|ui| {
            for (idx, &(val, label)) in options.iter().enumerate() {
                if idx > 0 {
                    ui.column().w(1).h_fill().bg(theme.border);
                }
                let active = *current == val;
                let bg = if active {
                    theme.accent.tint20
                } else {
                    Color::hex(0x000000).alpha(0.0)
                };
                let fg = if active {
                    theme.accent.primary
                } else {
                    theme.text2
                };
                let mut seg = ui.row().px(12).py(5).bg(bg).center().hover(|s| {
                    s.bg(if active {
                        theme.accent.tint25
                    } else {
                        theme.fill_hover
                    })
                });
                if idx == 0 {
                    seg = seg.rounded_l(7);
                }
                if idx + 1 == count {
                    seg = seg.rounded_r(7);
                }
                let (_, resp) = seg.children_with_response(|ui| {
                    ui.text(label).text_size(12).font_medium().text_color(fg);
                });
                if resp.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if resp.clicked() && !active {
                    *current = val;
                    changed = true;
                }
            }
        });
    changed
}

/// Framed GPUIX `FormInput` (`bg: surface2`, `border: border`, focused `border: link`).
pub fn form_input(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    value: &mut String,
    placeholder: &str,
) -> Response {
    let mut input_resp: Option<Response> = None;
    ui.row()
        .w_fill()
        .px(10)
        .py(6)
        .rounded(6)
        .bg(theme.surface2)
        .border(1, theme.border)
        .focus_within(|s| s.border(1, theme.link))
        .children(|ui| {
            let r = ui
                .text_input(value)
                .placeholder(placeholder)
                .unframed()
                .w_fill()
                .response();
            input_resp = Some(r);
        });
    input_resp.expect("form_input always renders text_input")
}

/// Framed GPUIX `FormInput` with `.autofocus()` and optional one-shot focus trigger on open.
pub fn form_input_autofocus(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    value: &mut String,
    placeholder: &str,
    focus_now: &mut bool,
) -> Response {
    let mut input_resp: Option<Response> = None;
    ui.row()
        .w_fill()
        .px(10)
        .py(6)
        .rounded(6)
        .bg(theme.surface2)
        .border(1, theme.border)
        .focus_within(|s| s.border(1, theme.link))
        .children(|ui| {
            let r = ui
                .text_input(value)
                .placeholder(placeholder)
                .autofocus()
                .unframed()
                .w_fill()
                .response();
            input_resp = Some(r);
        });
    let resp = input_resp.expect("form_input_autofocus always renders text_input");
    if *focus_now {
        *focus_now = false;
        ui.focus(&resp);
    }
    resp
}

/// Swatch + hex input color picker widget for tab colors, highlights, and custom themes.
pub fn color_picker_widget(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    hex_value: &mut String,
    presets: &[&str],
) -> bool {
    let mut changed = false;
    ui.column().w_fill().gap(6).children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let preview = parse_color(hex_value).unwrap_or(theme.accent.primary);
            ui.row()
                .size(24, 24)
                .rounded(5)
                .bg(preview)
                .border(1, theme.hairline);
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

/// Renders a circular avatar (either pre-masked decoded bitmap from `ImageCache` or author-colored
/// circle with centered bold white initials — exact GPUIX `Avatar.tsx` match!).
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
    let font_sz = if size_px >= 24.0 { 11 } else { 8 };
    ui.row()
        .size(size_px, size_px)
        .rounded_full()
        .bg(bg)
        .center()
        .children(|ui| {
            ui.text(initials)
                .text_size(font_sz)
                .font_bold()
                .text_color(Color::hex(0xFFFFFF).alpha(0.92));
        });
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

/// Formats a viewer count identically to GPUIX (`14.3K`, `1.2M`, or raw integer).
pub fn format_viewer_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

/// Formats a Unix millisecond timestamp according to `TimestampFormat`.
pub fn format_timestamp(timestamp_ms: i64, fmt: TimestampFormat) -> String {
    let Some(utc) = Utc.timestamp_millis_opt(timestamp_ms).single() else {
        return String::new();
    };
    let local = utc.with_timezone(&Local);
    match fmt {
        TimestampFormat::HhMmSs24 => local.format("%H:%M:%S").to_string(),
        TimestampFormat::HhMm24 => local.format("%H:%M").to_string(),
        TimestampFormat::HhMmSsMillis24 => local.format("%H:%M:%S%.3f").to_string(),
        TimestampFormat::HhMm12 => local.format("%I:%M %p").to_string(),
        TimestampFormat::HhMmSs12 => local.format("%I:%M:%S %p").to_string(),
    }
}

/// Formats author display name according to `UsernameDisplayMode` + optional user alias.
pub fn format_author_name(
    author: &ChatAuthor,
    mode: UsernameDisplayMode,
    alias: Option<&str>,
) -> String {
    if let Some(a) = alias.filter(|s| !s.is_empty()) {
        return a.to_string();
    }
    let display = author.display_name.trim();
    let login = author.username.as_deref().map(str::trim).unwrap_or("");
    if login.is_empty() || display.eq_ignore_ascii_case(login) {
        return if display.is_empty() {
            login.to_string()
        } else {
            display.to_string()
        };
    }
    match mode {
        UsernameDisplayMode::LocalizedAndUsername => format!("{display} ({login})"),
        UsernameDisplayMode::Localized => display.to_string(),
        UsernameDisplayMode::Username => login.to_string(),
    }
}

/// Resolves a WCAG AA 4.5:1 contrast-lifted author color against `theme.bg`.
pub fn resolve_author_color(author: &ChatAuthor, theme: &ResolvedTheme) -> Color {
    match author.color.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(hex) => readable_color_on(hex, theme.bg),
        None => theme.text,
    }
}
