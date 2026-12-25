use std::sync::Mutex;

use cpui::{App, Window};
use tempfile::TempDir;
use twirchat_cpui::assets::fonts::RegisteredFonts;
use twirchat_cpui::config::AppConfig;
use twirchat_cpui::integrations::{
    ENV_DISABLE_TRAY, SystemTray, TrayAction, TrayError, TrayMenuState, clear_tray_actions,
    enqueue_tray_action, mention_notifications_active, tray_unavailable_notice,
};
use twirchat_cpui::model::{AppSettings, Language};
use twirchat_cpui::runtime::AppRuntime;
use twirchat_cpui::store::SettingsStore;
use twirchat_cpui::ui::TwirChatApp;
use twirchat_cpui::ui::state::ActiveMainView;

/// Serializes tests that touch the process-global tray action queue or environment variables.
static TRAY_TEST_LOCK: Mutex<()> = Mutex::new(());

fn test_config(dir: &TempDir) -> AppConfig {
    let db_path = dir
        .path()
        .join("twirchat.sqlite")
        .to_string_lossy()
        .to_string();
    AppConfig::from_lookup(
        |k| match k {
            "DB_PATH" => Some(db_path.clone()),
            _ => None,
        },
        dir.path(),
    )
}

fn new_test_app(dir: &TempDir, simulated_tray: bool) -> TwirChatApp {
    let runtime = AppRuntime::new(test_config(dir), false).expect("init AppRuntime");
    TwirChatApp::new(runtime, RegisteredFonts::default()).with_simulated_tray_active(simulated_tray)
}

#[test]
fn close_to_tray_hides_in_place_and_toggles_visibility_when_platform_supports_hiding() {
    let _guard = TRAY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_tray_actions();
    let dir = TempDir::new().expect("tempdir");
    let mut app = new_test_app(&dir, true);

    // Initial startup update with visible main window.
    let init = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[],
        false,
        true,
        false,
    );
    assert!(!init.quit);
    assert!(init.hidden.is_empty());

    // User clicks window close button -> intercepted because close_to_tray is enabled and tray is active.
    assert!(
        !app.close_requested(Window::MAIN),
        "close_requested must intercept main window close when close_to_tray is active"
    );

    // Runner immediately runs update -> hides window in place on X11/Windows/macOS.
    let hide_pass = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[],
        false,
        true,
        false,
    );
    assert_eq!(hide_pass.hidden, vec![Window::MAIN]);
    assert!(hide_pass.closed.is_empty());
    assert!(!hide_pass.quit);
    assert!(app.is_hidden_to_tray());
    assert!(!app.runtime.window_focused);

    // While hidden, background wakes skip redraws (0% rendering CPU).
    let idle_hidden = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[Window::MAIN],
        false,
        true,
        false,
    );
    assert!(idle_hidden.skip_wake_redraw);
    assert!(!idle_hidden.quit);

    // Left-click tray icon while hidden -> restores & focuses main window.
    enqueue_tray_action(TrayAction::ToggleWindow {
        activation_token: None,
    });
    let show_pass = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[Window::MAIN],
        false,
        true,
        false,
    );
    assert_eq!(show_pass.focused, vec![(Window::MAIN, None)]);
    assert!(!app.is_hidden_to_tray());
    assert!(!show_pass.quit);

    // Left-click tray icon while visible -> hides back to tray.
    enqueue_tray_action(TrayAction::ToggleWindow {
        activation_token: None,
    });
    let rehide_pass = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[],
        false,
        true,
        false,
    );
    assert_eq!(rehide_pass.hidden, vec![Window::MAIN]);
    assert!(app.is_hidden_to_tray());
    assert!(!rehide_pass.quit);
}

#[test]
fn close_to_tray_closes_and_reopens_on_wayland_forwarding_activation_token() {
    let _guard = TRAY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_tray_actions();
    let dir = TempDir::new().expect("tempdir");
    let mut app = new_test_app(&dir, true);

    let _ = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[],
        false,
        false,
        false,
    );

    // Close button on Wayland (`can_hide == false`) intercepts close, then closes the surface
    // while keeping the app running in the background.
    assert!(!app.close_requested(Window::MAIN));
    let close_surface = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[],
        false,
        false,
        false,
    );
    assert_eq!(close_surface.closed, vec![Window::MAIN]);
    assert!(close_surface.hidden.is_empty());
    assert!(!close_surface.quit);
    assert!(app.is_hidden_to_tray());

    // Subsequent update with zero windows open MUST NOT quit.
    let bg_pass =
        cpui::__test_support::run_app_update_with_state(&mut app, &[], &[], false, false, false);
    assert!(!bg_pass.quit);
    assert!(bg_pass.skip_wake_redraw);

    // Tray click on Wayland supplies an XDG activation token and reopens Window::MAIN.
    enqueue_tray_action(TrayAction::ToggleWindow {
        activation_token: Some("wayland-token-99".to_string()),
    });
    let reopen =
        cpui::__test_support::run_app_update_with_state(&mut app, &[], &[], false, false, false);
    assert_eq!(reopen.opened, vec![Window::MAIN]);
    assert_eq!(
        reopen.focused,
        vec![(Window::MAIN, Some("wayland-token-99".to_string()))]
    );
    assert!(!reopen.quit);
    assert!(!app.is_hidden_to_tray());
}

#[test]
fn explicit_tray_quit_exits_cleanly_even_when_close_to_tray_is_enabled() {
    let _guard = TRAY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_tray_actions();
    let dir = TempDir::new().expect("tempdir");
    let mut app = new_test_app(&dir, true);

    let _ = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[],
        false,
        true,
        false,
    );
    assert!(app.should_close_to_tray());

    enqueue_tray_action(TrayAction::Quit);
    let quit_pass = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[],
        false,
        true,
        false,
    );
    assert!(quit_pass.quit);
    assert!(quit_pass.hidden.is_empty());
    assert!(!app.has_active_tray());
}

#[test]
fn close_exits_when_close_to_tray_disabled_or_tray_unavailable_or_app_quit_requested() {
    let _guard = TRAY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_tray_actions();

    // 1. close_to_tray = false -> close_requested returns true and empty windows quits.
    let dir1 = TempDir::new().expect("tempdir");
    let mut app1 = new_test_app(&dir1, true);
    app1.runtime.prefs.app_settings.close_to_tray = false;
    let _ = cpui::__test_support::run_app_update_with_state(
        &mut app1,
        &[Window::MAIN],
        &[],
        false,
        true,
        false,
    );
    assert!(app1.close_requested(Window::MAIN));
    let after_close1 =
        cpui::__test_support::run_app_update_with_state(&mut app1, &[], &[], false, true, false);
    assert!(after_close1.quit);

    // 2. No active tray (headless fallback) -> close_requested returns true even when close_to_tray is true.
    let dir2 = TempDir::new().expect("tempdir");
    let mut app2 = new_test_app(&dir2, false);
    assert!(app2.runtime.prefs.app_settings.close_to_tray);
    let _ = cpui::__test_support::run_app_update_with_state(
        &mut app2,
        &[Window::MAIN],
        &[],
        false,
        true,
        false,
    );
    assert!(app2.close_requested(Window::MAIN));
    let after_close2 =
        cpui::__test_support::run_app_update_with_state(&mut app2, &[], &[], false, true, false);
    assert!(after_close2.quit);

    // 3. Hotkey Quit (`ActionKind::Quit`) bypasses close_to_tray.
    let dir3 = TempDir::new().expect("tempdir");
    let mut app3 = new_test_app(&dir3, true);
    app3.ui_state.hotkeys_ui.quit_requested = true;
    assert!(app3.close_requested(Window::MAIN));

    // 4. macOS system Quit (`Cmd+Q` / Dock Quit) bypasses close_to_tray.
    let dir4 = TempDir::new().expect("tempdir");
    let mut app4 = new_test_app(&dir4, true);
    assert_eq!(app4.quit_requested(), Some(true));
    assert!(!app4.has_active_tray());
}

#[test]
fn tray_actions_toggle_notifications_and_open_settings_and_handle_macos_reopen() {
    let _guard = TRAY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_tray_actions();
    let dir = TempDir::new().expect("tempdir");
    let mut app = new_test_app(&dir, true);

    assert!(mention_notifications_active(
        &app.runtime.prefs.notifications
    ));
    enqueue_tray_action(TrayAction::ToggleMentionNotifications);
    let _ = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[],
        false,
        true,
        false,
    );
    assert!(!mention_notifications_active(
        &app.runtime.prefs.notifications
    ));

    // Verify persistence in SQLite.
    let reloaded = SettingsStore::new(app.runtime.db.clone())
        .load_notifications()
        .expect("reload notifications");
    assert!(!mention_notifications_active(&reloaded));

    // Open Settings from hidden state restores window and switches view.
    enqueue_tray_action(TrayAction::OpenSettings);
    let open_settings = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[Window::MAIN],
        false,
        true,
        false,
    );
    assert_eq!(open_settings.focused, vec![(Window::MAIN, None)]);
    assert_eq!(app.ui_state.main_view, ActiveMainView::Settings);

    // macOS Dock reopen while hidden brings window back.
    let reopen = cpui::__test_support::run_app_update_with_state(
        &mut app,
        &[Window::MAIN],
        &[Window::MAIN],
        false,
        true,
        true,
    );
    assert_eq!(reopen.focused, vec![(Window::MAIN, None)]);
}

#[test]
fn start_minimized_stays_in_background_with_tray_and_opens_window_when_tray_unavailable() {
    let _guard = TRAY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    clear_tray_actions();

    // With active tray: stays in background cleanly with 0 windows.
    let dir1 = TempDir::new().expect("tempdir");
    let mut app1 = new_test_app(&dir1, true);
    app1.runtime.prefs.app_settings.start_minimized = true;
    let bg =
        cpui::__test_support::run_app_update_with_state(&mut app1, &[], &[], false, true, false);
    assert!(bg.opened.is_empty());
    assert!(!bg.quit);

    // Without active tray: opens Window::MAIN immediately so user isn't locked out.
    let dir2 = TempDir::new().expect("tempdir");
    let mut app2 = new_test_app(&dir2, false);
    app2.runtime.prefs.app_settings.start_minimized = true;
    let fallback =
        cpui::__test_support::run_app_update_with_state(&mut app2, &[], &[], false, true, false);
    assert_eq!(fallback.opened, vec![Window::MAIN]);
    assert!(!fallback.quit);
}

#[test]
fn tray_degrades_gracefully_in_headless_or_disabled_environments() {
    let _guard = TRAY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());

    let prev_disable = std::env::var_os(ENV_DISABLE_TRAY);

    let initial = TrayMenuState {
        language: Language::En,
        window_visible: true,
        mention_notifications_enabled: true,
    };

    // 1. Explicit env disable always returns DisabledByEnv without touching OS tray APIs.
    // SAFETY: serialized by TRAY_TEST_LOCK across all tray tests in this binary.
    unsafe {
        std::env::set_var(ENV_DISABLE_TRAY, "1");
    }
    let disabled_err = SystemTray::try_new(initial)
        .err()
        .expect("tray must fail cleanly when TWIRCHAT_DISABLE_TRAY=1");
    assert!(matches!(disabled_err, TrayError::DisabledByEnv));

    // 2. On Linux without DBUS_SESSION_BUS_ADDRESS or XDG_RUNTIME_DIR/bus, returns NoSessionBus.
    #[cfg(target_os = "linux")]
    {
        let prev_dbus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS");
        let prev_xdg = std::env::var_os("XDG_RUNTIME_DIR");
        // SAFETY: serialized by TRAY_TEST_LOCK across all tray tests in this binary.
        unsafe {
            std::env::remove_var(ENV_DISABLE_TRAY);
            std::env::remove_var("DBUS_SESSION_BUS_ADDRESS");
            std::env::set_var("XDG_RUNTIME_DIR", "/nonexistent/twirchat-headless-xdg");
        }
        let no_bus_err = SystemTray::try_new(initial)
            .err()
            .expect("tray must degrade gracefully without session D-Bus");
        assert!(matches!(no_bus_err, TrayError::NoSessionBus));
        // SAFETY: serialized by TRAY_TEST_LOCK across all tray tests in this binary.
        unsafe {
            match prev_dbus {
                Some(v) => std::env::set_var("DBUS_SESSION_BUS_ADDRESS", v),
                None => std::env::remove_var("DBUS_SESSION_BUS_ADDRESS"),
            }
            match prev_xdg {
                Some(v) => std::env::set_var("XDG_RUNTIME_DIR", v),
                None => std::env::remove_var("XDG_RUNTIME_DIR"),
            }
        }
    }

    // Restore original environment variable.
    // SAFETY: serialized by TRAY_TEST_LOCK across all tray tests in this binary.
    unsafe {
        match prev_disable {
            Some(v) => std::env::set_var(ENV_DISABLE_TRAY, v),
            None => std::env::remove_var(ENV_DISABLE_TRAY),
        }
    }

    assert_eq!(
        tray_unavailable_notice(Language::En, "no bus"),
        "System tray is unavailable: no bus"
    );
    assert_eq!(
        tray_unavailable_notice(Language::Ru, "no bus"),
        "Системный трей недоступен: no bus"
    );
}

#[test]
fn tray_settings_default_and_roundtrip_in_app_settings() {
    let legacy_empty: AppSettings = serde_json::from_str("{}").expect("deserialize legacy JSON");
    assert!(legacy_empty.close_to_tray);
    assert!(!legacy_empty.start_minimized);

    let dir = TempDir::new().expect("tempdir");
    let mut rt = AppRuntime::new(test_config(&dir), false).expect("init runtime");
    rt.prefs.app_settings.close_to_tray = false;
    rt.prefs.app_settings.start_minimized = true;
    rt.save_app_settings();

    let reloaded = SettingsStore::new(rt.db.clone())
        .load_app_settings()
        .expect("reload app settings");
    assert!(!reloaded.close_to_tray);
    assert!(reloaded.start_minimized);
}
