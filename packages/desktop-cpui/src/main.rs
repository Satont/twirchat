#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use std::io::Write;

use cpui::{Appearance, Options, TextScale};
use tracing_subscriber::EnvFilter;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use twirchat_cpui::assets::app_window_icon;
use twirchat_cpui::assets::fonts::build_registered_font_set;
use twirchat_cpui::config::{AppConfig, app_version};
use twirchat_cpui::i18n::cpui_locale;
use twirchat_cpui::runtime::AppRuntime;
use twirchat_cpui::theme::clamp_app_font_size;
use twirchat_cpui::ui::TwirChatApp;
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

    let initial_app_font_size = clamp_app_font_size(runtime.prefs.app_settings.app_font_size);
    let initial_scale = f32::from(initial_app_font_size) / 14.0;
    let cpui_theme = runtime.resolved_theme.to_cpui_theme(14.0);
    let is_light = runtime.resolved_theme.is_light;
    let initial_locale = cpui_locale(runtime.prefs.app_settings.language);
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
        "Starting TwirChat CPUI"
    );

    let mut options = Options::new(&config.app_name)
        .size(1280, 800)
        .min_size(320, 240)
        .resizable(true)
        .app_id("dev.twirchat.app")
        .transparent(runtime.resolved_theme.window_background.is_some())
        .appearance(if is_light {
            Appearance::Light
        } else {
            Appearance::Dark
        })
        .text_scale(TextScale::Fixed(initial_scale))
        .locale(initial_locale)
        .theme(cpui_theme)
        .fonts(font_set);

    if let Ok(icon) = app_window_icon() {
        options = options.icon(icon);
    }

    let app = TwirChatApp::new(runtime, registered_fonts);
    let run_result = cpui::run(options, app);
    UpdateService::global().shutdown();
    run_result?;
    Ok(())
}
