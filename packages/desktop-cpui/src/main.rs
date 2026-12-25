#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use std::io::Write;

use tracing_subscriber::EnvFilter;

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use twirchat_cpui::assets::fonts::build_registered_font_set;
use twirchat_cpui::config::{AppConfig, app_version};
use twirchat_cpui::runtime::AppRuntime;
use twirchat_cpui::ui::{DEFAULT_MAIN_WINDOW_SIZE, TwirChatApp, build_main_window_options};
use twirchat_cpui::updater::{UpdateService, build_release_smoke_json, run_velopack_startup_hook};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    twirchat_cpui::alloc::init_allocator();
    twirchat_cpui::ensure_rustls_crypto_provider();
    run_velopack_startup_hook();

    if std::env::args().any(|arg| arg == "--twirchat-release-smoke") {
        let config = AppConfig::from_env();
        let payload = build_release_smoke_json(&config);
        let mut stdout = std::io::stdout().lock();
        let _ = writeln!(stdout, "{payload}");
        let _ = stdout.flush();
        std::process::exit(0);
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = AppConfig::from_env();
    let runtime = AppRuntime::new(config.clone(), true)?;

    let start_minimized = runtime.prefs.app_settings.start_minimized;
    let (font_set, registered_fonts) = build_registered_font_set(
        &runtime.prefs.app_settings.font_family,
        &runtime.prefs.app_settings.chat_font_family,
    );

    tracing::info!(
        version = app_version(),
        db_path = %config.db_path.display(),
        is_dev = config.is_dev,
        accounts = runtime.accounts.len(),
        watched_channels = runtime.watched_channels.len(),
        start_minimized,
        close_to_tray = runtime.prefs.app_settings.close_to_tray,
        "Starting TwirChat CPUI"
    );

    let options = build_main_window_options(&runtime, DEFAULT_MAIN_WINDOW_SIZE, Some(font_set));

    let app = TwirChatApp::new(runtime, registered_fonts).with_system_tray_enabled(true);
    let run_result = if start_minimized {
        cpui::run_in_background(options, app)
    } else {
        cpui::run(options, app)
    };
    UpdateService::global().shutdown();
    run_result?;
    Ok(())
}
