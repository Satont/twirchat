use cpui::{Appearance, Options};
use tracing_subscriber::EnvFilter;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use twirchat_cpui::assets::{app_window_icon, build_font_set};
use twirchat_cpui::config::AppConfig;
use twirchat_cpui::runtime::AppRuntime;
use twirchat_cpui::ui::TwirChatApp;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = AppConfig::from_env();
    let runtime = AppRuntime::new(config.clone(), true)?;

    let cpui_theme = runtime.current_cpui_theme();
    let is_light = runtime.resolved_theme.is_light;
    let (font_set, _chat_font_kind) = build_font_set(
        &runtime.prefs.app_settings.font_family,
        &runtime.prefs.app_settings.chat_font_family,
    );

    tracing::info!(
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
        .app_id("app.twir.chat")
        .appearance(if is_light {
            Appearance::Light
        } else {
            Appearance::Dark
        })
        .theme(cpui_theme)
        .fonts(font_set);

    if let Ok(icon) = app_window_icon() {
        options = options.icon(icon);
    }

    let app = TwirChatApp::new(runtime);
    cpui::run(options, app)?;
    Ok(())
}
