use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc, oneshot};

pub const PLUGIN_API_VERSION: u32 = 1;
pub const MAX_PLUGINS: usize = 32;
pub const MAX_PLUGIN_COMMANDS: usize = 64;
pub const MAX_PLUGIN_TRANSPORTS: usize = 8;
pub const MAX_PLUGIN_CONNECTIONS: usize = 64;
pub const MAX_PLUGIN_EVENT_BATCH: usize = 32;
pub const PLUGIN_REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
pub const PLUGIN_STOP_GRACE: Duration = Duration::from_secs(3);

#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("invalid plugin manifest: {0}")]
    InvalidManifest(String),
    #[error("plugin limit exceeded (max {MAX_PLUGINS})")]
    TooManyPlugins,
    #[error("plugin `{0}` already running")]
    AlreadyRunning(String),
    #[error("plugin `{0}` not found")]
    NotFound(String),
    #[error("command `{0}` is already owned by another plugin")]
    DuplicateCommand(String),
    #[error("failed to spawn plugin process: {0}")]
    Spawn(String),
    #[error("plugin protocol error: {0}")]
    Protocol(String),
    #[error("plugin request timed out")]
    Timeout,
    #[error("plugin returned error: {0}")]
    Remote(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    pub entry: String,
    #[serde(default)]
    pub files: Vec<String>,
}

const RESERVED_IDS: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

impl PluginManifest {
    pub fn load_from_dir(dir: &Path) -> Result<Self, PluginError> {
        let path = dir.join("manifest.json");
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| PluginError::InvalidManifest(format!("cannot read manifest.json: {e}")))?;
        let manifest: Self = serde_json::from_str(&raw)
            .map_err(|e| PluginError::InvalidManifest(format!("invalid JSON: {e}")))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<(), PluginError> {
        if self.api_version != PLUGIN_API_VERSION {
            return Err(PluginError::InvalidManifest(format!(
                "unsupported apiVersion {} (expected {PLUGIN_API_VERSION})",
                self.api_version
            )));
        }
        if !is_valid_plugin_id(&self.id) {
            return Err(PluginError::InvalidManifest(format!(
                "invalid plugin id `{}`",
                self.id
            )));
        }
        if self.name.trim().is_empty() || self.name.len() > 256 {
            return Err(PluginError::InvalidManifest(
                "invalid plugin name".to_string(),
            ));
        }
        if self.version.trim().is_empty() || self.version.len() > 64 {
            return Err(PluginError::InvalidManifest(
                "invalid plugin version".to_string(),
            ));
        }
        validate_relative_path(&self.entry)?;
        for file in &self.files {
            validate_relative_path(file)?;
        }
        Ok(())
    }
}

pub fn is_valid_plugin_id(id: &str) -> bool {
    if id.is_empty() || id.len() > 48 || RESERVED_IDS.contains(&id) {
        return false;
    }
    let bytes = id.as_bytes();
    bytes[0].is_ascii_lowercase()
        && bytes
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn validate_relative_path(path: &str) -> Result<(), PluginError> {
    if path.trim().is_empty() {
        return Err(PluginError::InvalidManifest(
            "empty relative path".to_string(),
        ));
    }
    let p = Path::new(path);
    if p.is_absolute() {
        return Err(PluginError::InvalidManifest(format!(
            "entry/file path must be relative: {path}"
        )));
    }
    for comp in p.components() {
        if matches!(
            comp,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        ) {
            return Err(PluginError::InvalidManifest(format!(
                "path traversal disallowed: {path}"
            )));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginChannel {
    pub platform: String,
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watched_channel_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginTransportDescriptor {
    pub id: String,
    pub name: String,
    pub can_send: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginRegistration {
    #[serde(default)]
    pub commands: Vec<String>,
    #[serde(default)]
    pub events: Vec<String>,
    #[serde(default)]
    pub transports: Vec<PluginTransportDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginCommandInput {
    pub text: String,
    pub args: Vec<String>,
    pub channel: Option<PluginChannel>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginTransportStatus {
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginTransportMessage {
    pub id: String,
    pub author: Value,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emotes: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub historical: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum PluginHostAction {
    GetChannels,
    SendMessage {
        channel: PluginChannel,
        text: String,
    },
    AddSystemMessage {
        channel: PluginChannel,
        text: String,
    },
}

#[derive(Debug, Clone)]
pub enum PluginHostEvent {
    TransportMessage {
        plugin_id: String,
        connection_id: u64,
        message: PluginTransportMessage,
    },
    TransportStatus {
        plugin_id: String,
        connection_id: u64,
        status: PluginTransportStatus,
    },
    Fatal {
        plugin_id: String,
        error: String,
    },
    Exited {
        plugin_id: String,
    },
}

/// Callback invoked when a plugin calls `getChannels`, `sendMessage`, or `addSystemMessage`.
pub type HostActionHandler = Arc<
    dyn Fn(String, PluginHostAction) -> Result<Option<Vec<PluginChannel>>, String> + Send + Sync,
>;

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;
type ReadySlot = Arc<Mutex<Option<oneshot::Sender<Result<PluginRegistration, String>>>>>;

enum PluginBackend {
    Subprocess(Arc<Mutex<Option<Child>>>),
    EmbeddedJs(Arc<Mutex<Option<super::plugin_js::EmbeddedJsHandle>>>),
}

struct RunningPlugin {
    manifest: PluginManifest,
    registration: PluginRegistration,
    stdin_tx: mpsc::UnboundedSender<String>,
    pending: PendingMap,
    backend: PluginBackend,
}

/// Subprocess JSON-RPC 2.0 stdio plugin host matching `docs/plugins.md`.
pub struct PluginHost {
    plugins: Arc<Mutex<HashMap<String, RunningPlugin>>>,
    next_request_id: Arc<AtomicU64>,
    next_connection_id: Arc<AtomicU64>,
    event_tx: mpsc::UnboundedSender<PluginHostEvent>,
    host_handler: HostActionHandler,
}

impl PluginHost {
    pub fn new(
        event_tx: mpsc::UnboundedSender<PluginHostEvent>,
        host_handler: HostActionHandler,
    ) -> Self {
        Self {
            plugins: Arc::new(Mutex::new(HashMap::new())),
            next_request_id: Arc::new(AtomicU64::new(1)),
            next_connection_id: Arc::new(AtomicU64::new(1)),
            event_tx,
            host_handler,
        }
    }

    /// Spawns a plugin subprocess (`program` + `args`, e.g. `bun run <entry>` or any JSON-RPC 2.0
    /// executable) and waits up to `PLUGIN_REQUEST_TIMEOUT` for its initial registration (`ready`
    /// notification or JSON-RPC `plugin.ready` notification).
    pub async fn start_plugin(
        &self,
        manifest: PluginManifest,
        program: &str,
        args: &[String],
        working_dir: Option<&Path>,
    ) -> Result<PluginRegistration, PluginError> {
        manifest.validate()?;
        {
            let guard = self.plugins.lock().await;
            if guard.len() >= MAX_PLUGINS {
                return Err(PluginError::TooManyPlugins);
            }
            if guard.contains_key(&manifest.id) {
                return Err(PluginError::AlreadyRunning(manifest.id.clone()));
            }
        }

        let mut cmd = Command::new(program);
        #[cfg(target_os = "windows")]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = working_dir {
            cmd.current_dir(dir);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| PluginError::Spawn(format!("{program}: {e}")))?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| PluginError::Spawn("missing child stdin".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| PluginError::Spawn("missing child stdout".to_string()))?;
        let stderr = child.stderr.take();

        let stderr_buf = Arc::new(Mutex::new(String::new()));
        if let Some(stderr_pipe) = stderr {
            let stderr_bg = Arc::clone(&stderr_buf);
            tokio::spawn(async move {
                const MAX_STDERR_BYTES: usize = 4096;
                let mut lines = BufReader::new(stderr_pipe).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut guard = stderr_bg.lock().await;
                    if guard.len() >= MAX_STDERR_BYTES {
                        continue;
                    }
                    if !guard.is_empty() {
                        guard.push('\n');
                    }
                    let remaining = MAX_STDERR_BYTES.saturating_sub(guard.len());
                    if line.len() <= remaining {
                        guard.push_str(&line);
                    } else {
                        let mut end = remaining;
                        while end > 0 && !line.is_char_boundary(end) {
                            end -= 1;
                        }
                        guard.push_str(&line[..end]);
                    }
                }
            });
        }

        let (stdin_tx, mut stdin_rx) = mpsc::unbounded_channel::<String>();
        tokio::spawn(async move {
            while let Some(line) = stdin_rx.recv().await {
                if stdin.write_all(line.as_bytes()).await.is_err() {
                    break;
                }
                if stdin.write_all(b"\n").await.is_err() {
                    break;
                }
                let _ = stdin.flush().await;
            }
        });

        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let (ready_tx, ready_rx) = oneshot::channel::<Result<PluginRegistration, String>>();
        let ready_slot = Arc::new(Mutex::new(Some(ready_tx)));

        let plugin_id = manifest.id.clone();
        let pending_bg = Arc::clone(&pending);
        let stdin_tx_bg = stdin_tx.clone();
        let event_tx_bg = self.event_tx.clone();
        let host_handler_bg = Arc::clone(&self.host_handler);
        let child_arc = Arc::new(Mutex::new(Some(child)));
        let child_bg = Arc::clone(&child_arc);
        let plugins_bg = Arc::clone(&self.plugins);
        let stderr_for_exit = Arc::clone(&stderr_buf);

        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };

                // Support both JSON-RPC 2.0 (`jsonrpc: "2.0"`) and TwirChat native `kind` envelopes.
                if val.get("jsonrpc").and_then(Value::as_str) == Some("2.0") {
                    handle_jsonrpc_message(
                        &plugin_id,
                        &val,
                        &ready_slot,
                        &pending_bg,
                        &stdin_tx_bg,
                        &event_tx_bg,
                        &host_handler_bg,
                    )
                    .await;
                } else {
                    handle_native_envelope(
                        &plugin_id,
                        &val,
                        &ready_slot,
                        &pending_bg,
                        &stdin_tx_bg,
                        &event_tx_bg,
                        &host_handler_bg,
                    )
                    .await;
                }
            }

            if let Some(tx) = ready_slot.lock().await.take() {
                // Give stderr reader a brief tick to drain final lines from an immediate crash.
                tokio::time::sleep(Duration::from_millis(25)).await;
                let stderr_text = stderr_for_exit.lock().await.trim().to_string();
                let msg = if stderr_text.is_empty() {
                    "plugin exited before ready".to_string()
                } else {
                    format!("plugin exited before ready: {stderr_text}")
                };
                let _ = tx.send(Err(msg));
            }
            for (_, tx) in pending_bg.lock().await.drain() {
                let _ = tx.send(Err("plugin process exited".to_string()));
            }
            if let Some(mut c) = child_bg.lock().await.take() {
                let _ = c.wait().await;
            }
            plugins_bg.lock().await.remove(&plugin_id);
            let _ = event_tx_bg.send(PluginHostEvent::Exited { plugin_id });
        });

        let registration = match tokio::time::timeout(PLUGIN_REQUEST_TIMEOUT, ready_rx).await {
            Ok(Ok(Ok(reg))) => reg,
            Ok(Ok(Err(err))) => {
                kill_child(&child_arc).await;
                return Err(PluginError::Remote(err));
            }
            Ok(Err(_)) => {
                kill_child(&child_arc).await;
                return Err(PluginError::Protocol(
                    "plugin closed before ready".to_string(),
                ));
            }
            Err(_) => {
                kill_child(&child_arc).await;
                return Err(PluginError::Timeout);
            }
        };

        // Check command uniqueness across enabled plugins.
        {
            let guard = self.plugins.lock().await;
            for existing in guard.values() {
                for cmd_name in &registration.commands {
                    if existing
                        .registration
                        .commands
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(cmd_name))
                    {
                        kill_child(&child_arc).await;
                        return Err(PluginError::DuplicateCommand(cmd_name.clone()));
                    }
                }
            }
        }

        let mut guard = self.plugins.lock().await;
        guard.insert(
            manifest.id.clone(),
            RunningPlugin {
                manifest,
                registration: registration.clone(),
                stdin_tx,
                pending,
                backend: PluginBackend::Subprocess(child_arc),
            },
        );
        Ok(registration)
    }

    /// Starts a TwirChat v1 JavaScript/TypeScript plugin inside an isolated embedded QuickJS-NG
    /// runtime with Oxc TypeScript stripping (no external Bun/Node runtime required).
    pub async fn start_ts_plugin(
        &self,
        _plugins_dir: &Path,
        package_dir: &Path,
        manifest: PluginManifest,
        app_version: &str,
    ) -> Result<PluginRegistration, PluginError> {
        manifest.validate()?;
        {
            let guard = self.plugins.lock().await;
            if guard.len() >= MAX_PLUGINS {
                return Err(PluginError::TooManyPlugins);
            }
            if guard.contains_key(&manifest.id) {
                return Err(PluginError::AlreadyRunning(manifest.id.clone()));
            }
        }

        let (inbound_tx, inbound_rx) = mpsc::unbounded_channel::<String>();
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<String>();

        let handle = super::plugin_js::spawn_embedded_js_plugin(
            manifest.id.clone(),
            package_dir.to_path_buf(),
            manifest.entry.clone(),
            app_version.to_string(),
            inbound_rx,
            outbound_tx,
        )?;
        let handle_arc = Arc::new(Mutex::new(Some(handle)));

        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let (ready_tx, ready_rx) = oneshot::channel::<Result<PluginRegistration, String>>();
        let ready_slot = Arc::new(Mutex::new(Some(ready_tx)));

        let plugin_id = manifest.id.clone();
        let pending_bg = Arc::clone(&pending);
        let inbound_tx_bg = inbound_tx.clone();
        let event_tx_bg = self.event_tx.clone();
        let host_handler_bg = Arc::clone(&self.host_handler);
        let plugins_bg = Arc::clone(&self.plugins);

        tokio::spawn(async move {
            while let Some(line) = outbound_rx.recv().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                if val.get("jsonrpc").and_then(Value::as_str) == Some("2.0") {
                    handle_jsonrpc_message(
                        &plugin_id,
                        &val,
                        &ready_slot,
                        &pending_bg,
                        &inbound_tx_bg,
                        &event_tx_bg,
                        &host_handler_bg,
                    )
                    .await;
                } else {
                    handle_native_envelope(
                        &plugin_id,
                        &val,
                        &ready_slot,
                        &pending_bg,
                        &inbound_tx_bg,
                        &event_tx_bg,
                        &host_handler_bg,
                    )
                    .await;
                }
            }

            if let Some(tx) = ready_slot.lock().await.take() {
                let _ = tx.send(Err("plugin exited before ready".to_string()));
            }
            for (_, tx) in pending_bg.lock().await.drain() {
                let _ = tx.send(Err("plugin runtime exited".to_string()));
            }
            plugins_bg.lock().await.remove(&plugin_id);
            let _ = event_tx_bg.send(PluginHostEvent::Exited { plugin_id });
        });

        let registration = match tokio::time::timeout(PLUGIN_REQUEST_TIMEOUT, ready_rx).await {
            Ok(Ok(Ok(reg))) => reg,
            Ok(Ok(Err(err))) => {
                stop_embedded_handle(&handle_arc).await;
                return Err(PluginError::Remote(err));
            }
            Ok(Err(_)) => {
                stop_embedded_handle(&handle_arc).await;
                return Err(PluginError::Protocol(
                    "plugin closed before ready".to_string(),
                ));
            }
            Err(_) => {
                stop_embedded_handle(&handle_arc).await;
                return Err(PluginError::Timeout);
            }
        };

        // Check command uniqueness across enabled plugins.
        {
            let guard = self.plugins.lock().await;
            for existing in guard.values() {
                for cmd_name in &registration.commands {
                    if existing
                        .registration
                        .commands
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(cmd_name))
                    {
                        stop_embedded_handle(&handle_arc).await;
                        return Err(PluginError::DuplicateCommand(cmd_name.clone()));
                    }
                }
            }
        }

        let mut guard = self.plugins.lock().await;
        guard.insert(
            manifest.id.clone(),
            RunningPlugin {
                manifest,
                registration: registration.clone(),
                stdin_tx: inbound_tx,
                pending,
                backend: PluginBackend::EmbeddedJs(handle_arc),
            },
        );
        Ok(registration)
    }

    pub async fn list_running(&self) -> Vec<(PluginManifest, PluginRegistration)> {
        self.plugins
            .lock()
            .await
            .values()
            .map(|p| (p.manifest.clone(), p.registration.clone()))
            .collect()
    }

    /// Invokes a registered slash command on the owning plugin via JSON-RPC 2.0.
    pub async fn invoke_command(
        &self,
        command_name: &str,
        input: PluginCommandInput,
    ) -> Result<Value, PluginError> {
        let plugin_id = {
            let guard = self.plugins.lock().await;
            guard
                .values()
                .find(|p| {
                    p.registration
                        .commands
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(command_name))
                })
                .map(|p| p.manifest.id.clone())
        }
        .ok_or_else(|| PluginError::NotFound(command_name.to_string()))?;

        self.send_rpc_request(
            &plugin_id,
            "command",
            json!({ "name": command_name, "input": input }),
        )
        .await
    }

    /// Dispatches a chat event (`message`, `channelStatus`, `chatEvent`, `roomState`,
    /// `moderation`, `chatCleared`) to all subscribed plugins.
    pub async fn emit_event(&self, event_name: &str, payload: Value) {
        let targets: Vec<String> = {
            let guard = self.plugins.lock().await;
            guard
                .values()
                .filter(|p| p.registration.events.iter().any(|e| e == event_name))
                .map(|p| p.manifest.id.clone())
                .collect()
        };
        for plugin_id in targets {
            let _ = self
                .send_rpc_request(
                    &plugin_id,
                    "events",
                    json!({ "events": [{ "event": event_name, "payload": payload }] }),
                )
                .await;
        }
    }

    /// Connects a plugin-provided custom chat transport and returns its `connection_id`.
    pub async fn connect_transport(
        &self,
        plugin_id: &str,
        transport_id: &str,
        channel_id: &str,
    ) -> Result<u64, PluginError> {
        let conn_id = self.next_connection_id.fetch_add(1, Ordering::Relaxed);
        self.send_rpc_request(
            plugin_id,
            "connect",
            json!({
                "connectionId": conn_id,
                "transportId": transport_id,
                "channelId": channel_id,
            }),
        )
        .await?;
        Ok(conn_id)
    }

    pub async fn disconnect_transport(
        &self,
        plugin_id: &str,
        connection_id: u64,
    ) -> Result<(), PluginError> {
        self.send_rpc_request(
            plugin_id,
            "disconnect",
            json!({ "connectionId": connection_id }),
        )
        .await?;
        Ok(())
    }

    pub async fn send_transport_message(
        &self,
        plugin_id: &str,
        connection_id: u64,
        text: &str,
    ) -> Result<(), PluginError> {
        self.send_rpc_request(
            plugin_id,
            "send",
            json!({ "connectionId": connection_id, "text": text }),
        )
        .await?;
        Ok(())
    }

    pub async fn ping_plugin(&self, plugin_id: &str) -> Result<(), PluginError> {
        self.send_rpc_request(plugin_id, "ping", json!({})).await?;
        Ok(())
    }

    /// Gracefully stops a plugin process with `stop` notification + grace period, then kills it.
    pub async fn stop_plugin(&self, plugin_id: &str) -> Result<(), PluginError> {
        let running = self
            .plugins
            .lock()
            .await
            .remove(plugin_id)
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))?;

        let stop_msg = json!({
            "jsonrpc": "2.0",
            "method": "stop",
            "kind": "stop",
        });
        let _ = running.stdin_tx.send(stop_msg.to_string());
        drop(running.stdin_tx);

        match running.backend {
            PluginBackend::Subprocess(child_arc) => {
                let mut child_guard = child_arc.lock().await;
                if let Some(mut child) = child_guard.take()
                    && tokio::time::timeout(PLUGIN_STOP_GRACE, child.wait())
                        .await
                        .is_err()
                {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                }
            }
            PluginBackend::EmbeddedJs(handle_arc) => {
                let deadline = tokio::time::Instant::now() + PLUGIN_STOP_GRACE;
                loop {
                    let finished = handle_arc
                        .lock()
                        .await
                        .as_ref()
                        .is_none_or(super::plugin_js::EmbeddedJsHandle::is_finished);
                    if finished || tokio::time::Instant::now() >= deadline {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(15)).await;
                }
                stop_embedded_handle(&handle_arc).await;
            }
        }
        Ok(())
    }

    pub async fn stop_all(&self) {
        let ids: Vec<String> = self.plugins.lock().await.keys().cloned().collect();
        for id in ids {
            let _ = self.stop_plugin(&id).await;
        }
    }

    async fn send_rpc_request(
        &self,
        plugin_id: &str,
        method: &str,
        params: Value,
    ) -> Result<Value, PluginError> {
        let id = self.next_request_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();

        let (stdin_tx, pending) = {
            let guard = self.plugins.lock().await;
            let running = guard
                .get(plugin_id)
                .ok_or_else(|| PluginError::NotFound(plugin_id.to_string()))?;
            (running.stdin_tx.clone(), Arc::clone(&running.pending))
        };

        pending.lock().await.insert(id, tx);
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        if stdin_tx.send(msg.to_string()).is_err() {
            pending.lock().await.remove(&id);
            return Err(PluginError::Protocol("plugin stdin closed".to_string()));
        }

        match tokio::time::timeout(PLUGIN_REQUEST_TIMEOUT, rx).await {
            Ok(Ok(Ok(val))) => Ok(val),
            Ok(Ok(Err(err))) => Err(PluginError::Remote(err)),
            Ok(Err(_)) => Err(PluginError::Protocol("plugin disconnected".to_string())),
            Err(_) => {
                pending.lock().await.remove(&id);
                Err(PluginError::Timeout)
            }
        }
    }
}

async fn kill_child(child_arc: &Arc<Mutex<Option<Child>>>) {
    if let Some(mut child) = child_arc.lock().await.take() {
        let _ = child.kill().await;
        let _ = child.wait().await;
    }
}

async fn stop_embedded_handle(handle_arc: &Arc<Mutex<Option<super::plugin_js::EmbeddedJsHandle>>>) {
    if let Some(mut handle) = handle_arc.lock().await.take() {
        let _ = tokio::task::spawn_blocking(move || {
            handle.force_stop();
        })
        .await;
    }
}

async fn handle_jsonrpc_message(
    plugin_id: &str,
    val: &Value,
    ready_slot: &ReadySlot,
    pending: &PendingMap,
    stdin_tx: &mpsc::UnboundedSender<String>,
    event_tx: &mpsc::UnboundedSender<PluginHostEvent>,
    host_handler: &HostActionHandler,
) {
    // 1. Response to a host->plugin request (`id` without `method`)
    if let Some(id) = val.get("id").and_then(Value::as_u64)
        && val.get("method").is_none()
    {
        if let Some(tx) = pending.lock().await.remove(&id) {
            if let Some(err) = val.get("error") {
                let msg = err
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("plugin error")
                    .to_string();
                let _ = tx.send(Err(msg));
            } else {
                let res = val.get("result").cloned().unwrap_or(Value::Null);
                let _ = tx.send(Ok(res));
            }
        }
        return;
    }

    let method = val.get("method").and_then(Value::as_str).unwrap_or("");
    let params = val.get("params").unwrap_or(&Value::Null);
    let req_id = val.get("id").and_then(Value::as_u64);

    match method {
        "ready" | "plugin.ready" => {
            let parsed = serde_json::from_value::<PluginRegistration>(params.clone())
                .map_err(|e| format!("invalid registration: {e}"));
            if let Some(tx) = ready_slot.lock().await.take() {
                let _ = tx.send(parsed);
            }
        }
        "fatal" | "plugin.fatal" => {
            let err = params
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("fatal plugin error")
                .to_string();
            if let Some(tx) = ready_slot.lock().await.take() {
                let _ = tx.send(Err(err.clone()));
            }
            let _ = event_tx.send(PluginHostEvent::Fatal {
                plugin_id: plugin_id.to_string(),
                error: err,
            });
        }
        "getChannels" | "sendMessage" | "addSystemMessage" => {
            let action_res: Result<PluginHostAction, String> = match method {
                "getChannels" => Ok(PluginHostAction::GetChannels),
                "sendMessage" => serde_json::from_value::<PluginChannel>(
                    params.get("channel").cloned().unwrap_or(Value::Null),
                )
                .map_err(|e| e.to_string())
                .and_then(|channel| {
                    let text = params
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| "missing text".to_string())?
                        .to_string();
                    Ok(PluginHostAction::SendMessage { channel, text })
                }),
                "addSystemMessage" => serde_json::from_value::<PluginChannel>(
                    params.get("channel").cloned().unwrap_or(Value::Null),
                )
                .map_err(|e| e.to_string())
                .and_then(|channel| {
                    let text = params
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .ok_or_else(|| "missing text".to_string())?
                        .to_string();
                    Ok(PluginHostAction::AddSystemMessage { channel, text })
                }),
                _ => unreachable!(),
            };

            let reply_json =
                match action_res.and_then(|act| (host_handler)(plugin_id.to_string(), act)) {
                    Ok(channels) => json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "result": channels,
                    }),
                    Err(msg) => json!({
                        "jsonrpc": "2.0",
                        "id": req_id,
                        "error": { "code": -32000, "message": msg },
                    }),
                };
            if req_id.is_some() {
                let _ = stdin_tx.send(reply_json.to_string());
            }
        }
        "transportUpdates" => {
            if let Some(updates) = params.get("updates").and_then(Value::as_array) {
                emit_transport_updates(plugin_id, updates, event_tx);
            }
            if let Some(id) = req_id {
                let ack = json!({ "jsonrpc": "2.0", "id": id, "result": true });
                let _ = stdin_tx.send(ack.to_string());
            }
        }
        _ => {
            if let Some(id) = req_id {
                let err = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32601, "message": format!("unknown method: {method}") },
                });
                let _ = stdin_tx.send(err.to_string());
            }
        }
    }
}

async fn handle_native_envelope(
    plugin_id: &str,
    val: &Value,
    ready_slot: &ReadySlot,
    pending: &PendingMap,
    stdin_tx: &mpsc::UnboundedSender<String>,
    event_tx: &mpsc::UnboundedSender<PluginHostEvent>,
    host_handler: &HostActionHandler,
) {
    let kind = val.get("kind").and_then(Value::as_str).unwrap_or("");
    match kind {
        "ready" => {
            let reg = val.get("registration").cloned().unwrap_or(Value::Null);
            let parsed = serde_json::from_value::<PluginRegistration>(reg)
                .map_err(|e| format!("invalid registration: {e}"));
            if let Some(tx) = ready_slot.lock().await.take() {
                let _ = tx.send(parsed);
            }
        }
        "fatal" => {
            let err = val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("fatal plugin error")
                .to_string();
            if let Some(tx) = ready_slot.lock().await.take() {
                let _ = tx.send(Err(err.clone()));
            }
            let _ = event_tx.send(PluginHostEvent::Fatal {
                plugin_id: plugin_id.to_string(),
                error: err,
            });
        }
        "result" => {
            if let Some(id) = val.get("id").and_then(Value::as_u64)
                && let Some(tx) = pending.lock().await.remove(&id)
            {
                let reply = val.get("reply").unwrap_or(&Value::Null);
                if reply.get("ok").and_then(Value::as_bool) == Some(true) {
                    let _ = tx.send(Ok(Value::Null));
                } else {
                    let err = reply
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("plugin command failed")
                        .to_string();
                    let _ = tx.send(Err(err));
                }
            }
        }
        "hostRequest" => {
            let Some(id) = val.get("id").and_then(Value::as_u64) else {
                return;
            };
            let action = serde_json::from_value::<PluginHostAction>(
                val.get("value").cloned().unwrap_or(Value::Null),
            );
            let reply = match action {
                Ok(act) => match (host_handler)(plugin_id.to_string(), act) {
                    Ok(channels) => json!({
                        "kind": "hostResult",
                        "id": id,
                        "reply": { "ok": true, "value": channels },
                    }),
                    Err(e) => json!({
                        "kind": "hostResult",
                        "id": id,
                        "reply": { "ok": false, "error": e },
                    }),
                },
                Err(e) => json!({
                    "kind": "hostResult",
                    "id": id,
                    "reply": { "ok": false, "error": e.to_string() },
                }),
            };
            let _ = stdin_tx.send(reply.to_string());
        }
        "transportUpdates" => {
            if let Some(updates) = val.get("updates").and_then(Value::as_array) {
                emit_transport_updates(plugin_id, updates, event_tx);
            }
            if let Some(id) = val.get("id").and_then(Value::as_u64) {
                let ack = json!({ "kind": "transportAck", "id": id });
                let _ = stdin_tx.send(ack.to_string());
            }
        }
        _ => {}
    }
}

fn emit_transport_updates(
    plugin_id: &str,
    updates: &[Value],
    event_tx: &mpsc::UnboundedSender<PluginHostEvent>,
) {
    for upd in updates.iter().take(MAX_PLUGIN_EVENT_BATCH) {
        let Some(conn_id) = upd.get("connectionId").and_then(Value::as_u64) else {
            continue;
        };
        match upd.get("kind").and_then(Value::as_str) {
            Some("message") => {
                if let Some(msg_val) = upd.get("message")
                    && let Ok(message) =
                        serde_json::from_value::<PluginTransportMessage>(msg_val.clone())
                {
                    let _ = event_tx.send(PluginHostEvent::TransportMessage {
                        plugin_id: plugin_id.to_string(),
                        connection_id: conn_id,
                        message,
                    });
                }
            }
            Some("status") => {
                if let Some(st_val) = upd.get("status")
                    && let Ok(status) =
                        serde_json::from_value::<PluginTransportStatus>(st_val.clone())
                {
                    let _ = event_tx.send(PluginHostEvent::TransportStatus {
                        plugin_id: plugin_id.to_string(),
                        connection_id: conn_id,
                        status,
                    });
                }
            }
            _ => {}
        }
    }
}

/// Discovers valid plugin manifests installed inside `plugins_dir`.
pub fn discover_installed_plugins(plugins_dir: &Path) -> Vec<(PathBuf, PluginManifest)> {
    let Ok(entries) = std::fs::read_dir(plugins_dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if let Ok(manifest) = PluginManifest::load_from_dir(&path) {
            found.push((path, manifest));
        }
    }
    found.sort_by(|a, b| a.1.id.cmp(&b.1.id));
    found
}
