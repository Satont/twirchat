use std::sync::OnceLock;

use cpui::{Color, Rect, Ui};

use crate::assets::UiIcon;
use crate::runtime::AppRuntime;
use crate::theme::ResolvedTheme;
use crate::ui::state::UiState;
use crate::ui::widgets::ui_icon;

/// Standard Windows 11 caption button width in logical pixels (matching GPUIX `WindowTitleBar.tsx`).
pub const WINDOWS_CAPTION_BUTTON_WIDTH: f32 = 46.0;
/// Height of the integrated Windows header controls in the main window top bar.
pub const WINDOWS_HEADER_CONTROL_HEIGHT: f32 = 36.0;
/// Guaranteed draggable spacer between wrapped tabs and the Windows caption buttons.
pub const WINDOWS_TITLEBAR_DRAG_SPACER_WIDTH: f32 = 24.0;
/// Standard Windows 11 close button hover fill (`#c42b1c`).
pub const WINDOWS_CLOSE_HOVER_BG: Color = Color::hex(0xC42B1C);
/// Standard Windows 11 close button pressed fill (`#b32619`).
pub const WINDOWS_CLOSE_ACTIVE_BG: Color = Color::hex(0xB32619);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowChromeStyle {
    Native,
    Windows,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WindowControlRects {
    pub minimize: Rect,
    pub maximize: Rect,
    pub close: Rect,
}

/// Resolves whether the shell renders custom Windows caption controls and titlebar drag region.
///
/// Real Windows uses custom chrome by default; non-Windows hosts may opt into preview chrome via
/// `TWIRCHAT_WINDOW_CHROME=windows`, and Windows may opt back into the system frame via
/// `TWIRCHAT_WINDOW_CHROME=native`.
pub fn resolve_window_chrome_style_with(
    is_windows: bool,
    override_env: Option<&str>,
) -> WindowChromeStyle {
    if let Some(raw) = override_env {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("native") {
            return WindowChromeStyle::Native;
        }
        if trimmed.eq_ignore_ascii_case("windows") {
            return WindowChromeStyle::Windows;
        }
    }
    if is_windows {
        WindowChromeStyle::Windows
    } else {
        WindowChromeStyle::Native
    }
}

/// Cached process-level window chrome style resolved from target OS and `TWIRCHAT_WINDOW_CHROME`.
pub fn resolve_window_chrome_style() -> WindowChromeStyle {
    static STYLE: OnceLock<WindowChromeStyle> = OnceLock::new();
    *STYLE.get_or_init(|| {
        let env_override = std::env::var("TWIRCHAT_WINDOW_CHROME").ok();
        resolve_window_chrome_style_with(cfg!(target_os = "windows"), env_override.as_deref())
    })
}

/// Only actual Windows windows request frameless decorations (`Options::decorations(false)`).
/// Linux and macOS keep their platform-managed frames even during `TWIRCHAT_WINDOW_CHROME=windows`
/// visual preview.
pub fn uses_frameless_windows_titlebar_with(is_windows: bool, override_env: Option<&str>) -> bool {
    is_windows
        && resolve_window_chrome_style_with(is_windows, override_env) == WindowChromeStyle::Windows
}

pub fn uses_frameless_windows_titlebar() -> bool {
    static FRAMELESS: OnceLock<bool> = OnceLock::new();
    *FRAMELESS.get_or_init(|| {
        let env_override = std::env::var("TWIRCHAT_WINDOW_CHROME").ok();
        uses_frameless_windows_titlebar_with(cfg!(target_os = "windows"), env_override.as_deref())
    })
}

/// Returns whether custom Windows chrome controls and drag region should render for the current
/// frame. Automatically hidden while the window is full screen.
pub fn is_windows_custom_chrome_active(ui: &Ui<'_>, ui_state: &UiState) -> bool {
    let style = ui_state
        .window_chrome_override
        .unwrap_or_else(resolve_window_chrome_style);
    style == WindowChromeStyle::Windows && !ui.window_fullscreen()
}

/// Renders the right-aligned `24px` drag spacer and standard `46×36` Minimize / Maximize-Restore /
/// Close caption buttons inside `app-header`.
pub fn render_windows_header_controls(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
) -> WindowControlRects {
    let mut rects = WindowControlRects::default();
    ui.row()
        .h(WINDOWS_HEADER_CONTROL_HEIGHT)
        .self_start()
        .items_stretch()
        .children(|ui| {
            // Non-interactive 24px spacer: pointer events fall straight through to `app-header`'s
            // `.drag_window()`, keeping narrow wrapped headers draggable.
            ui.row()
                .w(WINDOWS_TITLEBAR_DRAG_SPACER_WIDTH)
                .h(WINDOWS_HEADER_CONTROL_HEIGHT);
            rects = render_windows_caption_controls(
                ui,
                runtime,
                ui_state,
                WINDOWS_HEADER_CONTROL_HEIGHT,
            );
        });
    rects
}

/// Renders the three standard Windows caption buttons (`46×height`) with Windows 11 Snap Layouts
/// (`HTMAXBUTTON`) wired on Maximize/Restore and close-to-tray-aware `Ui::request_close()` on
/// Close.
pub fn render_windows_caption_controls(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    height: f32,
) -> WindowControlRects {
    let theme = runtime.resolved_theme;
    let window_focused = ui.window_focused();
    let maximized = ui.window_maximized();
    let mut rects = WindowControlRects::default();

    ui.row().h(height).items_stretch().children(|ui| {
        let (min_rect, min_clicked) = render_caption_button(
            ui,
            &mut runtime.icon_cache,
            &theme,
            UiIcon::WindowMinimize,
            height,
            false,
            false,
            window_focused,
            &mut ui_state.window_control_hovered[0],
        );
        rects.minimize = min_rect;
        if min_clicked {
            ui.minimize_window();
        }

        let (max_rect, max_clicked) = render_caption_button(
            ui,
            &mut runtime.icon_cache,
            &theme,
            if maximized {
                UiIcon::WindowRestore
            } else {
                UiIcon::WindowMaximize
            },
            height,
            false,
            true,
            window_focused,
            &mut ui_state.window_control_hovered[1],
        );
        rects.maximize = max_rect;
        if max_clicked {
            ui.set_window_maximized(!maximized);
        }

        let (close_rect, close_clicked) = render_caption_button(
            ui,
            &mut runtime.icon_cache,
            &theme,
            UiIcon::WindowClose,
            height,
            true,
            false,
            window_focused,
            &mut ui_state.window_control_hovered[2],
        );
        rects.close = close_rect;
        if close_clicked {
            ui.request_close();
        }
    });

    rects
}

#[allow(clippy::too_many_arguments)]
fn render_caption_button(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &ResolvedTheme,
    icon: UiIcon,
    height: f32,
    danger: bool,
    is_maximize: bool,
    window_focused: bool,
    was_hovered: &mut bool,
) -> (Rect, bool) {
    let hovered_prev = *was_hovered;
    let hover_bg = if danger {
        WINDOWS_CLOSE_HOVER_BG
    } else {
        theme.fill_hover
    };
    let active_bg = if danger {
        WINDOWS_CLOSE_ACTIVE_BG
    } else if theme.is_light {
        Color::hex(0x000000).alpha(0.12)
    } else {
        Color::hex(0xFFFFFF).alpha(0.14)
    };
    let icon_color = if danger && hovered_prev {
        Color::hex(0xFFFFFF)
    } else if hovered_prev {
        theme.text
    } else {
        theme.text2
    };
    let opacity = if hovered_prev || window_focused {
        1.0
    } else {
        0.55
    };

    let mut btn = ui
        .row()
        .size(WINDOWS_CAPTION_BUTTON_WIDTH, height)
        .center()
        .bg(Color::hex(0x000000).alpha(0.0))
        .hover(|s| s.bg(hover_bg))
        .active(|s| s.bg(active_bg));
    if opacity < 1.0 {
        btn = btn.opacity(opacity);
    }
    if is_maximize {
        btn = btn.maximize_button();
    }

    let (_, resp) = btn.children_with_response(|ui| {
        ui_icon(ui, icon_cache, icon, 10.0, icon_color);
    });

    let hovered_now = resp.hovered();
    if hovered_now != hovered_prev {
        *was_hovered = hovered_now;
        ui.request_repaint();
    }

    (resp.rect(), resp.clicked())
}
