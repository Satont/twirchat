use cpui::{Context, Input, Offscreen, Theme};
use tempfile::TempDir;
use twirchat_cpui::assets::fonts::build_registered_font_set;
use twirchat_cpui::config::AppConfig;
use twirchat_cpui::model::Platform;
use twirchat_cpui::runtime::AppRuntime;
use twirchat_cpui::ui::TwirChatApp;
use twirchat_cpui::ui::state::ActiveMainView;
use twirchat_cpui::ui::window_chrome::{
    WINDOWS_CAPTION_BUTTON_WIDTH, WINDOWS_HEADER_CONTROL_HEIGHT,
    WINDOWS_TITLEBAR_DRAG_SPACER_WIDTH, WindowChromeStyle, resolve_window_chrome_style_with,
    uses_frameless_windows_titlebar_with,
};

fn isolated_app(
    chrome: WindowChromeStyle,
    channels: &[&str],
    show_obs: bool,
) -> (TempDir, TwirChatApp, Context) {
    let dir = TempDir::new().expect("tempdir");
    let db_path = dir.path().join("db.sqlite").to_string_lossy().to_string();
    let cfg = AppConfig::from_lookup(
        |k| match k {
            "DB_PATH" => Some(db_path.clone()),
            _ => None,
        },
        dir.path(),
    );
    let mut runtime = AppRuntime::new(cfg, false).expect("init runtime");
    runtime.prefs.app_settings.show_obs_remote_button = show_obs;
    for slug in channels {
        let _ = runtime
            .add_watched_channel(Platform::Twitch, slug, false, None)
            .expect("add watched channel");
    }
    let (font_set, reg_fonts) = build_registered_font_set(
        &runtime.prefs.app_settings.font_family,
        &runtime.prefs.app_settings.chat_font_family,
    );
    let mut app = TwirChatApp::new(runtime, reg_fonts);
    app.ui_state.window_chrome_override = Some(chrome);
    let mut ctx = Context::new(Theme::dark());
    ctx.set_fonts(font_set);
    (dir, app, ctx)
}

#[test]
fn window_chrome_resolution_matches_platform_and_override_rules() {
    assert_eq!(
        resolve_window_chrome_style_with(true, None),
        WindowChromeStyle::Windows
    );
    assert_eq!(
        resolve_window_chrome_style_with(false, None),
        WindowChromeStyle::Native
    );
    assert_eq!(
        resolve_window_chrome_style_with(true, Some("native")),
        WindowChromeStyle::Native
    );
    assert_eq!(
        resolve_window_chrome_style_with(false, Some("windows")),
        WindowChromeStyle::Windows
    );
    assert_eq!(
        resolve_window_chrome_style_with(false, Some("  WINDOWS ")),
        WindowChromeStyle::Windows
    );

    assert!(uses_frameless_windows_titlebar_with(true, None));
    assert!(!uses_frameless_windows_titlebar_with(true, Some("native")));
    assert!(!uses_frameless_windows_titlebar_with(false, None));
    assert!(!uses_frameless_windows_titlebar_with(
        false,
        Some("windows")
    ));
}

#[test]
fn windows_titlebar_caption_geometry_maximize_hitbox_and_idle_zero_damage() {
    let (_dir, mut app, mut ctx) = isolated_app(
        WindowChromeStyle::Windows,
        &["satont", "linaryx", "forsen"],
        false,
    );
    let mut target = Offscreen::new(1280.0, 800.0, 1.0).expect("offscreen");

    // Warmup frames settle layout rects and theme/AA sync.
    let _ = ctx.frame(&mut target, &mut app);
    let _ = ctx.frame(&mut target, &mut app);

    let rects = app.ui_state.window_control_rects;
    assert_eq!(rects.minimize.w, WINDOWS_CAPTION_BUTTON_WIDTH);
    assert_eq!(rects.minimize.h, WINDOWS_HEADER_CONTROL_HEIGHT);
    assert_eq!(rects.maximize.w, WINDOWS_CAPTION_BUTTON_WIDTH);
    assert_eq!(rects.maximize.h, WINDOWS_HEADER_CONTROL_HEIGHT);
    assert_eq!(rects.close.w, WINDOWS_CAPTION_BUTTON_WIDTH);
    assert_eq!(rects.close.h, WINDOWS_HEADER_CONTROL_HEIGHT);

    // Flush top-right alignment: [Min][Max][Close] ending exactly at x = 1280.
    assert_eq!(rects.minimize.y, 0.0);
    assert_eq!(rects.maximize.y, 0.0);
    assert_eq!(rects.close.y, 0.0);
    assert!((rects.close.right() - 1280.0).abs() <= 0.5);
    assert!((rects.maximize.right() - rects.close.x).abs() <= 0.5);
    assert!((rects.minimize.right() - rects.maximize.x).abs() <= 0.5);

    // Windows 11 Snap Layouts maximize hitbox matches the Maximize caption button.
    let max_hitbox = ctx.maximize_button().expect("maximize button registered");
    assert_eq!(max_hitbox, rects.maximize);

    // Fitts's law: top-right corner of Close button is a titlebar widget, never top-edge resize.
    assert!(ctx.title_bar_widget_at(1279.0, 1.0));
    assert!(ctx.title_bar_widget_at(rects.maximize.x + 10.0, 1.0));
    assert!(ctx.title_bar_widget_at(rects.minimize.x + 10.0, 1.0));

    // Drag spacer immediately left of Minimize is NOT a titlebar widget -> drags window.
    let spacer_x = rects.minimize.x - WINDOWS_TITLEBAR_DRAG_SPACER_WIDTH * 0.5;
    assert!(!ctx.title_bar_widget_at(spacer_x, 18.0));

    // Tabs stay strictly left of the drag spacer.
    let spacer_left = rects.minimize.x - WINDOWS_TITLEBAR_DRAG_SPACER_WIDTH;
    for (id, rect) in &app.ui_state.tab_rects {
        assert!(
            rect.right() <= spacer_left + 0.5,
            "tab {id} overlapped drag spacer/controls: tab={rect:?}, spacer_left={spacer_left}"
        );
    }

    // Steady idle frame must keep zero damage, zero repaint, and zero timer wake.
    let steady = ctx.frame(&mut target, &mut app);
    assert!(steady.drawn);
    assert!(!steady.repaint);
    assert_eq!(steady.damaged, 0.0);
    assert!(steady.wake.is_none());
}

#[test]
fn narrow_wrapped_windows_header_preserves_caption_controls_and_drag_spacer() {
    for (win_w, show_obs) in [(480.0_f32, false), (320.0_f32, true)] {
        let (_dir, mut app, mut ctx) = isolated_app(
            WindowChromeStyle::Windows,
            &[
                "satont", "linaryx", "forsen", "xqc", "caedrel", "shroud", "pokimane",
            ],
            show_obs,
        );
        let mut target = Offscreen::new(win_w, 600.0, 1.0).expect("offscreen");
        let _ = ctx.frame(&mut target, &mut app);
        let _ = ctx.frame(&mut target, &mut app);

        let rects = app.ui_state.window_control_rects;
        assert_eq!(rects.close.w, WINDOWS_CAPTION_BUTTON_WIDTH);
        assert_eq!(rects.close.h, WINDOWS_HEADER_CONTROL_HEIGHT);
        assert!(
            (rects.close.right() - win_w).abs() <= 0.5,
            "close button drifted off right edge at width {win_w}: {:?}",
            rects.close
        );
        assert_eq!(rects.close.y, 0.0);

        let spacer_left = rects.minimize.x - WINDOWS_TITLEBAR_DRAG_SPACER_WIDTH;
        for (id, rect) in &app.ui_state.tab_rects {
            assert!(
                rect.right() <= spacer_left + 0.5,
                "tab {id} overlapped drag spacer at width {win_w}: tab={rect:?}, spacer_left={spacer_left}"
            );
        }

        // Dragging inside the 24px drag spacer must start a window drag even in narrow windows.
        let drag_x = rects.minimize.x - WINDOWS_TITLEBAR_DRAG_SPACER_WIDTH * 0.5;
        let drag_y = WINDOWS_HEADER_CONTROL_HEIGHT * 0.5;
        assert!(!ctx.title_bar_widget_at(drag_x, drag_y));

        ctx.input.pointer = Some((drag_x, drag_y));
        ctx.input.pressed = true;
        ctx.input.down = true;
        let _ = ctx.frame(&mut target, &mut app);

        ctx.input.pressed = false;
        ctx.input.pointer = Some((drag_x + 12.0, drag_y));
        ctx.input.down = true;
        let out = ctx.frame(&mut target, &mut app);
        assert!(
            out.drag_window,
            "dragging narrow header spacer at width {win_w} should request window drag"
        );
    }
}

#[test]
fn windows_titlebar_double_click_right_click_and_caption_buttons_emit_expected_outputs() {
    let (_dir, mut app, mut ctx) = isolated_app(WindowChromeStyle::Windows, &["satont"], false);
    let mut target = Offscreen::new(1000.0, 600.0, 1.0).expect("offscreen");
    let _ = ctx.frame(&mut target, &mut app);
    let _ = ctx.frame(&mut target, &mut app);

    let rects = app.ui_state.window_control_rects;
    let click_at =
        |ctx: &mut Context, target: &mut Offscreen, app: &mut TwirChatApp, x: f32, y: f32| {
            ctx.input = Input::default();
            ctx.input.pointer = Some((x, y));
            ctx.input.pressed = true;
            ctx.input.down = true;
            let _ = ctx.frame(target, app);
            ctx.input = Input::default();
            ctx.input.pointer = Some((x, y));
            ctx.input.released = true;
            ctx.input.down = false;
            ctx.frame(target, app)
        };

    // Minimize
    let out = click_at(
        &mut ctx,
        &mut target,
        &mut app,
        rects.minimize.x + 20.0,
        rects.minimize.y + 18.0,
    );
    assert!(out.minimize_window);

    // Maximize (from windowed -> maximized)
    let out = click_at(
        &mut ctx,
        &mut target,
        &mut app,
        rects.maximize.x + 20.0,
        rects.maximize.y + 18.0,
    );
    assert_eq!(out.window_maximized, Some(true));

    // Restore (from maximized -> windowed)
    ctx.set_window_maximized(true);
    ctx.input = Input::default();
    let _ = ctx.frame(&mut target, &mut app);
    let out = click_at(
        &mut ctx,
        &mut target,
        &mut app,
        rects.maximize.x + 20.0,
        rects.maximize.y + 18.0,
    );
    assert_eq!(out.window_maximized, Some(false));

    // Close uses request_close (so App::close_requested handles close-to-tray + flush)
    let out = click_at(
        &mut ctx,
        &mut target,
        &mut app,
        rects.close.x + 20.0,
        rects.close.y + 18.0,
    );
    assert!(out.request_close);
    assert!(!out.close_window);

    // Right-click on empty drag space opens Windows system menu.
    let empty_x = rects.minimize.x - 12.0;
    let empty_y = 18.0;
    ctx.input = Input::default();
    ctx.input.pointer = Some((empty_x, empty_y));
    ctx.input.secondary = true;
    let out = ctx.frame(&mut target, &mut app);
    assert_eq!(out.window_menu, Some((empty_x, empty_y)));

    // Double-click on empty drag space triggers title_bar_double_click.
    let _ = click_at(&mut ctx, &mut target, &mut app, empty_x, empty_y);
    ctx.input = Input::default();
    ctx.input.pointer = Some((empty_x, empty_y));
    ctx.input.pressed = true;
    ctx.input.down = true;
    let _ = ctx.frame(&mut target, &mut app);
    ctx.input = Input::default();
    ctx.input.pointer = Some((empty_x, empty_y));
    ctx.input.released = true;
    ctx.input.down = false;
    let out = ctx.frame(&mut target, &mut app);
    assert!(out.title_bar_double_click);
}

#[test]
fn windows_titlebar_hides_in_fullscreen_and_in_native_mode_and_works_on_settings_view() {
    let (_dir, mut app, mut ctx) = isolated_app(WindowChromeStyle::Windows, &["satont"], false);
    let mut target = Offscreen::new(900.0, 600.0, 1.0).expect("offscreen");

    // Non-chat view (Settings) still keeps caption controls flush right.
    app.ui_state.main_view = ActiveMainView::Settings;
    let _ = ctx.frame(&mut target, &mut app);
    let _ = ctx.frame(&mut target, &mut app);
    assert_eq!(
        app.ui_state.window_control_rects.close.w,
        WINDOWS_CAPTION_BUTTON_WIDTH
    );
    assert!((app.ui_state.window_control_rects.close.right() - 900.0).abs() <= 0.5);
    assert!(ctx.maximize_button().is_some());

    // Entering fullscreen hides custom Windows caption controls and clears maximize hitbox.
    ctx.set_window_fullscreen(true);
    let _ = ctx.frame(&mut target, &mut app);
    let _ = ctx.frame(&mut target, &mut app);
    assert_eq!(app.ui_state.window_control_rects.close.w, 0.0);
    assert!(ctx.maximize_button().is_none());

    // Leaving fullscreen restores them.
    ctx.set_window_fullscreen(false);
    let _ = ctx.frame(&mut target, &mut app);
    let _ = ctx.frame(&mut target, &mut app);
    assert_eq!(
        app.ui_state.window_control_rects.close.w,
        WINDOWS_CAPTION_BUTTON_WIDTH
    );
    assert!(ctx.maximize_button().is_some());

    // Native mode renders no custom caption controls and no maximize hitbox.
    app.ui_state.window_chrome_override = Some(WindowChromeStyle::Native);
    let _ = ctx.frame(&mut target, &mut app);
    let _ = ctx.frame(&mut target, &mut app);
    assert_eq!(app.ui_state.window_control_rects.close.w, 0.0);
    assert!(ctx.maximize_button().is_none());
}

#[test]
fn windows_titlebar_renders_nav_bg_and_close_hover_red_with_white_glyph() {
    let (_dir, mut app, mut ctx) = isolated_app(WindowChromeStyle::Windows, &["satont"], false);
    let mut target = Offscreen::new(960.0, 200.0, 1.0).expect("offscreen");
    let _ = ctx.frame(&mut target, &mut app);
    let _ = ctx.frame(&mut target, &mut app);

    let rects = app.ui_state.window_control_rects;
    let snap = target.snapshot();
    let pixel_rgb = |snap: &cpui::Snapshot, x: u32, y: u32| -> (u8, u8, u8) {
        let px = snap.pixels[(y * snap.width + x) as usize];
        (
            ((px >> 16) & 0xFF) as u8,
            ((px >> 8) & 0xFF) as u8,
            (px & 0xFF) as u8,
        )
    };

    // Drag spacer pixels match the active theme's `nav_bg`.
    let spacer_x = (rects.minimize.x - WINDOWS_TITLEBAR_DRAG_SPACER_WIDTH * 0.5) as u32;
    let spacer_rgb = pixel_rgb(snap, spacer_x, 18);
    let nav = app.runtime.resolved_theme.nav_bg;
    let expected_nav = (
        (nav.r * 255.0).round() as u8,
        (nav.g * 255.0).round() as u8,
        (nav.b * 255.0).round() as u8,
    );
    assert!(
        spacer_rgb.0.abs_diff(expected_nav.0) <= 2
            && spacer_rgb.1.abs_diff(expected_nav.1) <= 2
            && spacer_rgb.2.abs_diff(expected_nav.2) <= 2,
        "drag spacer pixel {spacer_rgb:?} did not match theme.nav_bg {expected_nav:?}"
    );

    // Hovering Close button settles onto Windows red (#c42b1c) with a bright white glyph.
    let close_cx = rects.close.x + rects.close.w * 0.5;
    let close_cy = rects.close.y + rects.close.h * 0.5;
    ctx.input = Input::default();
    ctx.input.pointer = Some((close_cx, close_cy));
    let mut t = std::time::Instant::now();
    for _ in 0..20 {
        ctx.input.time = Some(t);
        let _ = ctx.frame(&mut target, &mut app);
        t += std::time::Duration::from_millis(20);
    }

    let hover_snap = target.snapshot();
    // Sample near top-left inside Close button (background fill, away from the centered 10x10 X).
    let bg_rgb = pixel_rgb(
        hover_snap,
        rects.close.x as u32 + 4,
        rects.close.y as u32 + 4,
    );
    assert!(
        bg_rgb.0 >= 180 && bg_rgb.1 <= 60 && bg_rgb.2 <= 45,
        "Close hover background should render Windows red (#c42b1c), got {bg_rgb:?}"
    );

    // At least some pixels in the center 12x12 glyph region should be lifted bright/white.
    let mut has_bright_glyph_pixel = false;
    for dy in 0..12u32 {
        for dx in 0..12u32 {
            let rgb = pixel_rgb(
                hover_snap,
                (close_cx as u32).saturating_sub(6) + dx,
                (close_cy as u32).saturating_sub(6) + dy,
            );
            if rgb.0 >= 220 && rgb.1 >= 200 && rgb.2 >= 200 {
                has_bright_glyph_pixel = true;
                break;
            }
        }
    }
    assert!(
        has_bright_glyph_pixel,
        "Close hover X icon should render crisp white strokes over the red fill"
    );
}
