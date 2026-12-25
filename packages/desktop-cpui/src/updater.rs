#[cfg(feature = "updater")]
use std::fs;
#[cfg(feature = "updater")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(feature = "updater")]
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use cpui::Waker;
use serde::{Deserialize, Serialize};
#[cfg(feature = "updater")]
use uuid::Uuid;
#[cfg(feature = "updater")]
use velopack::locator::VelopackLocatorConfig;
#[cfg(feature = "updater")]
use velopack::sources::GithubSource;
#[cfg(feature = "updater")]
use velopack::{UpdateCheck, UpdateInfo, UpdateManager, UpdateOptions, VelopackApp};

use crate::config::{AppConfig, app_version, release_target_channel};
use crate::store::{Database, KEY_SKIPPED_UPDATE_SHA256, SettingsStore};

pub const APP_ID: &str = "dev.twirchat.app";
pub const RELEASE_REPOSITORY_URL: &str = "https://github.com/Satont/twirchat";
pub const SKIPPED_UPDATE_PREF_KEY: &str = KEY_SKIPPED_UPDATE_SHA256;
pub const DEFAULT_LINUX_PACKAGES_BASE: &str = "/var/tmp/velopack";

pub const AUTO_CHECK_INITIAL_DELAY: Duration = Duration::from_secs(15);
pub const AUTO_CHECK_INTERVAL: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, thiserror::Error)]
pub enum UpdaterError {
    #[error("The AppImage path must be absolute: {0}")]
    NonAbsoluteAppImage(PathBuf),
    #[error("The AppImage path must point to an existing file: {0}")]
    InvalidAppImageFile(PathBuf),
    #[error("APPIMAGE environment variable is not set")]
    MissingAppImageEnv,
    #[error("failed to resolve current executable directory: {0}")]
    CurrentExeUnavailable(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[cfg(feature = "updater")]
    #[error("Velopack error: {0}")]
    Velopack(#[from] velopack::Error),
}

/// Runs the Velopack startup hook as early as possible in `main()`.
/// Handles `--veloapp-install`, `--veloapp-updated`, `--veloapp-obsolete`, and
/// `--veloapp-uninstall` installer callbacks and exits immediately when invoked by Velopack.
/// On Linux, `auto_apply_on_startup` is disabled so a failed AppImage update does not
/// close the application on subsequent shortcut launches.
pub fn run_velopack_startup_hook() {
    crate::ensure_rustls_crypto_provider();
    #[cfg(feature = "updater")]
    VelopackApp::build()
        .set_auto_apply_on_startup(!cfg!(target_os = "linux"))
        .run();
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseSmokeReport {
    pub app_id: String,
    pub version: String,
    pub backend_url: String,
    pub backend_ws_url: String,
    pub environment: String,
    pub target: String,
    pub velopack_startup: bool,
    pub executable: String,
    pub cwd: String,
}

/// Builds the structured `--twirchat-release-smoke` report validated by CI.
pub fn build_release_smoke_report(config: &AppConfig) -> ReleaseSmokeReport {
    let executable = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let environment = if config.is_dev {
        "development"
    } else {
        "production"
    };

    ReleaseSmokeReport {
        app_id: APP_ID.to_string(),
        version: app_version().to_string(),
        backend_url: config.endpoints.backend_url.clone(),
        backend_ws_url: config.backend_ws_url().to_string(),
        environment: environment.to_string(),
        target: release_target_channel().to_string(),
        velopack_startup: cfg!(feature = "updater"),
        executable,
        cwd,
    }
}

/// Serializes the `--twirchat-release-smoke` JSON payload for stdout.
pub fn build_release_smoke_json(config: &AppConfig) -> String {
    let report = build_release_smoke_report(config);
    serde_json::to_string(&report).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(feature = "updater")]
struct StagingCleanupGuard(PathBuf);

#[cfg(feature = "updater")]
impl Drop for StagingCleanupGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(all(feature = "updater", unix))]
fn set_unix_mode(path: &Path, mode: u32) -> Result<(), std::io::Error> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(all(feature = "updater", not(unix)))]
fn set_unix_mode(_path: &Path, _mode: u32) -> Result<(), std::io::Error> {
    Ok(())
}

/// Stages `UpdateNix` (`0o755`) and `sq.version` from an AppImage's mounted `usr/bin`
/// into an external writable `<profile_dir>/update-runtime/usr/bin/` directory so `UpdateNix`
/// can atomically replace the `.AppImage` file after the running process exits and the FUSE
/// mount disappears.
#[cfg(feature = "updater")]
pub fn prepare_linux_update_locator(
    app_image: &Path,
    current_binary_dir: &Path,
    runtime_directory: &Path,
    packages_directory: &Path,
) -> Result<VelopackLocatorConfig, UpdaterError> {
    if !app_image.is_absolute() {
        return Err(UpdaterError::NonAbsoluteAppImage(app_image.to_path_buf()));
    }
    let canonical_app_image = fs::canonicalize(app_image)?;
    if !fs::metadata(&canonical_app_image)?.is_file() {
        return Err(UpdaterError::InvalidAppImageFile(canonical_app_image));
    }

    let runtime_usr_dir = runtime_directory.join("usr");
    let runtime_bin_dir = runtime_usr_dir.join("bin");
    fs::create_dir_all(&runtime_bin_dir)?;
    fs::create_dir_all(packages_directory)?;

    set_unix_mode(runtime_directory, 0o700)?;
    set_unix_mode(&runtime_usr_dir, 0o700)?;
    set_unix_mode(&runtime_bin_dir, 0o700)?;

    let staging_dir = runtime_directory.join(format!(
        ".staging-{}-{}",
        std::process::id(),
        Uuid::new_v4().simple()
    ));
    fs::create_dir_all(&staging_dir)?;
    let _cleanup = StagingCleanupGuard(staging_dir.clone());

    let src_updater = current_binary_dir.join("UpdateNix");
    let src_manifest = current_binary_dir.join("sq.version");
    let tmp_updater = staging_dir.join("UpdateNix");
    let tmp_manifest = staging_dir.join("sq.version");

    fs::copy(&src_updater, &tmp_updater)?;
    fs::copy(&src_manifest, &tmp_manifest)?;
    set_unix_mode(&tmp_updater, 0o755)?;
    set_unix_mode(&tmp_manifest, 0o600)?;

    let final_manifest = runtime_bin_dir.join("sq.version");
    let final_updater = runtime_bin_dir.join("UpdateNix");

    // Atomic rename keeps any already-executing UpdateNix inode alive during restaging.
    fs::rename(&tmp_manifest, &final_manifest)?;
    fs::rename(&tmp_updater, &final_updater)?;

    Ok(VelopackLocatorConfig {
        RootAppDir: canonical_app_image,
        UpdateExePath: final_updater,
        PackagesDir: packages_directory.to_path_buf(),
        ManifestPath: final_manifest,
        CurrentBinaryDir: runtime_bin_dir,
        IsPortable: true,
    })
}

/// Live UI-facing state of the Velopack OTA updater.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Idle,
    Unpackaged,
    Checking,
    UpToDate {
        checked_at_version: String,
    },
    Available {
        version: String,
        sha256: String,
        size_bytes: u64,
        release_notes: Option<String>,
    },
    Downloading {
        version: String,
        progress_percent: u8,
    },
    ReadyToRestart {
        version: String,
    },
    Error(String),
}

#[cfg(feature = "updater")]
enum ManagerSlot {
    Uninitialized,
    Ready(UpdateManager),
    Unpackaged,
}

#[derive(Default)]
struct AutoCheckSignal {
    enabled: bool,
    shutdown: bool,
}

#[cfg(feature = "updater")]
type ShutdownHook = Box<dyn Fn() + Send + Sync>;
#[cfg(feature = "updater")]
type ExitHook = Box<dyn Fn(i32) + Send + Sync>;

struct UpdaterState {
    status: UpdateStatus,
    banner_dismissed: bool,
    #[cfg(feature = "updater")]
    manager: ManagerSlot,
    #[cfg(feature = "updater")]
    pending_update: Option<UpdateInfo>,
    #[cfg(feature = "updater")]
    in_flight_check: bool,
    #[cfg(feature = "updater")]
    in_flight_download: bool,
    #[cfg(feature = "updater")]
    in_flight_apply: bool,
    #[cfg(feature = "updater")]
    profile_dir: Option<PathBuf>,
    db: Option<Database>,
    waker: Option<Waker>,
    #[cfg(feature = "updater")]
    shutdown_hook: Option<ShutdownHook>,
    #[cfg(feature = "updater")]
    exit_hook: Option<ExitHook>,
    configured: bool,
}

impl Default for UpdaterState {
    fn default() -> Self {
        Self {
            status: UpdateStatus::Idle,
            banner_dismissed: false,
            #[cfg(feature = "updater")]
            manager: ManagerSlot::Uninitialized,
            #[cfg(feature = "updater")]
            pending_update: None,
            #[cfg(feature = "updater")]
            in_flight_check: false,
            #[cfg(feature = "updater")]
            in_flight_download: false,
            #[cfg(feature = "updater")]
            in_flight_apply: false,
            #[cfg(feature = "updater")]
            profile_dir: None,
            db: None,
            waker: None,
            #[cfg(feature = "updater")]
            shutdown_hook: None,
            #[cfg(feature = "updater")]
            exit_hook: None,
            configured: false,
        }
    }
}

struct UpdateServiceInner {
    state: Mutex<UpdaterState>,
    revision: AtomicU64,
    auto_signal: Mutex<AutoCheckSignal>,
    auto_cv: Condvar,
    auto_loop_started: AtomicBool,
}

/// Thread-safe handle to the Velopack OTA updater service.
#[derive(Clone)]
pub struct UpdateService {
    inner: Arc<UpdateServiceInner>,
}

static GLOBAL_UPDATER: OnceLock<UpdateService> = OnceLock::new();

impl Default for UpdateService {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdateService {
    /// Creates an independent `UpdateService` instance (useful for isolated tests).
    pub fn new() -> Self {
        crate::ensure_rustls_crypto_provider();
        Self {
            inner: Arc::new(UpdateServiceInner {
                state: Mutex::new(UpdaterState::default()),
                revision: AtomicU64::new(0),
                auto_signal: Mutex::new(AutoCheckSignal::default()),
                auto_cv: Condvar::new(),
                auto_loop_started: AtomicBool::new(false),
            }),
        }
    }

    /// Returns the process-wide singleton `UpdateService` shared across `main.rs`,
    /// `AppRuntime`, and the General Settings UI.
    pub fn global() -> Self {
        GLOBAL_UPDATER.get_or_init(Self::new).clone()
    }

    /// Configures profile path, SQLite database path, UI waker, and background auto-check timer.
    pub fn configure(
        &self,
        profile_dir: PathBuf,
        db_path: PathBuf,
        waker: Option<Waker>,
        auto_check_enabled: bool,
    ) {
        let db = match Database::open(&db_path) {
            Ok(db) => Some(db),
            Err(err) => {
                tracing::warn!(
                    db_path = %db_path.display(),
                    error = %err,
                    "Updater failed to open SQLite preferences database"
                );
                None
            }
        };
        self.apply_config(profile_dir, db, waker, auto_check_enabled);
    }

    /// Configures the updater using an already-opened `Database` handle.
    pub fn configure_with_db(
        &self,
        profile_dir: PathBuf,
        db: Database,
        waker: Option<Waker>,
        auto_check_enabled: bool,
    ) {
        self.apply_config(profile_dir, Some(db), waker, auto_check_enabled);
    }

    /// Lazily configures the updater if it has not been configured yet; otherwise updates
    /// the UI waker (when present) and auto-check enabled flag.
    pub fn ensure_configured_with_db(
        &self,
        profile_dir: PathBuf,
        db: Database,
        waker: Option<Waker>,
        auto_check_enabled: bool,
    ) {
        let already_configured = self
            .inner
            .state
            .lock()
            .map(|g| g.configured)
            .unwrap_or(false);
        if !already_configured {
            self.configure_with_db(profile_dir, db, waker, auto_check_enabled);
        } else {
            if let Some(w) = waker {
                self.set_waker(w);
            }
            self.set_auto_check_enabled(auto_check_enabled);
        }
    }

    fn apply_config(
        &self,
        profile_dir: PathBuf,
        db: Option<Database>,
        waker: Option<Waker>,
        auto_check_enabled: bool,
    ) {
        #[cfg(not(feature = "updater"))]
        let _ = profile_dir;
        if let Ok(mut guard) = self.inner.state.lock() {
            #[cfg(feature = "updater")]
            {
                guard.profile_dir = Some(profile_dir);
            }
            if db.is_some() {
                guard.db = db;
            }
            if waker.is_some() {
                guard.waker = waker;
            }
            guard.configured = true;
        }
        self.set_auto_check_enabled(auto_check_enabled);
        self.start_auto_check_loop(AUTO_CHECK_INITIAL_DELAY, AUTO_CHECK_INTERVAL);
    }

    /// Updates the `cpui::Waker` used to repaint the UI when update status changes.
    pub fn set_waker(&self, waker: Waker) {
        if let Ok(mut guard) = self.inner.state.lock() {
            guard.waker = Some(waker);
        }
    }

    /// Enables or disables the 10-minute background update check loop without spinning.
    pub fn set_auto_check_enabled(&self, enabled: bool) {
        if let Ok(mut sig) = self.inner.auto_signal.lock()
            && sig.enabled != enabled
        {
            sig.enabled = enabled;
            self.inner.auto_cv.notify_all();
        }
    }

    /// Registers a shutdown hook invoked right before `std::process::exit(0)` on apply/restart.
    pub fn set_shutdown_hook(&self, hook: impl Fn() + Send + Sync + 'static) {
        #[cfg(feature = "updater")]
        if let Ok(mut guard) = self.inner.state.lock() {
            guard.shutdown_hook = Some(Box::new(hook));
        }
        #[cfg(not(feature = "updater"))]
        let _ = hook;
    }

    #[cfg(test)]
    fn set_exit_hook(&self, hook: impl Fn(i32) + Send + Sync + 'static) {
        #[cfg(feature = "updater")]
        if let Ok(mut guard) = self.inner.state.lock() {
            guard.exit_hook = Some(Box::new(hook));
        }
        #[cfg(not(feature = "updater"))]
        let _ = hook;
    }

    /// Returns a monotonic counter incremented every time [`UpdateStatus`] transitions or
    /// banner visibility changes, allowing `AppRuntime::poll()` to mark `visual_dirty = true`
    /// for background updater wakes.
    pub fn revision(&self) -> u64 {
        self.inner.revision.load(Ordering::Acquire)
    }

    fn set_status_locked(&self, guard: &mut UpdaterState, next: UpdateStatus) {
        if guard.status != next {
            if matches!(next, UpdateStatus::ReadyToRestart { .. }) {
                guard.banner_dismissed = false;
            }
            guard.status = next;
            self.inner.revision.fetch_add(1, Ordering::Release);
        }
    }

    /// Returns a snapshot of the current update status.
    pub fn status(&self) -> UpdateStatus {
        self.inner
            .state
            .lock()
            .map(|g| g.status.clone())
            .unwrap_or(UpdateStatus::Idle)
    }

    /// Returns true when the Settings gear icon should display an update attention indicator
    /// (`Available`, `Downloading`, or `ReadyToRestart`), even after the main-window banner
    /// has been dismissed for the current session.
    pub fn has_attention_indicator(&self) -> bool {
        self.inner
            .state
            .lock()
            .map(|g| {
                matches!(
                    g.status,
                    UpdateStatus::Available { .. }
                        | UpdateStatus::Downloading { .. }
                        | UpdateStatus::ReadyToRestart { .. }
                )
            })
            .unwrap_or(false)
    }

    /// Returns the ready-to-install version for the main-window update banner when the
    /// status is [`UpdateStatus::ReadyToRestart`] and the banner has not been dismissed.
    pub fn ready_banner_version(&self) -> Option<String> {
        let guard = self.inner.state.lock().ok()?;
        if guard.banner_dismissed {
            return None;
        }
        match &guard.status {
            UpdateStatus::ReadyToRestart { version } => Some(version.clone()),
            _ => None,
        }
    }

    /// Returns true if the main-window update banner has been dismissed for this session.
    pub fn is_banner_dismissed(&self) -> bool {
        self.inner
            .state
            .lock()
            .map(|g| g.banner_dismissed)
            .unwrap_or(false)
    }

    /// Dismisses the main-window update banner for the current session while keeping
    /// `UpdateStatus::ReadyToRestart`, Settings -> General actions, and the Settings gear
    /// indicator dot available.
    pub fn dismiss_banner(&self) {
        let waker = {
            let Ok(mut guard) = self.inner.state.lock() else {
                return;
            };
            if guard.banner_dismissed {
                return;
            }
            guard.banner_dismissed = true;
            self.inner.revision.fetch_add(1, Ordering::Release);
            guard.waker.clone()
        };
        wake_ui(waker);
    }

    #[cfg(test)]
    pub(crate) fn set_status_for_test(&self, next: UpdateStatus) {
        let waker = {
            let Ok(mut guard) = self.inner.state.lock() else {
                return;
            };
            self.set_status_locked(&mut guard, next);
            guard.waker.clone()
        };
        wake_ui(waker);
    }

    /// Returns true if an update release is currently staged in memory for download/apply.
    pub fn has_pending_update(&self) -> bool {
        #[cfg(feature = "updater")]
        {
            self.inner
                .state
                .lock()
                .map(|g| g.pending_update.is_some())
                .unwrap_or(false)
        }
        #[cfg(not(feature = "updater"))]
        {
            false
        }
    }

    /// Starts the non-blocking background auto-check thread once per `UpdateService` instance.
    pub fn start_auto_check_loop(&self, initial_delay: Duration, interval: Duration) {
        if self
            .inner
            .auto_loop_started
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let service = self.clone();
        let spawn_res = thread::Builder::new()
            .name("twirchat-updater-timer".to_string())
            .spawn(move || {
                service.auto_check_worker(initial_delay, interval);
            });
        if let Err(err) = spawn_res {
            self.inner.auto_loop_started.store(false, Ordering::SeqCst);
            tracing::warn!(error = %err, "Failed to spawn updater timer thread");
        }
    }

    fn is_auto_check_active(&self) -> bool {
        self.inner
            .auto_signal
            .lock()
            .map(|sig| !sig.shutdown && sig.enabled)
            .unwrap_or(false)
    }

    fn auto_check_worker(&self, initial_delay: Duration, interval: Duration) {
        if !self.wait_until_enabled_or_shutdown(Some(initial_delay)) {
            return;
        }

        loop {
            if self.is_auto_check_active() {
                let status = self.check_now_blocking(false);
                if matches!(status, UpdateStatus::Unpackaged) {
                    // Stop background timer cleanly when running an unpackaged/dev build.
                    return;
                }
                if matches!(status, UpdateStatus::Available { .. }) && self.is_auto_check_active() {
                    self.download_blocking(false);
                }
            }

            if !self.wait_until_enabled_or_shutdown(Some(interval)) {
                return;
            }
        }
    }

    /// Blocks on the condvar until either shutdown (returns `false`) or `delay` elapses while
    /// `enabled` is true (returns `true`). When `enabled` is false, parks indefinitely with zero CPU.
    fn wait_until_enabled_or_shutdown(&self, delay: Option<Duration>) -> bool {
        let Ok(mut sig) = self.inner.auto_signal.lock() else {
            return false;
        };
        loop {
            if sig.shutdown {
                return false;
            }
            if !sig.enabled {
                let Ok(next) = self.inner.auto_cv.wait(sig) else {
                    return false;
                };
                sig = next;
                continue;
            }
            match delay {
                Some(wait_dur) => {
                    let Ok((next, timeout_res)) = self.inner.auto_cv.wait_timeout(sig, wait_dur)
                    else {
                        return false;
                    };
                    sig = next;
                    if sig.shutdown {
                        return false;
                    }
                    if timeout_res.timed_out() && sig.enabled {
                        return true;
                    }
                }
                None => return true,
            }
        }
    }

    /// Signals the background auto-check thread to exit cleanly.
    pub fn shutdown(&self) {
        if let Ok(mut sig) = self.inner.auto_signal.lock() {
            sig.shutdown = true;
            self.inner.auto_cv.notify_all();
        }
    }

    /// Triggers an asynchronous update check on a background thread.
    pub fn check_now(&self, manual: bool) {
        let service = self.clone();
        let _ = thread::Builder::new()
            .name("twirchat-updater-check".to_string())
            .spawn(move || {
                let _ = service.check_now_blocking(manual);
            });
    }

    /// Synchronously checks for updates against GitHub Releases via Velopack.
    /// Graceful no-op (`UpdateStatus::Unpackaged`) when the binary is not packaged by Velopack.
    #[cfg(not(feature = "updater"))]
    pub fn check_now_blocking(&self, _manual: bool) -> UpdateStatus {
        let waker = if let Ok(mut guard) = self.inner.state.lock() {
            self.set_status_locked(&mut guard, UpdateStatus::Unpackaged);
            guard.waker.clone()
        } else {
            None
        };
        wake_ui(waker);
        UpdateStatus::Unpackaged
    }

    /// Synchronously checks for updates against GitHub Releases via Velopack.
    /// Graceful no-op (`UpdateStatus::Unpackaged`) when the binary is not packaged by Velopack.
    #[cfg(feature = "updater")]
    pub fn check_now_blocking(&self, manual: bool) -> UpdateStatus {
        let manager = {
            let Ok(mut guard) = self.inner.state.lock() else {
                return UpdateStatus::Error("Updater lock poisoned".to_string());
            };
            if guard.in_flight_check || guard.in_flight_download || guard.in_flight_apply {
                return guard.status.clone();
            }
            if matches!(guard.status, UpdateStatus::ReadyToRestart { .. }) && !manual {
                return guard.status.clone();
            }

            let resolved = match &guard.manager {
                ManagerSlot::Ready(mgr) => Some(mgr.clone()),
                ManagerSlot::Unpackaged => {
                    self.set_status_locked(&mut guard, UpdateStatus::Unpackaged);
                    let waker = guard.waker.clone();
                    drop(guard);
                    wake_ui(waker);
                    return UpdateStatus::Unpackaged;
                }
                ManagerSlot::Uninitialized => None,
            };

            guard.in_flight_check = true;
            if manual {
                self.set_status_locked(&mut guard, UpdateStatus::Checking);
            }
            let waker = guard.waker.clone();
            drop(guard);
            if manual {
                wake_ui(waker);
            }
            resolved
        };

        let manager = match manager {
            Some(mgr) => mgr,
            None => match create_default_update_manager() {
                Ok(mgr) => {
                    if let Ok(mut guard) = self.inner.state.lock() {
                        guard.manager = ManagerSlot::Ready(mgr.clone());
                    }
                    mgr
                }
                Err(err) => {
                    tracing::debug!(
                        error = %err,
                        "Velopack UpdateManager unavailable; running as unpackaged build"
                    );
                    let waker = if let Ok(mut guard) = self.inner.state.lock() {
                        guard.manager = ManagerSlot::Unpackaged;
                        guard.in_flight_check = false;
                        self.set_status_locked(&mut guard, UpdateStatus::Unpackaged);
                        guard.waker.clone()
                    } else {
                        None
                    };
                    wake_ui(waker);
                    return UpdateStatus::Unpackaged;
                }
            },
        };

        let current_version = manager.get_current_version_as_string();
        let check_result = manager.check_for_updates();

        let db_opt = self.inner.state.lock().ok().and_then(|g| g.db.clone());
        let skipped_sha = db_opt.as_ref().and_then(read_skipped_sha256);

        let (next_status, waker) = {
            let Ok(mut guard) = self.inner.state.lock() else {
                return UpdateStatus::Error("Updater lock poisoned".to_string());
            };
            guard.in_flight_check = false;

            match check_result {
                Ok(UpdateCheck::UpdateAvailable(info)) => {
                    let target = &info.TargetFullRelease;
                    let sha = target.SHA256.trim().to_string();
                    let is_skipped = !manual
                        && !sha.is_empty()
                        && skipped_sha
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case(&sha));

                    if is_skipped {
                        guard.pending_update = None;
                        self.set_status_locked(&mut guard, UpdateStatus::Idle);
                    } else {
                        let already_ready = matches!(
                            &guard.status,
                            UpdateStatus::ReadyToRestart { version } if version == &target.Version
                        ) && guard.pending_update.as_ref().is_some_and(|p| {
                            !sha.is_empty() && p.TargetFullRelease.SHA256.eq_ignore_ascii_case(&sha)
                        });

                        let version = target.Version.clone();
                        let size_bytes = target.Size;
                        let release_notes = non_empty_trimmed(&target.NotesMarkdown);

                        guard.pending_update = Some(*info);
                        let next = if already_ready {
                            UpdateStatus::ReadyToRestart { version }
                        } else {
                            UpdateStatus::Available {
                                version,
                                sha256: sha,
                                size_bytes,
                                release_notes,
                            }
                        };
                        self.set_status_locked(&mut guard, next);
                    }
                }
                Ok(UpdateCheck::NoUpdateAvailable | UpdateCheck::RemoteIsEmpty) => {
                    guard.pending_update = None;
                    self.set_status_locked(
                        &mut guard,
                        UpdateStatus::UpToDate {
                            checked_at_version: current_version,
                        },
                    );
                }
                Err(err) => {
                    let formatted = format_updater_error(&err);
                    if manual {
                        self.set_status_locked(&mut guard, UpdateStatus::Error(formatted));
                    } else {
                        tracing::warn!(error = %formatted, "Automatic update check failed");
                    }
                }
            }
            (guard.status.clone(), guard.waker.clone())
        };

        wake_ui(waker);
        next_status
    }

    #[cfg(feature = "updater")]
    fn begin_download(&self, clear_skipped: bool) -> Option<(UpdateManager, UpdateInfo)> {
        let (manager, info, db_opt, waker) = {
            let Ok(mut guard) = self.inner.state.lock() else {
                return None;
            };
            if guard.in_flight_download || guard.in_flight_apply {
                return None;
            }
            if matches!(guard.status, UpdateStatus::ReadyToRestart { .. }) {
                return None;
            }
            let info = guard.pending_update.clone()?;
            let ManagerSlot::Ready(mgr) = &guard.manager else {
                return None;
            };
            let mgr = mgr.clone();
            let version = info.TargetFullRelease.Version.clone();
            guard.in_flight_download = true;
            self.set_status_locked(
                &mut guard,
                UpdateStatus::Downloading {
                    version,
                    progress_percent: 0,
                },
            );
            (mgr, info, guard.db.clone(), guard.waker.clone())
        };

        // User explicitly chose to download — clear any skipped-version marker.
        if clear_skipped && let Some(ref db) = db_opt {
            clear_skipped_if_matches(db, &info.TargetFullRelease.SHA256);
        }
        wake_ui(waker);
        Some((manager, info))
    }

    /// Starts downloading the currently available update on a background thread with
    /// integer-percentage progress coalescing.
    #[cfg(not(feature = "updater"))]
    pub fn download(&self) {}

    /// Starts downloading the currently available update on a background thread with
    /// integer-percentage progress coalescing.
    #[cfg(feature = "updater")]
    pub fn download(&self) {
        let Some((manager, info)) = self.begin_download(true) else {
            return;
        };
        let service = self.clone();
        if let Err(err) = thread::Builder::new()
            .name("twirchat-updater-download".to_string())
            .spawn(move || {
                service.download_worker(manager, info, true);
            })
        {
            tracing::warn!(error = %err, "Failed to spawn updater download thread");
            if let Ok(mut guard) = self.inner.state.lock() {
                guard.in_flight_download = false;
                self.set_status_locked(
                    &mut guard,
                    UpdateStatus::Error(format!("Failed to start download thread: {err}")),
                );
            }
        }
    }

    /// Synchronously downloads the currently available update in the background auto-check
    /// loop so updates transition straight to [`UpdateStatus::ReadyToRestart`].
    #[cfg(not(feature = "updater"))]
    fn download_blocking(&self, _manual: bool) {}

    /// Synchronously downloads the currently available update in the background auto-check
    /// loop so updates transition straight to [`UpdateStatus::ReadyToRestart`].
    #[cfg(feature = "updater")]
    fn download_blocking(&self, manual: bool) {
        let Some((manager, info)) = self.begin_download(manual) else {
            return;
        };
        self.download_worker(manager, info, manual);
    }

    #[cfg(feature = "updater")]
    fn download_worker(&self, manager: UpdateManager, info: UpdateInfo, manual: bool) {
        let version = info.TargetFullRelease.Version.clone();
        let (tx, rx) = mpsc::channel::<i16>();

        let result = thread::scope(|scope| {
            let progress_service = self.clone();
            let progress_version = version.clone();
            scope.spawn(move || {
                let mut last_percent: u8 = 0;
                while let Ok(raw_pct) = rx.recv() {
                    let pct = raw_pct.clamp(0, 100) as u8;
                    if pct == last_percent {
                        continue;
                    }
                    last_percent = pct;
                    let waker = if let Ok(mut guard) = progress_service.inner.state.lock() {
                        if !guard.in_flight_download {
                            break;
                        }
                        progress_service.set_status_locked(
                            &mut guard,
                            UpdateStatus::Downloading {
                                version: progress_version.clone(),
                                progress_percent: pct,
                            },
                        );
                        guard.waker.clone()
                    } else {
                        break;
                    };
                    wake_ui(waker);
                }
            });

            let download_res = manager.download_updates(&info, Some(tx));
            // `tx` is dropped here when `download_updates` finishes, allowing the progress thread to exit.
            download_res
        });

        let waker = if let Ok(mut guard) = self.inner.state.lock() {
            guard.in_flight_download = false;
            let next = match result {
                Ok(()) => UpdateStatus::ReadyToRestart { version },
                Err(err) => {
                    let formatted = format_updater_error(&err);
                    if manual {
                        UpdateStatus::Error(formatted)
                    } else {
                        tracing::warn!(error = %formatted, "Automatic update download failed");
                        let target = &info.TargetFullRelease;
                        UpdateStatus::Available {
                            version: target.Version.clone(),
                            sha256: target.SHA256.trim().to_string(),
                            size_bytes: target.Size,
                            release_notes: non_empty_trimmed(&target.NotesMarkdown),
                        }
                    }
                }
            };
            self.set_status_locked(&mut guard, next);
            guard.waker.clone()
        } else {
            None
        };

        wake_ui(waker);
    }

    /// Retries a failed download if an update is already pending, or triggers a manual check.
    pub fn retry(&self) {
        if self.has_pending_update() {
            self.download();
        } else {
            self.check_now(true);
        }
    }

    /// Persists the available update's SHA256 to SQLite (`gpuix_ui_skipped_update_sha256`) so
    /// automatic checks skip it, and resets status to `Idle`.
    pub fn skip_available_version(&self) {
        let (sha_opt, db_opt, waker) = {
            let Ok(mut guard) = self.inner.state.lock() else {
                return;
            };
            #[cfg(feature = "updater")]
            if guard.in_flight_download || guard.in_flight_apply {
                return;
            }
            #[cfg(feature = "updater")]
            let sha = guard
                .pending_update
                .as_ref()
                .map(|i| i.TargetFullRelease.SHA256.trim().to_string())
                .filter(|s| !s.is_empty())
                .or_else(|| match &guard.status {
                    UpdateStatus::Available { sha256, .. } if !sha256.is_empty() => {
                        Some(sha256.clone())
                    }
                    _ => None,
                });
            #[cfg(not(feature = "updater"))]
            let sha = match &guard.status {
                UpdateStatus::Available { sha256, .. } if !sha256.is_empty() => {
                    Some(sha256.clone())
                }
                _ => None,
            };
            #[cfg(feature = "updater")]
            {
                guard.pending_update = None;
            }
            self.set_status_locked(&mut guard, UpdateStatus::Idle);
            (sha, guard.db.clone(), guard.waker.clone())
        };

        if let (Some(db), Some(sha)) = (db_opt, sha_opt) {
            write_skipped_sha256(&db, Some(&sha));
        }
        wake_ui(waker);
    }

    /// Launches Velopack's updater helper to wait for process exit, apply the downloaded update,
    /// and restart TwirChat, then flushes SQLite / shutdown hook and exits cleanly.
    #[cfg(not(feature = "updater"))]
    pub fn apply_and_restart(&self) {}

    /// Launches Velopack's updater helper to wait for process exit, apply the downloaded update,
    /// and restart TwirChat, then flushes SQLite / shutdown hook and exits cleanly.
    #[cfg(feature = "updater")]
    pub fn apply_and_restart(&self) {
        let (manager, info, profile_dir) = {
            let Ok(mut guard) = self.inner.state.lock() else {
                return;
            };
            if guard.in_flight_apply || guard.in_flight_download {
                return;
            }
            if !matches!(guard.status, UpdateStatus::ReadyToRestart { .. }) {
                return;
            }
            let Some(info) = guard.pending_update.clone() else {
                return;
            };
            let ManagerSlot::Ready(mgr) = &guard.manager else {
                return;
            };
            let mgr = mgr.clone();
            guard.in_flight_apply = true;
            (mgr, info, guard.profile_dir.clone())
        };

        let service = self.clone();
        let _ = thread::Builder::new()
            .name("twirchat-updater-apply".to_string())
            .spawn(move || {
                service.apply_worker(manager, info, profile_dir);
            });
    }

    #[cfg(feature = "updater")]
    fn apply_worker(&self, manager: UpdateManager, info: UpdateInfo, profile_dir: Option<PathBuf>) {
        let apply_result: Result<(), UpdaterError> = (|| {
            let apply_manager = prepare_apply_manager(&manager, profile_dir.as_deref())?;
            apply_manager.wait_exit_then_apply_updates(&info, false, true, Vec::<String>::new())?;
            Ok(())
        })();

        match apply_result {
            Ok(()) => {
                self.shutdown();
                let (db_opt, has_custom_exit) = {
                    let Ok(guard) = self.inner.state.lock() else {
                        std::process::exit(0);
                    };
                    if let Some(ref hook) = guard.shutdown_hook {
                        hook();
                    }
                    (guard.db.clone(), guard.exit_hook.is_some())
                };
                if let Some(db) = db_opt {
                    flush_sqlite_wal(&db);
                }
                if has_custom_exit {
                    if let Ok(guard) = self.inner.state.lock()
                        && let Some(ref exit_fn) = guard.exit_hook
                    {
                        exit_fn(0);
                    }
                } else {
                    std::process::exit(0);
                }
            }
            Err(err) => {
                let msg = err.to_string();
                let waker = if let Ok(mut guard) = self.inner.state.lock() {
                    guard.in_flight_apply = false;
                    self.set_status_locked(&mut guard, UpdateStatus::Error(msg));
                    guard.waker.clone()
                } else {
                    None
                };
                wake_ui(waker);
            }
        }
    }
}

#[cfg(feature = "updater")]
fn default_update_options() -> UpdateOptions {
    UpdateOptions {
        AllowVersionDowngrade: false,
        ExplicitChannel: Some(release_target_channel().to_string()),
        MaximumDeltasBeforeFallback: 10,
    }
}

#[cfg(feature = "updater")]
fn create_default_update_manager() -> Result<UpdateManager, velopack::Error> {
    crate::ensure_rustls_crypto_provider();
    let source = GithubSource::new(RELEASE_REPOSITORY_URL, None, false);
    UpdateManager::new(source, Some(default_update_options()), None)
}

#[cfg(all(feature = "updater", target_os = "linux"))]
fn prepare_apply_manager(
    manager: &UpdateManager,
    profile_dir: Option<&Path>,
) -> Result<UpdateManager, UpdaterError> {
    let app_image = std::env::var_os("APPIMAGE")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .ok_or(UpdaterError::MissingAppImageEnv)?;

    let current_exe =
        std::env::current_exe().map_err(|e| UpdaterError::CurrentExeUnavailable(e.to_string()))?;
    let current_binary_dir = current_exe.parent().ok_or_else(|| {
        UpdaterError::CurrentExeUnavailable("executable has no parent directory".to_string())
    })?;

    let base_profile = profile_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| crate::config::resolve_user_home_dir().join(".twirchat"));
    let runtime_directory = base_profile.join("update-runtime");
    let app_id = manager.get_app_id();
    let app_id_dir = if app_id.trim().is_empty() {
        APP_ID
    } else {
        app_id.as_str()
    };
    let packages_directory = PathBuf::from(DEFAULT_LINUX_PACKAGES_BASE)
        .join(app_id_dir)
        .join("packages");

    let locator = prepare_linux_update_locator(
        &app_image,
        current_binary_dir,
        &runtime_directory,
        &packages_directory,
    )?;

    let source = GithubSource::new(RELEASE_REPOSITORY_URL, None, false);
    Ok(UpdateManager::new(
        source,
        Some(default_update_options()),
        Some(locator),
    )?)
}

#[cfg(all(feature = "updater", not(target_os = "linux")))]
fn prepare_apply_manager(
    manager: &UpdateManager,
    _profile_dir: Option<&Path>,
) -> Result<UpdateManager, UpdaterError> {
    Ok(manager.clone())
}

fn wake_ui(waker: Option<Waker>) {
    if let Some(w) = waker {
        w.wake();
    }
}

#[cfg(feature = "updater")]
fn non_empty_trimmed(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Reads `gpuix_ui_skipped_update_sha256` from SQLite `settings`, accepting both raw strings
/// and JSON-quoted strings for full GPUIX interoperability.
pub fn read_skipped_sha256(db: &Database) -> Option<String> {
    let store = SettingsStore::new(db.clone());
    let raw = store.load_skipped_update_sha256().ok().flatten()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('"')
        && trimmed.ends_with('"')
        && let Ok(parsed) = serde_json::from_str::<String>(trimmed)
    {
        let inner = parsed.trim();
        return (!inner.is_empty()).then(|| inner.to_string());
    }
    Some(trimmed.to_string())
}

/// Writes or clears `gpuix_ui_skipped_update_sha256` in SQLite `settings`.
pub fn write_skipped_sha256(db: &Database, sha256: Option<&str>) {
    let store = SettingsStore::new(db.clone());
    if let Err(err) = store.save_skipped_update_sha256(sha256) {
        tracing::warn!(error = %err, "Failed to persist skipped update SHA256");
    }
}

#[cfg(any(feature = "updater", test))]
fn clear_skipped_if_matches(db: &Database, sha256: &str) {
    let target = sha256.trim();
    if target.is_empty() {
        return;
    }
    if let Some(existing) = read_skipped_sha256(db)
        && existing.eq_ignore_ascii_case(target)
    {
        write_skipped_sha256(db, None);
    }
}

#[cfg(feature = "updater")]
fn flush_sqlite_wal(db: &Database) {
    if let Ok(conn) = db.lock() {
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
}

/// Translates Velopack errors into concise user-facing text (detecting GitHub HTTP 403/429 rate limits).
#[cfg(feature = "updater")]
pub fn format_updater_error(err: &velopack::Error) -> String {
    let raw = err.to_string();
    if is_rate_limit_error(&raw) {
        return "GitHub update rate limit reached (HTTP 403/429). Please try again later."
            .to_string();
    }
    raw
}

#[cfg(any(feature = "updater", test))]
fn is_rate_limit_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("http status: 403")
        || lower.contains("http status: 429")
        || lower.contains("status code: 403")
        || lower.contains("status code: 429")
        || lower.contains("status 403")
        || lower.contains("status 429")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_github_rate_limit_errors() {
        assert!(is_rate_limit_error(
            "Network error: Http error: http status: 403;"
        ));
        assert!(is_rate_limit_error("Http error: status code: 429"));
        assert!(!is_rate_limit_error("feed unavailable"));
    }

    #[test]
    fn skipped_sha_reads_raw_and_json_quoted_values() {
        let db = Database::open_in_memory().unwrap();
        let store = SettingsStore::new(db.clone());
        store
            .set_raw(SKIPPED_UPDATE_PREF_KEY, "\"abc123def\"")
            .unwrap();
        assert_eq!(read_skipped_sha256(&db).as_deref(), Some("abc123def"));

        write_skipped_sha256(&db, Some("deadbeef"));
        assert_eq!(read_skipped_sha256(&db).as_deref(), Some("deadbeef"));

        clear_skipped_if_matches(&db, "DEADBEEF");
        assert_eq!(read_skipped_sha256(&db), None);
    }

    #[test]
    fn unpackaged_service_falls_back_gracefully_and_exit_hook_sets() {
        let service = UpdateService::new();
        service.set_exit_hook(|_| {});
        let status = service.check_now_blocking(true);
        assert_eq!(status, UpdateStatus::Unpackaged);
        assert_eq!(service.status(), UpdateStatus::Unpackaged);
        service.shutdown();
    }

    #[test]
    fn banner_dismissal_bumps_revision_and_preserves_gear_indicator() {
        let service = UpdateService::new();
        assert!(!service.has_attention_indicator());
        assert_eq!(service.ready_banner_version(), None);
        assert!(!service.is_banner_dismissed());

        service.set_status_for_test(UpdateStatus::Available {
            version: "2.0.0".to_string(),
            sha256: "abc".to_string(),
            size_bytes: 1024,
            release_notes: None,
        });
        assert!(service.has_attention_indicator());
        assert_eq!(service.ready_banner_version(), None);

        service.set_status_for_test(UpdateStatus::Downloading {
            version: "2.0.0".to_string(),
            progress_percent: 42,
        });
        assert!(service.has_attention_indicator());
        assert_eq!(service.ready_banner_version(), None);

        service.set_status_for_test(UpdateStatus::ReadyToRestart {
            version: "2.0.0".to_string(),
        });
        assert!(service.has_attention_indicator());
        assert_eq!(service.ready_banner_version().as_deref(), Some("2.0.0"));
        assert!(!service.is_banner_dismissed());

        let rev_before_dismiss = service.revision();
        service.dismiss_banner();
        assert!(
            service.revision() > rev_before_dismiss,
            "dismiss_banner() must bump revision for AppRuntime::poll()"
        );
        assert!(service.is_banner_dismissed());
        assert_eq!(service.ready_banner_version(), None);
        // Dismissing the banner must keep ReadyToRestart and gear indicator active.
        assert!(service.has_attention_indicator());
        assert_eq!(
            service.status(),
            UpdateStatus::ReadyToRestart {
                version: "2.0.0".to_string()
            }
        );

        // Repeated dismiss is a no-op and does not bump revision.
        let rev_after_dismiss = service.revision();
        service.dismiss_banner();
        assert_eq!(service.revision(), rev_after_dismiss);

        // Re-setting the same ReadyToRestart version does not reopen the dismissed banner.
        service.set_status_for_test(UpdateStatus::ReadyToRestart {
            version: "2.0.0".to_string(),
        });
        assert!(service.is_banner_dismissed());
        assert_eq!(service.ready_banner_version(), None);

        // A newer downloaded version re-enables the banner cleanly.
        service.set_status_for_test(UpdateStatus::ReadyToRestart {
            version: "2.1.0".to_string(),
        });
        assert!(!service.is_banner_dismissed());
        assert_eq!(service.ready_banner_version().as_deref(), Some("2.1.0"));
    }
}
