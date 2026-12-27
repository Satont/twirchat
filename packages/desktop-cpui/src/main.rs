#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

#[cfg(feature = "mimalloc")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

use twirchat_cpui::assets::fonts::build_registered_font_set;
use twirchat_cpui::config::{AppConfig, app_version};
use twirchat_cpui::integrations::{SingleInstanceOutcome, acquire_single_instance};
use twirchat_cpui::runtime::AppRuntime;
use twirchat_cpui::ui::{DEFAULT_MAIN_WINDOW_SIZE, TwirChatApp, build_main_window_options};
use twirchat_cpui::updater::{UpdateService, build_release_smoke_json, run_velopack_startup_hook};

const MAX_DIAGNOSTIC_LOG_BYTES: u64 = 5 * 1024 * 1024;

#[derive(Clone)]
struct TeeLogWriter {
    file: Option<Arc<Mutex<File>>>,
}

struct TeeLogGuard {
    file: Option<Arc<Mutex<File>>>,
}

impl Write for TeeLogGuard {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        if let Some(f) = &self.file
            && let Ok(mut guard) = f.lock()
        {
            let _ = guard.write_all(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stderr().flush();
        if let Some(f) = &self.file
            && let Ok(mut guard) = f.lock()
        {
            let _ = guard.flush();
        }
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for TeeLogWriter {
    type Writer = TeeLogGuard;

    fn make_writer(&'a self) -> Self::Writer {
        TeeLogGuard {
            file: self.file.clone(),
        }
    }
}

fn open_rotating_log_file(profile_dir: &Path) -> Option<Arc<Mutex<File>>> {
    let logs_dir = profile_dir.join("logs");
    std::fs::create_dir_all(&logs_dir).ok()?;
    let log_path = logs_dir.join("twirchat.log");
    if let Ok(meta) = std::fs::metadata(&log_path)
        && meta.len() >= MAX_DIAGNOSTIC_LOG_BYTES
    {
        let backup = logs_dir.join("twirchat.log.1");
        let _ = std::fs::rename(&log_path, backup);
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)
        .ok()?;
    Some(Arc::new(Mutex::new(file)))
}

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

    let config = AppConfig::from_env_with_dev_dotenv(&[
        Path::new(env!("CARGO_MANIFEST_DIR")).join(".env"),
        std::path::PathBuf::from("packages/desktop-cpui/.env"),
        std::path::PathBuf::from(".env"),
    ]);
    let _single_instance_guard = match acquire_single_instance(&config.profile_dir) {
        SingleInstanceOutcome::Primary(guard) => guard,
        SingleInstanceOutcome::ActivatedExisting => {
            std::process::exit(0);
        }
    };

    let log_writer = TeeLogWriter {
        file: open_rotating_log_file(&config.profile_dir),
    };
    tracing_subscriber::fmt()
        .with_writer(log_writer)
        .with_ansi(false)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let runtime = AppRuntime::new(config.clone(), true)?;

    let start_minimized = runtime.prefs.app_settings.start_minimized;
    let initial_size = runtime
        .settings_store
        .load_main_window_size()
        .unwrap_or(DEFAULT_MAIN_WINDOW_SIZE);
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

    let options = build_main_window_options(&runtime, initial_size, Some(font_set));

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
