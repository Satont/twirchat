use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use tempfile::TempDir;
use twirchat_cpui::config::{
    AppConfig, DEFAULT_PROD_BACKEND_URL, app_version, derive_backend_ws_url, normalize_version_str,
    release_target_channel,
};
use twirchat_cpui::integrations::system::escape_applescript_string;
use twirchat_cpui::store::Database;
#[cfg(feature = "updater")]
use twirchat_cpui::updater::prepare_linux_update_locator;
use twirchat_cpui::updater::{
    APP_ID, ReleaseSmokeReport, UpdateService, UpdateStatus, read_skipped_sha256,
    write_skipped_sha256,
};

#[cfg(all(feature = "updater", unix))]
fn sample_nuspec(app_id: &str, version: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://schemas.microsoft.com/packaging/2010/07/nuspec.xsd">
  <metadata>
    <id>{app_id}</id>
    <title>TwirChat</title>
    <description>TwirChat desktop</description>
    <authors>Satont</authors>
    <version>{version}</version>
    <channel>linux-x64</channel>
    <mainExe>twirchat</mainExe>
    <os>linux</os>
    <rid>linux-x64</rid>
    <machineArchitecture>x64</machineArchitecture>
  </metadata>
</package>"#
    )
}

#[test]
fn release_smoke_flag_prints_expected_json_without_gui() {
    let temp_cwd = TempDir::new().expect("create temp cwd");
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_twirchat-cpui"));

    let output = Command::new(&bin)
        .arg("--twirchat-release-smoke")
        .current_dir(temp_cwd.path())
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("TWIRCHAT_DEV")
        .env_remove("NODE_ENV")
        .env_remove("CHATRIX_BACKEND_URL")
        .env_remove("TWIRCHAT_BACKEND_URL")
        .env_remove("CHATRIX_BACKEND_WS_URL")
        .output()
        .expect("execute twirchat-cpui --twirchat-release-smoke");

    assert!(
        output.status.success(),
        "release smoke exited non-zero: status={:?}, stderr={}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).expect("valid utf8 stdout");
    let report: ReleaseSmokeReport =
        serde_json::from_str(stdout.trim()).expect("stdout must be a single valid JSON object");

    assert_eq!(report.app_id, APP_ID);
    assert_eq!(report.version, app_version());
    assert_eq!(report.environment, "production");
    assert_eq!(report.target, release_target_channel());
    assert_eq!(report.velopack_startup, cfg!(feature = "updater"));

    let expected_backend = option_env!("TWIRCHAT_BACKEND_URL")
        .or(option_env!("CHATRIX_BACKEND_URL"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_PROD_BACKEND_URL);
    assert_eq!(report.backend_url, expected_backend);
    assert_eq!(
        report.backend_ws_url,
        derive_backend_ws_url(expected_backend)
    );

    assert_eq!(
        fs::canonicalize(&report.executable).expect("canonical exe"),
        fs::canonicalize(&bin).expect("canonical expected bin")
    );
    assert_eq!(
        fs::canonicalize(&report.cwd).expect("canonical cwd"),
        fs::canonicalize(temp_cwd.path()).expect("canonical expected cwd")
    );
}

#[test]
fn release_smoke_flag_respects_runtime_backend_and_dev_mode() {
    let temp_cwd = TempDir::new().expect("create temp cwd");
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_twirchat-cpui"));

    let output = Command::new(&bin)
        .arg("--twirchat-release-smoke")
        .current_dir(temp_cwd.path())
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env("TWIRCHAT_DEV", "1")
        .env("TWIRCHAT_BACKEND_URL", "https://staging.twir.app")
        .env_remove("CHATRIX_BACKEND_URL")
        .env_remove("CHATRIX_BACKEND_WS_URL")
        .output()
        .expect("execute twirchat-cpui --twirchat-release-smoke in dev mode");

    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("valid utf8 stdout");
    let report: ReleaseSmokeReport =
        serde_json::from_str(stdout.trim()).expect("parse smoke report");

    assert_eq!(report.environment, "development");
    assert_eq!(report.backend_url, "https://staging.twir.app");
    assert_eq!(report.backend_ws_url, "wss://staging.twir.app/ws");
}

#[test]
fn config_resolves_versions_channels_and_env_overrides() {
    assert_eq!(normalize_version_str("v1.2.3"), Some("1.2.3"));
    assert_eq!(
        normalize_version_str(" V2.0.0-beta.1 "),
        Some("2.0.0-beta.1")
    );
    assert_eq!(normalize_version_str("1.4.0"), Some("1.4.0"));
    assert_eq!(normalize_version_str("  v  "), None);
    assert_eq!(normalize_version_str(""), None);

    assert!(!app_version().is_empty());
    assert!(!release_target_channel().is_empty());

    let home = Path::new("/tmp/twirchat-test-home");
    let mut env = HashMap::new();
    env.insert("TWIRCHAT_BACKEND_URL", "https://custom.twir.app");
    env.insert("TWIRCHAT_TWITCH_CLIENT_ID", "twitch-cid");
    env.insert("TWIRCHAT_KICK_CLIENT_ID", "kick-cid");
    env.insert("TWIRCHAT_VK_CLIENT_ID", "vk-cid");
    env.insert("TWIRCHAT_YOUTUBE_CLIENT_ID", "yt-cid");
    env.insert("TWIRCHAT_YOUTUBE_CLIENT_SECRET", "yt-secret");
    env.insert("TWIRCHAT_DONATIONALERTS_CLIENT_ID", "12345");
    env.insert("TWIRCHAT_DONATEX_CLIENT_ID", "donatex-cid");

    let cfg = AppConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string()), home);
    assert_eq!(cfg.endpoints.backend_url, "https://custom.twir.app");
    assert_eq!(cfg.backend_ws_url(), "wss://custom.twir.app/ws");
    assert_eq!(
        cfg.oauth_clients.twitch_client_id.as_deref(),
        Some("twitch-cid")
    );
    assert_eq!(
        cfg.oauth_clients.kick_client_id.as_deref(),
        Some("kick-cid")
    );
    assert_eq!(
        cfg.oauth_clients.vkplay_client_id.as_deref(),
        Some("vk-cid")
    );
    assert_eq!(
        cfg.oauth_clients.youtube_client_id.as_deref(),
        Some("yt-cid")
    );
    assert_eq!(
        cfg.oauth_clients.youtube_client_secret.as_deref(),
        Some("yt-secret")
    );
    assert_eq!(
        cfg.oauth_clients.donationalerts_client_id.as_deref(),
        Some("12345")
    );
    assert_eq!(
        cfg.oauth_clients.donatex_client_id.as_deref(),
        Some("donatex-cid")
    );
}

#[cfg(all(feature = "updater", unix))]
#[test]
fn linux_appimage_locator_stages_updater_outside_mount_and_restages_atomically() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    let tmp = TempDir::new().expect("create temp dir");
    let root = tmp.path();
    let mount_root = root.join("mounted-image");
    let current_bin_dir = mount_root.join("usr").join("bin");
    fs::create_dir_all(&current_bin_dir).expect("create mounted bin dir");

    let app_image = root.join("TwirChat.AppImage");
    fs::write(&app_image, b"#!/bin/sh\nexit 0\n").expect("write appimage");
    let alias = root.join("TwirChat-alias.AppImage");
    symlink(&app_image, &alias).expect("symlink appimage");

    fs::write(current_bin_dir.join("UpdateNix"), b"updater-v1").expect("write UpdateNix");
    fs::write(
        current_bin_dir.join("sq.version"),
        sample_nuspec(APP_ID, "1.0.0"),
    )
    .expect("write sq.version");

    let runtime_dir = root.join("profile").join("update-runtime");
    let packages_dir = root.join("packages");

    let locator =
        prepare_linux_update_locator(&alias, &current_bin_dir, &runtime_dir, &packages_dir)
            .expect("stage linux update locator");

    let expected_bin = runtime_dir.join("usr").join("bin");
    assert_eq!(
        locator.RootAppDir,
        fs::canonicalize(&app_image).expect("canonical appimage")
    );
    assert_eq!(locator.UpdateExePath, expected_bin.join("UpdateNix"));
    assert_eq!(locator.PackagesDir, packages_dir);
    assert_eq!(locator.ManifestPath, expected_bin.join("sq.version"));
    assert_eq!(locator.CurrentBinaryDir, expected_bin);
    assert!(locator.IsPortable);
    assert!(packages_dir.is_dir());

    // Permissions check: 0o755 on UpdateNix, 0o700 on runtime directories.
    let updater_mode = fs::metadata(&locator.UpdateExePath)
        .expect("stat UpdateNix")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(updater_mode, 0o755);

    for dir in [&runtime_dir, &runtime_dir.join("usr"), &expected_bin] {
        let mode = fs::metadata(dir)
            .expect("stat runtime dir")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o700);
    }

    // VelopackLocator must load cleanly even after the original FUSE mount disappears!
    let open_v1 = fs::File::open(&locator.UpdateExePath).expect("open staged v1 UpdateNix");
    let v1_ino = open_v1.metadata().expect("stat v1 inode").ino();

    // Restage v2 while v1 is held open and verify atomic inode replacement.
    fs::write(current_bin_dir.join("UpdateNix"), b"updater-v2").expect("write v2 UpdateNix");
    fs::write(
        current_bin_dir.join("sq.version"),
        sample_nuspec(APP_ID, "1.1.0"),
    )
    .expect("write v2 sq.version");

    let locator_v2 =
        prepare_linux_update_locator(&alias, &current_bin_dir, &runtime_dir, &packages_dir)
            .expect("restage v2 locator");

    let v2_ino = fs::metadata(&locator_v2.UpdateExePath)
        .expect("stat v2 inode")
        .ino();
    assert_ne!(
        v1_ino, v2_ino,
        "restaging must replace UpdateNix atomically"
    );
    drop(open_v1);

    // Failed staging (missing sq.version) must preserve previous runtime and leave no temp dirs.
    fs::remove_file(current_bin_dir.join("sq.version")).expect("remove sq.version");
    assert!(
        prepare_linux_update_locator(&alias, &current_bin_dir, &runtime_dir, &packages_dir)
            .is_err()
    );
    assert_eq!(
        fs::read(&locator_v2.UpdateExePath).expect("read preserved UpdateNix"),
        b"updater-v2"
    );
    let runtime_entries: Vec<String> = fs::read_dir(&runtime_dir)
        .expect("read runtime dir")
        .filter_map(|e| {
            e.ok()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
        })
        .collect();
    assert_eq!(runtime_entries, vec!["usr".to_string()]);

    // Remove the original mount completely and verify VelopackLocator still parses the staged manifest.
    fs::remove_dir_all(&mount_root).expect("remove original mounted image");
    let vp_locator =
        velopack::locator::VelopackLocator::new(&locator_v2).expect("load VelopackLocator");
    assert_eq!(vp_locator.get_manifest_id(), APP_ID);
    assert_eq!(vp_locator.get_manifest_version_full_string(), "1.1.0");
}

#[cfg(feature = "updater")]
#[test]
fn linux_appimage_locator_rejects_invalid_appimage_paths() {
    let tmp = TempDir::new().expect("create temp dir");
    let root = tmp.path();
    let bin_dir = root.join("bin");
    let runtime_dir = root.join("update-runtime");
    let packages_dir = root.join("packages");
    fs::create_dir_all(&bin_dir).expect("create bin dir");

    // Relative path
    assert!(
        prepare_linux_update_locator(
            Path::new("relative.AppImage"),
            &bin_dir,
            &runtime_dir,
            &packages_dir
        )
        .is_err()
    );

    // Missing file
    assert!(
        prepare_linux_update_locator(
            &root.join("missing.AppImage"),
            &bin_dir,
            &runtime_dir,
            &packages_dir
        )
        .is_err()
    );

    // Directory instead of file
    assert!(prepare_linux_update_locator(root, &bin_dir, &runtime_dir, &packages_dir).is_err());
    assert!(
        !runtime_dir
            .join("usr")
            .join("bin")
            .join("UpdateNix")
            .exists()
    );
}

#[test]
fn unpackaged_update_service_falls_back_gracefully_and_persists_skipped_sha() {
    let tmp = TempDir::new().expect("create temp profile dir");
    let db_path = tmp.path().join("db.sqlite");
    let db = Database::open(&db_path).expect("open sqlite db");

    write_skipped_sha256(&db, Some("sha256-sample-123"));
    assert_eq!(
        read_skipped_sha256(&db).as_deref(),
        Some("sha256-sample-123")
    );
    write_skipped_sha256(&db, None);
    assert_eq!(read_skipped_sha256(&db), None);

    let service = UpdateService::new();
    service.configure_with_db(tmp.path().to_path_buf(), db, None, false);

    assert_eq!(service.status(), UpdateStatus::Idle);
    assert_eq!(service.check_now_blocking(true), UpdateStatus::Unpackaged);
    assert_eq!(service.status(), UpdateStatus::Unpackaged);

    // Subsequent actions on unpackaged service must remain safe no-ops.
    service.download();
    service.apply_and_restart();
    assert_eq!(service.status(), UpdateStatus::Unpackaged);

    // Enabling auto-checks briefly then shutting down must not panic or hang.
    service.set_auto_check_enabled(true);
    std::thread::sleep(Duration::from_millis(20));
    service.shutdown();
}

#[test]
fn applescript_escaping_sanitizes_quotes_backslashes_and_newlines() {
    assert_eq!(
        escape_applescript_string("hello \"world\" \\ line1\nline2\r\t"),
        "hello \\\"world\\\" \\\\ line1 line2 "
    );
}

#[test]
fn config_prefers_vkplay_client_id_over_legacy_vk_client_id() {
    let home = Path::new("/tmp/twirchat-test-home");
    let mut env = HashMap::new();
    env.insert("TWIRCHAT_VKPLAY_CLIENT_ID", "vkplay-ci-secret");
    env.insert("TWIRCHAT_VK_CLIENT_ID", "vk-legacy-secret");

    let cfg = AppConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string()), home);
    assert_eq!(
        cfg.oauth_clients.vkplay_client_id.as_deref(),
        Some("vkplay-ci-secret")
    );
}

#[test]
fn updater_status_transition_marks_runtime_poll_visual_dirty() {
    let tmp = TempDir::new().expect("create temp profile dir");
    let db_path = tmp.path().join("db.sqlite");
    let mut env = HashMap::new();
    env.insert("DB_PATH", db_path.to_string_lossy().into_owned());
    let cfg = AppConfig::from_lookup(|k| env.get(k).cloned(), tmp.path());

    let mut runtime =
        twirchat_cpui::runtime::AppRuntime::new(cfg, false).expect("init offline AppRuntime");
    let updater = UpdateService::new();
    updater.configure_with_db(tmp.path().to_path_buf(), runtime.db.clone(), None, false);
    runtime.set_updater(updater.clone());

    assert_eq!(updater.revision(), 0);
    assert!(
        !runtime.poll(),
        "idle poll before updater transition must not be visually dirty"
    );

    let status = updater.check_now_blocking(true);
    assert_eq!(status, UpdateStatus::Unpackaged);
    assert!(
        updater.revision() > 0,
        "status transition Idle -> Unpackaged must increment updater revision"
    );
    assert!(
        runtime.poll(),
        "AppRuntime::poll() must report visual_dirty == true when updater status changes"
    );
    assert!(runtime.last_poll_visual_dirty);

    // Repeating check on an already-Unpackaged updater leaves status unchanged and must not
    // trigger a redundant visual redraw.
    let rev_before = updater.revision();
    assert_eq!(updater.check_now_blocking(true), UpdateStatus::Unpackaged);
    assert_eq!(updater.revision(), rev_before);
    assert!(
        !runtime.poll(),
        "subsequent poll with unchanged updater revision must not stay visually dirty"
    );

    updater.shutdown();
}

#[test]
fn rustls_crypto_provider_initializes_reqwest_and_wss_tungstenite_without_panic() {
    // Idempotent initialization must succeed even when both `ring` (reqwest) and `aws-lc-rs`
    // (velopack -> ureq) features are unified on `rustls 0.23`.
    twirchat_cpui::ensure_rustls_crypto_provider();
    twirchat_cpui::ensure_rustls_crypto_provider();

    let provider = rustls::crypto::CryptoProvider::get_default()
        .expect("process-level rustls CryptoProvider must be installed");
    assert!(
        !provider.cipher_suites.is_empty(),
        "installed rustls CryptoProvider must provide cipher suites"
    );

    // Direct `rustls::ClientConfig::builder()` uses the process-level default CryptoProvider.
    #[expect(
        deprecated,
        reason = "exercises the exact process-default rustls::ClientConfig::builder() path used by tokio-tungstenite"
    )]
    let _tls_config = rustls::ClientConfig::builder()
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();

    // Real reqwest clients (both direct builder and shared desktop helper) must initialize cleanly.
    let _direct_client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .expect("construct reqwest::Client with installed rustls CryptoProvider");
    let _shared_client = twirchat_cpui::net::build_http_client()
        .expect("construct shared desktop reqwest::Client with installed rustls CryptoProvider");

    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("build tokio test runtime");

    rt.block_on(async {
        // 1. Accepting loopback TCP listener guarantees `tokio_tungstenite::connect_async`
        //    passes TCP connect and enters `rustls::ClientConfig::builder()` + TLS handshake.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback listener");
        let live_port = listener.local_addr().expect("listener local addr").port();
        let accept_task = tokio::spawn(async move {
            if let Ok((stream, _)) = listener.accept().await {
                drop(stream);
            }
        });

        let wss_live_url = format!("wss://127.0.0.1:{live_port}");
        let tls_result = tokio_tungstenite::connect_async(&wss_live_url).await;
        assert!(
            tls_result.is_err(),
            "TLS handshake against immediately-closed loopback TCP peer must fail cleanly"
        );
        accept_task.await.expect("accept task completed");

        // 2. Closed loopback port must fail cleanly with a TCP I/O error rather than panicking.
        let closed_listener = std::net::TcpListener::bind("127.0.0.1:0")
            .expect("bind ephemeral port to reserve and close");
        let closed_port = closed_listener
            .local_addr()
            .expect("closed listener addr")
            .port();
        drop(closed_listener);

        let wss_closed_url = format!("wss://127.0.0.1:{closed_port}");
        let refused_result = tokio_tungstenite::connect_async(&wss_closed_url).await;
        match refused_result {
            Err(tokio_tungstenite::tungstenite::Error::Io(err)) => {
                assert_eq!(err.kind(), std::io::ErrorKind::ConnectionRefused);
            }
            Err(other) => {
                panic!("expected TCP ConnectionRefused for closed loopback port, got: {other:?}")
            }
            Ok(_) => panic!("connecting to closed loopback port unexpectedly succeeded"),
        }
    });
}
