use std::cmp::Ordering;
use std::collections::HashSet;
#[cfg(feature = "plugins-js")]
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(feature = "plugins-js")]
use std::time::Duration;

use axum::Router;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use tempfile::TempDir;
#[cfg(feature = "plugins-js")]
use tokio::sync::mpsc;

#[cfg(feature = "plugins-js")]
use twirchat_cpui::integrations::{
    PluginChannel, PluginCommandInput, PluginHost, PluginHostAction, download_remote_plugin,
    read_remote_plugin_manifest,
};
use twirchat_cpui::integrations::{
    PluginManifest, build_plugin_http_client, compare_semver,
    download_remote_plugin_with_endpoints, install_local_plugin_package,
    install_remote_plugin_package, remote_manifest_url, remove_plugin_package,
    scan_installed_plugins, stage_remote_plugin_update, write_plugin_enabled_marker,
};

#[test]
fn remote_manifest_url_classifies_local_and_normalizes_github_links() {
    assert_eq!(
        remote_manifest_url("./plugins/manifest.json").unwrap(),
        None
    );
    assert_eq!(
        remote_manifest_url("/home/user/plugins/streamx/manifest.json").unwrap(),
        None
    );
    assert_eq!(
        remote_manifest_url(r"C:\plugins\streamx\manifest.json").unwrap(),
        None
    );
    assert_eq!(
        remote_manifest_url("\"/home/user/plugins/streamx\"").unwrap(),
        None
    );

    assert!(remote_manifest_url("http://example.com/manifest.json").is_err());
    assert!(remote_manifest_url("https://user:pass@example.com/manifest.json").is_err());

    assert_eq!(
        remote_manifest_url(
            "https://github.com/Satont/twirchat/blob/main/plugins/streamx/manifest.json#L1"
        )
        .unwrap(),
        Some(
            "https://raw.githubusercontent.com/Satont/twirchat/main/plugins/streamx/manifest.json"
                .to_string()
        )
    );
    assert_eq!(
        remote_manifest_url(
            "https://github.com/acme/chat/blob/refs/heads/team/chat/plugin/manifest.json"
        )
        .unwrap(),
        Some(
            "https://raw.githubusercontent.com/acme/chat/refs/heads/team/chat/plugin/manifest.json"
                .to_string()
        )
    );
    assert_eq!(
        remote_manifest_url(
            "https://raw.githubusercontent.com/Satont/twirchat/refs/heads/main/plugins/streamx/manifest.json"
        )
        .unwrap(),
        Some("https://raw.githubusercontent.com/Satont/twirchat/refs/heads/main/plugins/streamx/manifest.json".to_string())
    );
}

#[test]
fn semver_ordering_handles_releases_and_prereleases() {
    assert_eq!(compare_semver("0.2.1", "0.2.2"), Ordering::Less);
    assert_eq!(compare_semver("0.2.2", "0.2.2"), Ordering::Equal);
    assert_eq!(compare_semver("1.0.0-alpha.1", "1.0.0"), Ordering::Less);
    assert_eq!(
        compare_semver("1.0.0-alpha.2", "1.0.0-alpha.10"),
        Ordering::Less
    );
    assert_eq!(compare_semver("1.2.0", "1.1.9"), Ordering::Greater);
}

#[test]
fn local_plugin_install_copies_package_scans_profile_and_toggles_enabled() {
    let temp = TempDir::new().unwrap();
    let plugins_dir = temp.path().join("plugins");
    let src_dir = temp.path().join("src-echo");
    std::fs::create_dir_all(src_dir.join("node_modules/bad")).unwrap();
    std::fs::write(src_dir.join(".hidden"), "skip").unwrap();
    std::fs::write(src_dir.join("node_modules/bad/x.js"), "skip").unwrap();
    std::fs::write(
        src_dir.join("manifest.json"),
        r#"{"id":"local-echo","name":"Local Echo","version":"1.0.0","apiVersion":1,"entry":"index.ts"}"#,
    )
    .unwrap();
    std::fs::write(src_dir.join("index.ts"), "export default () => {}\n").unwrap();

    // Quoted manifest.json path works.
    let quoted = format!("\"{}\"", src_dir.join("manifest.json").display());
    let installed = install_local_plugin_package(&plugins_dir, &quoted, &HashSet::new())
        .expect("local install should succeed");
    assert_eq!(installed.id, "local-echo");
    assert!(!installed.enabled);
    assert_eq!(installed.status, "disabled");
    assert!(installed.package_dir.join("index.ts").is_file());
    assert!(!installed.package_dir.join(".hidden").exists());
    assert!(!installed.package_dir.join("node_modules").exists());

    // Duplicate install is rejected.
    let mut existing = HashSet::new();
    existing.insert("local-echo".to_string());
    assert!(install_local_plugin_package(&plugins_dir, &quoted, &existing).is_err());

    // Enable marker persists and is picked up by scan_installed_plugins.
    write_plugin_enabled_marker(&plugins_dir, "local-echo", true).unwrap();
    let scanned = scan_installed_plugins(&plugins_dir);
    assert_eq!(scanned.len(), 1);
    assert!(scanned[0].enabled);
    assert_eq!(scanned[0].id, "local-echo");

    // Removal cleans up the directory cleanly.
    remove_plugin_package(&plugins_dir, "local-echo").unwrap();
    assert!(scan_installed_plugins(&plugins_dir).is_empty());
}

#[tokio::test]
async fn remote_plugin_download_install_and_staged_update_with_mock_github() {
    const SHA_V1: &str = "1111111111111111111111111111111111111111";
    const SHA_V2: &str = "2222222222222222222222222222222222222222";
    let version_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let v_manifest = Arc::clone(&version_flag);
    let v_api = Arc::clone(&version_flag);

    let app = Router::new()
        .route(
            "/acme/chat/refs/heads/team/chat/plugin/manifest.json",
            get(move || {
                let is_v2 = v_manifest.load(std::sync::atomic::Ordering::Relaxed);
                async move {
                    if is_v2 {
                        r#"{"id":"remote-demo","name":"Remote Demo","version":"1.1.0","apiVersion":1,"entry":"index.ts","files":["helper.ts"]}"#
                    } else {
                        r#"{"id":"remote-demo","name":"Remote Demo","version":"1.0.0","apiVersion":1,"entry":"index.ts","files":["helper.ts"]}"#
                    }
                }
            }),
        )
        .route(
            "/repos/acme/chat/commits/{*ref_name}",
            get(move |axum::extract::Path(ref_name): axum::extract::Path<String>| {
                let is_v2 = v_api.load(std::sync::atomic::Ordering::Relaxed);
                async move {
                    if ref_name == "refs/heads/team/chat" {
                        (StatusCode::OK, if is_v2 { SHA_V2 } else { SHA_V1 }).into_response()
                    } else {
                        (StatusCode::NOT_FOUND, "not found").into_response()
                    }
                }
            }),
        )
        .route(
            &format!("/acme/chat/{SHA_V1}/plugin/manifest.json"),
            get(|| async {
                r#"{"id":"remote-demo","name":"Remote Demo","version":"1.0.0","apiVersion":1,"entry":"index.ts","files":["helper.ts"]}"#
            }),
        )
        .route(
            &format!("/acme/chat/{SHA_V1}/plugin/index.ts"),
            get(|| async { "import './helper.ts'\nexport default () => {}\n" }),
        )
        .route(
            &format!("/acme/chat/{SHA_V1}/plugin/helper.ts"),
            get(|| async { "export const v = 1\n" }),
        )
        .route(
            &format!("/acme/chat/{SHA_V2}/plugin/manifest.json"),
            get(|| async {
                r#"{"id":"remote-demo","name":"Remote Demo","version":"1.1.0","apiVersion":1,"entry":"index.ts","files":["helper.ts"]}"#
            }),
        )
        .route(
            &format!("/acme/chat/{SHA_V2}/plugin/index.ts"),
            get(|| async { "import './helper.ts'\nexport default () => {}\n" }),
        )
        .route(
            &format!("/acme/chat/{SHA_V2}/plugin/helper.ts"),
            get(|| async { "export const v = 2\n" }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    let origin = format!("http://{addr}");
    let manifest_url = format!("{origin}/acme/chat/refs/heads/team/chat/plugin/manifest.json");
    let client = build_plugin_http_client().unwrap();

    // Bypass the HTTPS check in read_remote_plugin_manifest by constructing RemotePluginManifest
    // directly for the loopback HTTP mock, while testing pinning + download + install + update.
    let v1_bytes = client
        .get(&manifest_url)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let v1_manifest: PluginManifest = serde_json::from_slice(&v1_bytes).unwrap();
    let checked_v1 = twirchat_cpui::integrations::RemotePluginManifest {
        source_url: manifest_url.clone(),
        manifest: v1_manifest,
        manifest_hash: {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(&v1_bytes);
            d.iter().map(|b| format!("{b:02x}")).collect()
        },
    };
    let dl_v1 = download_remote_plugin_with_endpoints(&client, &checked_v1, &origin, &origin)
        .await
        .expect("v1 download");
    assert!(dl_v1.files.contains_key("index.ts"));
    assert!(dl_v1.files.contains_key("helper.ts"));
    assert!(dl_v1.files.contains_key("manifest.json"));

    let temp = TempDir::new().unwrap();
    let plugins_dir = temp.path().join("plugins");
    // Store with an https source_url so remote.json validation succeeds as in production.
    let mut dl_v1_https = dl_v1;
    dl_v1_https.source_url =
        "https://raw.githubusercontent.com/acme/chat/refs/heads/team/chat/plugin/manifest.json"
            .to_string();
    let installed = install_remote_plugin_package(&plugins_dir, &dl_v1_https, &HashSet::new())
        .expect("install remote v1");
    assert_eq!(installed.version, "1.0.0");
    assert_eq!(
        installed.source_url.as_deref(),
        Some(dl_v1_https.source_url.as_str())
    );

    // Switch server to v2 and verify staged update commit + old release cleanup.
    version_flag.store(true, std::sync::atomic::Ordering::Relaxed);
    let v2_bytes = client
        .get(&manifest_url)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    let v2_manifest: PluginManifest = serde_json::from_slice(&v2_bytes).unwrap();
    let checked_v2 = twirchat_cpui::integrations::RemotePluginManifest {
        source_url: manifest_url,
        manifest: v2_manifest,
        manifest_hash: {
            use sha2::{Digest, Sha256};
            let d = Sha256::digest(&v2_bytes);
            d.iter().map(|b| format!("{b:02x}")).collect()
        },
    };
    let mut dl_v2 = download_remote_plugin_with_endpoints(&client, &checked_v2, &origin, &origin)
        .await
        .expect("v2 download");
    dl_v2.source_url = dl_v1_https.source_url.clone();

    let staged =
        stage_remote_plugin_update(&plugins_dir, "remote-demo", &dl_v1_https.source_url, &dl_v2)
            .expect("stage v2");
    let committed = staged.commit().expect("commit v2");
    assert_eq!(committed.version, "1.1.0");
    let scanned = scan_installed_plugins(&plugins_dir);
    assert_eq!(scanned.len(), 1);
    assert_eq!(scanned[0].version, "1.1.0");

    server.abort();
}

#[cfg(feature = "plugins-js")]
#[tokio::test]
async fn embedded_quickjs_executes_ts_command_plugin_and_streamx_transport_plugin() {
    let temp = TempDir::new().unwrap();
    let plugins_dir = temp.path().join("plugins");

    // 1. Test multi-file TypeScript command plugin (local-echo from docs/plugins.md + helper)
    let echo_src = temp.path().join("local-echo-src");
    std::fs::create_dir_all(&echo_src).unwrap();
    std::fs::write(
        echo_src.join("manifest.json"),
        r#"{"id":"local-echo","name":"Local Echo","version":"1.0.0","apiVersion":1,"entry":"index.ts"}"#,
    )
    .unwrap();
    std::fs::write(
        echo_src.join("format.ts"),
        r#"
export interface FormatArgs {
  args: string[]
}
export function formatReply(input: FormatArgs): string {
  return input.args.join(' ') || 'hello'
}
"#,
    )
    .unwrap();
    std::fs::write(
        echo_src.join("index.ts"),
        r#"
import { formatReply, type FormatArgs } from './format'

export default function activate(api: {
  registerCommand: (name: string, fn: (ctx: { args: string[]; channel: unknown }) => Promise<void>) => void
  addSystemMessage: (ch: unknown, text: string) => Promise<void>
}) {
  api.registerCommand('local-echo', async ({ channel, args }) => {
    if (!channel) throw new Error('missing channel')
    const payload: FormatArgs = { args }
    await api.addSystemMessage(channel, formatReply(payload))
  })
}
"#,
    )
    .unwrap();

    let installed_echo =
        install_local_plugin_package(&plugins_dir, echo_src.to_str().unwrap(), &HashSet::new())
            .expect("install local-echo");

    let (ev_tx, _ev_rx) = mpsc::unbounded_channel();
    let captured_sys = Arc::new(tokio::sync::Mutex::new(Vec::<String>::new()));
    let captured_clone = Arc::clone(&captured_sys);
    let host = PluginHost::new(
        ev_tx,
        Arc::new(move |_plugin_id, action| match action {
            PluginHostAction::AddSystemMessage { text, .. } => {
                if let Ok(mut guard) = captured_clone.try_lock() {
                    guard.push(text);
                }
                Ok(None)
            }
            PluginHostAction::GetChannels => Ok(Some(Vec::new())),
            PluginHostAction::SendMessage { .. } => Ok(None),
        }),
    );

    let echo_manifest = PluginManifest::load_from_dir(&installed_echo.package_dir).unwrap();
    let echo_reg = host
        .start_ts_plugin(
            &plugins_dir,
            &installed_echo.package_dir,
            echo_manifest,
            "1.28.0",
        )
        .await
        .expect("start local-echo via embedded QuickJS");
    assert_eq!(echo_reg.commands, vec!["local-echo"]);

    host.invoke_command(
        "local-echo",
        PluginCommandInput {
            text: "/local-echo hello cpui".to_string(),
            args: vec!["hello".to_string(), "cpui".to_string()],
            channel: Some(PluginChannel {
                platform: "twitch".to_string(),
                id: "forsen".to_string(),
                name: "forsen".to_string(),
                watched_channel_id: None,
            }),
        },
    )
    .await
    .expect("invoke /local-echo");
    assert_eq!(*captured_sys.lock().await, vec!["hello cpui".to_string()]);
    host.stop_plugin("local-echo")
        .await
        .expect("stop local-echo");

    // 2. Test the real repo plugins/streamx TypeScript transport plugin!
    let repo_streamx =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins/streamx/manifest.json");
    if repo_streamx.is_file() {
        let mut existing = HashSet::new();
        existing.insert("local-echo".to_string());
        let installed_sx =
            install_local_plugin_package(&plugins_dir, repo_streamx.to_str().unwrap(), &existing)
                .expect("install repo streamx");
        assert_eq!(installed_sx.id, "streamx");

        let sx_manifest = PluginManifest::load_from_dir(&installed_sx.package_dir).unwrap();
        let sx_reg = host
            .start_ts_plugin(
                &plugins_dir,
                &installed_sx.package_dir,
                sx_manifest,
                "1.28.0",
            )
            .await
            .expect("start streamx via embedded QuickJS");
        assert_eq!(sx_reg.transports.len(), 1);
        assert_eq!(sx_reg.transports[0].id, "chat");
        assert_eq!(sx_reg.transports[0].name, "StreamX");
        assert!(!sx_reg.transports[0].can_send);

        host.ping_plugin("streamx").await.expect("ping streamx");
        host.stop_plugin("streamx").await.expect("stop streamx");
    }
}

#[cfg(feature = "plugins-js")]
#[tokio::test]
#[ignore = "live network test against GitHub raw manifest URL"]
async fn live_streamx_remote_manifest_install_and_start() {
    twirchat_cpui::ensure_rustls_crypto_provider();
    let url = "https://raw.githubusercontent.com/Satont/twirchat/refs/heads/main/plugins/streamx/manifest.json";
    let client = build_plugin_http_client().unwrap();
    let checked = read_remote_plugin_manifest(&client, url)
        .await
        .expect("read live streamx manifest");
    assert_eq!(checked.manifest.id, "streamx");

    let download = download_remote_plugin(&client, &checked)
        .await
        .expect("download live streamx plugin");
    assert!(download.files.contains_key("manifest.json"));
    assert!(download.files.contains_key("index.ts"));

    let temp = TempDir::new().unwrap();
    let plugins_dir = temp.path().join("plugins");
    let installed = install_remote_plugin_package(&plugins_dir, &download, &HashSet::new())
        .expect("install live streamx");
    assert_eq!(installed.id, "streamx");
    assert_eq!(installed.source_url.as_deref(), Some(url));

    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
    let host = PluginHost::new(ev_tx, Arc::new(|_, _| Ok(None)));
    let manifest = PluginManifest::load_from_dir(&installed.package_dir).unwrap();
    let reg = host
        .start_ts_plugin(&plugins_dir, &installed.package_dir, manifest, "1.28.0")
        .await
        .expect("start live downloaded streamx");
    assert_eq!(reg.transports.len(), 1);
    assert_eq!(reg.transports[0].name, "StreamX");

    // Verify full live StreamX transport: GraphQL fetch + graphql-transport-ws WebSocket + history.
    let conn_id = host
        .connect_transport("streamx", "chat", "le-xot")
        .await
        .expect("connect streamx transport");
    let mut saw_connected = false;
    let mut message_count = 0usize;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while tokio::time::Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(remaining, ev_rx.recv()).await {
            Ok(Some(twirchat_cpui::integrations::PluginHostEvent::TransportStatus {
                status,
                ..
            })) => {
                eprintln!("streamx status: {status:?}");
                if status.status == "connected" {
                    saw_connected = true;
                }
            }
            Ok(Some(twirchat_cpui::integrations::PluginHostEvent::TransportMessage {
                message,
                ..
            })) => {
                message_count += 1;
                if message_count <= 3 {
                    eprintln!("streamx msg #{message_count}: {}", message.text);
                }
                if saw_connected && message_count >= 1 {
                    break;
                }
            }
            Ok(Some(other)) => {
                eprintln!("streamx event: {other:?}");
            }
            _ => break,
        }
    }
    assert!(
        saw_connected,
        "expected StreamX WebSocket to reach connected state"
    );
    eprintln!("streamx connected! received {message_count} messages");

    let _ = host.disconnect_transport("streamx", conn_id).await;
    host.stop_plugin("streamx").await.expect("stop streamx");
}
