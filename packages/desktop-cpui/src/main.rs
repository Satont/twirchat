use cpui::{Appearance, Options, Ui};
use tracing_subscriber::EnvFilter;

use twirchat_cpui::assets::{app_window_icon, build_font_set};
use twirchat_cpui::config::AppConfig;
use twirchat_cpui::store::{Database, SettingsStore};
use twirchat_cpui::theme::{ResolvedTheme, clamp_app_font_size, resolve_theme_from_settings};

struct BootstrapApp {
    resolved_theme: ResolvedTheme,
    client_secret_prefix: String,
}

impl cpui::App for BootstrapApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        ui.column()
            .fill()
            .bg(self.resolved_theme.bg)
            .center()
            .gap(8)
            .children(|ui| {
                ui.text("TwirChat")
                    .text_size(18)
                    .font_semibold()
                    .text_color(self.resolved_theme.text);
                ui.text(format!("Foundation ready ({})", self.client_secret_prefix))
                    .text_size(12)
                    .text_color(self.resolved_theme.text2);
            });
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = AppConfig::from_env();
    let db = Database::open(&config.db_path)?;
    let client_secret = db.get_or_create_client_secret()?;
    let settings_store = SettingsStore::new(db);
    let prefs = settings_store.load_all()?;

    let resolved_theme = resolve_theme_from_settings(&prefs.app_settings);
    let app_font_size = f32::from(clamp_app_font_size(prefs.app_settings.app_font_size));
    let cpui_theme = resolved_theme.to_cpui_theme(app_font_size);
    let (font_set, _chat_font_kind) = build_font_set(
        &prefs.app_settings.font_family,
        &prefs.app_settings.chat_font_family,
    );

    tracing::info!(
        db_path = %config.db_path.display(),
        is_dev = config.is_dev,
        "TwirChat CPUI foundation initialized"
    );

    let mut options = Options::new(&config.app_name)
        .size(1200, 800)
        .min_size(320, 240)
        .centered()
        .resizable(true)
        .app_id("app.twir.chat")
        .appearance(if resolved_theme.is_light {
            Appearance::Light
        } else {
            Appearance::Dark
        })
        .theme(cpui_theme)
        .fonts(font_set);

    if let Ok(icon) = app_window_icon() {
        options = options.icon(icon);
    }

    let app = BootstrapApp {
        resolved_theme,
        client_secret_prefix: client_secret.chars().take(8).collect(),
    };
    cpui::run(options, app)?;
    Ok(())
}
