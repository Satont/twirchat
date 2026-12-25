use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use oxc_allocator::Allocator;
use oxc_codegen::Codegen;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{TransformOptions, Transformer};
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::{CatchResultExt, Context, Ctx, Error as JsError, Function, Module, Runtime};
use serde_json::json;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tracing::{debug, warn};
use url::Url;
use uuid::Uuid;

use super::plugin_packages::is_path_inside;
use super::plugins::PluginError;

const EMBEDDED_BOOTSTRAP_JS: &str = include_str!("plugin_bootstrap.js");

const PLUGIN_MEMORY_LIMIT_BYTES: usize = 64 * 1024 * 1024;
const PLUGIN_STACK_LIMIT_BYTES: usize = 2 * 1024 * 1024;
const PLUGIN_FETCH_MAX_BYTES: usize = 8 * 1024 * 1024;
const PLUGIN_FETCH_TIMEOUT: Duration = Duration::from_secs(30);

const VIRTUAL_TIMERS_PROMISES_SPEC: &str = "node:timers/promises";
const VIRTUAL_TIMERS_PROMISES_JS: &str = r#"
export function setTimeout(delay = 0, value = undefined, options = undefined) {
  const signal = options && typeof options === 'object' ? options.signal : undefined
  if (signal && signal.aborted) {
    return Promise.reject(signal.reason || new Error('The operation was aborted.'))
  }
  return new Promise((resolve, reject) => {
    let onAbort = null
    const timer = globalThis.setTimeout(() => {
      if (signal && onAbort) signal.removeEventListener('abort', onAbort)
      resolve(value)
    }, delay)
    if (signal && typeof signal.addEventListener === 'function') {
      onAbort = () => {
        globalThis.clearTimeout(timer)
        reject(signal.reason || new Error('The operation was aborted.'))
      }
      signal.addEventListener('abort', onAbort, { once: true })
    }
  })
}
export default { setTimeout }
"#;

/// Strips TypeScript syntax into clean ESNext JavaScript using Oxc.
pub fn transpile_ts_module(path: &Path, source: &str) -> Result<String, String> {
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(path).unwrap_or_else(|_| SourceType::ts());
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if let Some(first_err) = parsed.diagnostics.first() {
        return Err(format!(
            "syntax error in {}: {}",
            path.display(),
            first_err.message
        ));
    }
    let mut program = parsed.program;
    let semantic = SemanticBuilder::new().build(&program);
    let scoping = semantic.semantic.into_scoping();
    let options = TransformOptions::default();
    let transformed =
        Transformer::new(&allocator, path, &options).build_with_scoping(scoping, &mut program);
    if let Some(first_err) = transformed.diagnostics.first() {
        return Err(format!(
            "TypeScript transform error in {}: {}",
            path.display(),
            first_err.message
        ));
    }
    Ok(Codegen::new().build(&program).code)
}

struct PluginModuleResolver {
    package_root: PathBuf,
}

impl Resolver for PluginModuleResolver {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<String> {
        if name == "node:timers/promises" || name == "timers/promises" {
            return Ok(VIRTUAL_TIMERS_PROMISES_SPEC.to_string());
        }
        if !name.starts_with("./") && !name.starts_with("../") {
            return Err(JsError::new_resolving_message(
                base,
                name,
                "only relative local imports and node:timers/promises are supported in plugins",
            ));
        }
        let base_dir = if base.is_empty() || base == "<entry>" {
            self.package_root.clone()
        } else {
            Path::new(base)
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| self.package_root.clone())
        };
        let raw_candidate = base_dir.join(name);
        let candidates = [
            raw_candidate.clone(),
            raw_candidate.with_extension("ts"),
            raw_candidate.with_extension("mts"),
            raw_candidate.with_extension("js"),
            raw_candidate.with_extension("mjs"),
            raw_candidate.join("index.ts"),
            raw_candidate.join("index.js"),
        ];
        for cand in candidates {
            if cand.is_file()
                && let Ok(canon) = std::fs::canonicalize(&cand)
                && is_path_inside(&self.package_root, &canon)
            {
                return Ok(canon.to_string_lossy().into_owned());
            }
        }
        Err(JsError::new_resolving_message(
            base,
            name,
            "module not found inside plugin package",
        ))
    }
}

struct PluginModuleLoader {
    package_root: PathBuf,
}

impl Loader for PluginModuleLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> rquickjs::Result<Module<'js, rquickjs::module::Declared>> {
        if name == VIRTUAL_TIMERS_PROMISES_SPEC {
            return Module::declare(ctx.clone(), name, VIRTUAL_TIMERS_PROMISES_JS);
        }
        let path = Path::new(name);
        let canon = std::fs::canonicalize(path)
            .map_err(|e| JsError::new_loading_message(name, format!("cannot read module: {e}")))?;
        if !is_path_inside(&self.package_root, &canon) {
            return Err(JsError::new_loading_message(
                name,
                "module escapes plugin package directory",
            ));
        }
        let source = std::fs::read_to_string(&canon)
            .map_err(|e| JsError::new_loading_message(name, format!("cannot read module: {e}")))?;
        let js_source = match canon.extension().and_then(|e| e.to_str()) {
            Some("ts" | "mts" | "cts" | "tsx") => transpile_ts_module(&canon, &source)
                .map_err(|msg| JsError::new_loading_message(name, msg))?,
            _ => source,
        };
        Module::declare(ctx.clone(), name, js_source)
    }
}

enum WsCommand {
    Text(String),
    Close(u16, String),
}

struct FetchResponseData {
    status: u16,
    status_text: String,
    url: String,
    headers_json: String,
    body_text: String,
}

enum JsEvent {
    InboundRpc(String),
    TimerFired {
        id: u64,
    },
    FetchComplete {
        id: u64,
        result: Result<FetchResponseData, String>,
    },
    WsOpen {
        id: u64,
        protocol: String,
    },
    WsMessage {
        id: u64,
        data: String,
    },
    WsError {
        id: u64,
        error: String,
    },
    WsClose {
        id: u64,
        code: u16,
        reason: String,
    },
    ExitRequested,
}

/// Handle to an embedded QuickJS plugin thread so `PluginHost` can interrupt/join it on stop.
pub struct EmbeddedJsHandle {
    stop_flag: Arc<AtomicBool>,
    exit_tx: mpsc::UnboundedSender<JsEvent>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl EmbeddedJsHandle {
    pub fn force_stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        let _ = self.exit_tx.send(JsEvent::ExitRequested);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }

    pub fn is_finished(&self) -> bool {
        self.thread
            .as_ref()
            .is_none_or(std::thread::JoinHandle::is_finished)
    }
}

/// Spawns an isolated embedded QuickJS-NG + Oxc TypeScript plugin runtime on a dedicated OS
/// thread. Communicates with `PluginHost` via the same NDJSON JSON-RPC 2.0 channels (`inbound_rx`
/// / `outbound_tx`).
pub fn spawn_embedded_js_plugin(
    plugin_id: String,
    package_dir: PathBuf,
    entry_rel: String,
    app_version: String,
    mut inbound_rx: mpsc::UnboundedReceiver<String>,
    outbound_tx: mpsc::UnboundedSender<String>,
) -> Result<EmbeddedJsHandle, PluginError> {
    let canonical_root = std::fs::canonicalize(&package_dir).map_err(|e| {
        PluginError::Spawn(format!(
            "cannot access plugin directory {}: {e}",
            package_dir.display()
        ))
    })?;
    let entry_path = std::fs::canonicalize(canonical_root.join(&entry_rel)).map_err(|e| {
        PluginError::Spawn(format!("cannot access plugin entry `{entry_rel}`: {e}"))
    })?;
    if !is_path_inside(&canonical_root, &entry_path) {
        return Err(PluginError::InvalidManifest(
            "plugin entry escapes package directory".to_string(),
        ));
    }

    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_flag_thread = Arc::clone(&stop_flag);
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<JsEvent>();
    let ev_tx_handle = ev_tx.clone();
    let thread_name = format!("twirchat-plugin-{plugin_id}");

    let thread = std::thread::Builder::new()
        .name(thread_name)
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                let _ = outbound_tx.send(
                    json!({
                        "jsonrpc": "2.0",
                        "method": "fatal",
                        "params": { "error": "failed to initialize plugin async runtime" }
                    })
                    .to_string(),
                );
                return;
            };

            let ev_tx_in = ev_tx.clone();
            rt.spawn(async move {
                while let Some(line) = inbound_rx.recv().await {
                    if ev_tx_in.send(JsEvent::InboundRpc(line)).is_err() {
                        break;
                    }
                }
                let _ = ev_tx_in.send(JsEvent::ExitRequested);
            });

            run_quickjs_loop(
                &rt,
                plugin_id,
                canonical_root,
                entry_path,
                app_version,
                stop_flag_thread,
                ev_tx,
                &mut ev_rx,
                outbound_tx,
            );
        })
        .map_err(|e| PluginError::Spawn(format!("failed spawning plugin thread: {e}")))?;

    Ok(EmbeddedJsHandle {
        stop_flag,
        exit_tx: ev_tx_handle,
        thread: Some(thread),
    })
}

fn format_js_error(ctx: &Ctx<'_>, err: rquickjs::CaughtError<'_>) -> String {
    match err {
        rquickjs::CaughtError::Exception(exc) => {
            let msg = exc.message().unwrap_or_else(|| format!("{exc:?}"));
            if let Some(stack) = exc.stack()
                && !stack.trim().is_empty()
            {
                let first_line = stack.lines().next().unwrap_or("");
                if !first_line.is_empty() && !msg.contains(first_line) {
                    return format!("{msg} ({first_line})");
                }
            }
            msg
        }
        rquickjs::CaughtError::Value(v) => v
            .as_string()
            .and_then(|s| s.to_string().ok())
            .unwrap_or_else(|| format!("{v:?}")),
        rquickjs::CaughtError::Error(e) => {
            let _ = ctx;
            e.to_string()
        }
    }
}

fn emit_fatal(outbound_tx: &mpsc::UnboundedSender<String>, err: impl Into<String>) {
    let _ = outbound_tx.send(
        json!({
            "jsonrpc": "2.0",
            "method": "fatal",
            "params": { "error": err.into() }
        })
        .to_string(),
    );
}

fn drain_jobs(ctx: &Ctx<'_>, stop_flag: &AtomicBool) -> Result<(), String> {
    if stop_flag.load(Ordering::Relaxed) {
        return Ok(());
    }
    ctx.drain_jobs()
        .map_err(|err| format!("unhandled JS job error: {err}"))
}

#[allow(clippy::too_many_arguments)]
fn run_quickjs_loop(
    tokio_rt: &tokio::runtime::Runtime,
    plugin_id: String,
    package_root: PathBuf,
    entry_path: PathBuf,
    app_version: String,
    stop_flag: Arc<AtomicBool>,
    ev_tx: mpsc::UnboundedSender<JsEvent>,
    ev_rx: &mut mpsc::UnboundedReceiver<JsEvent>,
    outbound_tx: mpsc::UnboundedSender<String>,
) {
    let Ok(js_rt) = Runtime::new() else {
        emit_fatal(&outbound_tx, "failed to create QuickJS runtime");
        return;
    };
    js_rt.set_memory_limit(PLUGIN_MEMORY_LIMIT_BYTES);
    js_rt.set_max_stack_size(PLUGIN_STACK_LIMIT_BYTES);
    let stop_for_interrupt = Arc::clone(&stop_flag);
    js_rt.set_interrupt_handler(Some(Box::new(move || {
        stop_for_interrupt.load(Ordering::Relaxed)
    })));
    js_rt.set_loader(
        PluginModuleResolver {
            package_root: package_root.clone(),
        },
        PluginModuleLoader {
            package_root: package_root.clone(),
        },
    );

    let Ok(js_ctx) = Context::full(&js_rt) else {
        emit_fatal(&outbound_tx, "failed to create QuickJS context");
        return;
    };

    let http_client = match reqwest::Client::builder()
        .timeout(PLUGIN_FETCH_TIMEOUT)
        .user_agent(format!("TwirChat/{app_version}"))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            emit_fatal(
                &outbound_tx,
                format!("failed to build plugin HTTP client: {e}"),
            );
            return;
        }
    };

    let timers: Rc<RefCell<HashMap<u64, oneshot::Sender<()>>>> =
        Rc::new(RefCell::new(HashMap::new()));
    let fetches: Rc<RefCell<HashMap<u64, oneshot::Sender<()>>>> =
        Rc::new(RefCell::new(HashMap::new()));
    let sockets: Rc<RefCell<HashMap<u64, mpsc::UnboundedSender<WsCommand>>>> =
        Rc::new(RefCell::new(HashMap::new()));
    let handle = tokio_rt.handle().clone();

    let init_res: Result<(), String> = js_ctx.with(|ctx| {
        let globals = ctx.globals();

        // __twirchat_send(jsonLine)
        let out_tx = outbound_tx.clone();
        globals
            .set(
                "__twirchat_send",
                Function::new(ctx.clone(), move |line: String| {
                    let _ = out_tx.send(line);
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // __twirchat_exit(code)
        let ev_exit = ev_tx.clone();
        let stop_exit = Arc::clone(&stop_flag);
        globals
            .set(
                "__twirchat_exit",
                Function::new(ctx.clone(), move |_code: i32| {
                    stop_exit.store(true, Ordering::Relaxed);
                    let _ = ev_exit.send(JsEvent::ExitRequested);
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // __twirchat_log(level, msg)
        let pid_log = plugin_id.clone();
        globals
            .set(
                "__twirchat_log",
                Function::new(ctx.clone(), move |level: String, msg: String| match level.as_str() {
                    "warn" | "error" => warn!(plugin = %pid_log, level = %level, "{msg}"),
                    _ => debug!(plugin = %pid_log, level = %level, "{msg}"),
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // __twirchat_uuid()
        globals
            .set(
                "__twirchat_uuid",
                Function::new(ctx.clone(), || Uuid::new_v4().to_string())
                    .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // __twirchat_url_parse(input, base)
        globals
            .set(
                "__twirchat_url_parse",
                Function::new(ctx.clone(), |input: String, base: Option<String>| {
                    let parsed = match base {
                        Some(b) => Url::parse(&b).and_then(|base_url| base_url.join(&input)),
                        None => Url::parse(&input),
                    };
                    match parsed {
                        Ok(u) => {
                            let protocol = format!("{}:", u.scheme());
                            let hostname = u.host_str().unwrap_or("").to_string();
                            let port = u.port().map(|p| p.to_string()).unwrap_or_default();
                            let host = if port.is_empty() {
                                hostname.clone()
                            } else {
                                format!("{hostname}:{port}")
                            };
                            let origin = u.origin().ascii_serialization();
                            let search = u.query().map(|q| format!("?{q}")).unwrap_or_default();
                            let hash = u.fragment().map(|f| format!("#{f}")).unwrap_or_default();
                            json!({
                                "ok": true,
                                "href": u.as_str(),
                                "origin": origin,
                                "protocol": protocol,
                                "username": u.username(),
                                "password": u.password().unwrap_or(""),
                                "host": host,
                                "hostname": hostname,
                                "port": port,
                                "pathname": u.path(),
                                "search": search,
                                "hash": hash,
                            })
                            .to_string()
                        }
                        Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
                    }
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // __twirchat_timer_set(id, delayMs) & __twirchat_timer_clear(id)
        let timers_set = Rc::clone(&timers);
        let handle_timer = handle.clone();
        let ev_timer = ev_tx.clone();
        globals
            .set(
                "__twirchat_timer_set",
                Function::new(ctx.clone(), move |id: f64, delay_ms: f64| {
                    let id = id as u64;
                    let ms = delay_ms.max(0.0) as u64;
                    let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
                    timers_set.borrow_mut().insert(id, cancel_tx);
                    let tx = ev_timer.clone();
                    handle_timer.spawn(async move {
                        tokio::select! {
                            () = tokio::time::sleep(Duration::from_millis(ms)) => {
                                let _ = tx.send(JsEvent::TimerFired { id });
                            }
                            _ = cancel_rx => {}
                        }
                    });
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let timers_clear = Rc::clone(&timers);
        globals
            .set(
                "__twirchat_timer_clear",
                Function::new(ctx.clone(), move |id: f64| {
                    if let Some(cancel) = timers_clear.borrow_mut().remove(&(id as u64)) {
                        let _ = cancel.send(());
                    }
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // __twirchat_fetch_start(id, url, method, headersJson, body) & __twirchat_fetch_abort(id)
        let fetches_start = Rc::clone(&fetches);
        let handle_fetch = handle.clone();
        let ev_fetch = ev_tx.clone();
        let client_fetch = http_client.clone();
        globals
            .set(
                "__twirchat_fetch_start",
                Function::new(
                    ctx.clone(),
                    move |id: f64,
                          url: String,
                          method: String,
                          headers_json: String,
                          body: Option<String>| {
                        let id = id as u64;
                        let (cancel_tx, cancel_rx) = oneshot::channel::<()>();
                        fetches_start.borrow_mut().insert(id, cancel_tx);
                        let client = client_fetch.clone();
                        let tx = ev_fetch.clone();
                        handle_fetch.spawn(async move {
                            let fut = async move {
                                let method = reqwest::Method::from_bytes(method.as_bytes())
                                    .map_err(|e| format!("invalid HTTP method: {e}"))?;
                                let mut req = client.request(method, &url);
                                if let Ok(hdr_map) =
                                    serde_json::from_str::<HashMap<String, String>>(&headers_json)
                                {
                                    for (k, v) in hdr_map {
                                        req = req.header(k, v);
                                    }
                                }
                                if let Some(b) = body {
                                    req = req.body(b);
                                }
                                let mut resp = req.send().await.map_err(|e| e.to_string())?;
                                let status = resp.status().as_u16();
                                let status_text = resp
                                    .status()
                                    .canonical_reason()
                                    .unwrap_or("")
                                    .to_string();
                                let final_url = resp.url().to_string();
                                let mut hdr_out = HashMap::new();
                                for (k, v) in resp.headers() {
                                    if let Ok(val) = v.to_str() {
                                        hdr_out.insert(k.as_str().to_string(), val.to_string());
                                    }
                                }
                                let headers_json =
                                    serde_json::to_string(&hdr_out).unwrap_or_else(|_| "{}".into());
                                let mut bytes = Vec::new();
                                while let Some(chunk) =
                                    resp.chunk().await.map_err(|e| e.to_string())?
                                {
                                    if bytes.len().saturating_add(chunk.len())
                                        > PLUGIN_FETCH_MAX_BYTES
                                    {
                                        return Err(
                                            "plugin fetch response exceeded 8 MiB limit".to_string()
                                        );
                                    }
                                    bytes.extend_from_slice(&chunk);
                                }
                                let body_text = String::from_utf8_lossy(&bytes).into_owned();
                                Ok(FetchResponseData {
                                    status,
                                    status_text,
                                    url: final_url,
                                    headers_json,
                                    body_text,
                                })
                            };
                            tokio::select! {
                                result = fut => {
                                    let _ = tx.send(JsEvent::FetchComplete { id, result });
                                }
                                _ = cancel_rx => {}
                            }
                        });
                    },
                )
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let fetches_abort = Rc::clone(&fetches);
        globals
            .set(
                "__twirchat_fetch_abort",
                Function::new(ctx.clone(), move |id: f64| {
                    if let Some(cancel) = fetches_abort.borrow_mut().remove(&(id as u64)) {
                        let _ = cancel.send(());
                    }
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // __twirchat_ws_connect / send / close
        let sockets_connect = Rc::clone(&sockets);
        let handle_ws = handle.clone();
        let ev_ws = ev_tx.clone();
        globals
            .set(
                "__twirchat_ws_connect",
                Function::new(
                    ctx.clone(),
                    move |id: f64, url: String, protocols_json: String| {
                        let id = id as u64;
                        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<WsCommand>();
                        sockets_connect.borrow_mut().insert(id, cmd_tx);
                        let tx = ev_ws.clone();
                        handle_ws.spawn(async move {
                            let mut request = match url.into_client_request() {
                                Ok(r) => r,
                                Err(e) => {
                                    let _ = tx.send(JsEvent::WsError {
                                        id,
                                        error: e.to_string(),
                                    });
                                    let _ = tx.send(JsEvent::WsClose {
                                        id,
                                        code: 1006,
                                        reason: e.to_string(),
                                    });
                                    return;
                                }
                            };
                            if let Ok(protocols) =
                                serde_json::from_str::<Vec<String>>(&protocols_json)
                                && !protocols.is_empty()
                                && let Ok(val) = HeaderValue::from_str(&protocols.join(", "))
                            {
                                request
                                    .headers_mut()
                                    .insert("Sec-WebSocket-Protocol", val);
                            }
                            let (ws_stream, response) =
                                match tokio_tungstenite::connect_async(request).await {
                                    Ok(pair) => pair,
                                    Err(e) => {
                                        let _ = tx.send(JsEvent::WsError {
                                            id,
                                            error: e.to_string(),
                                        });
                                        let _ = tx.send(JsEvent::WsClose {
                                            id,
                                            code: 1006,
                                            reason: e.to_string(),
                                        });
                                        return;
                                    }
                                };
                            let negotiated_protocol = response
                                .headers()
                                .get("sec-websocket-protocol")
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or("")
                                .to_string();
                            let _ = tx.send(JsEvent::WsOpen {
                                id,
                                protocol: negotiated_protocol,
                            });

                            let (mut write, mut read) = ws_stream.split();
                            let mut close_code = 1000u16;
                            let mut close_reason = String::new();
                            loop {
                                tokio::select! {
                                    Some(cmd) = cmd_rx.recv() => {
                                        match cmd {
                                            WsCommand::Text(text) => {
                                                if write.send(WsMessage::Text(text.into())).await.is_err() {
                                                    break;
                                                }
                                            }
                                            WsCommand::Close(code, reason) => {
                                                close_code = code;
                                                close_reason = reason.clone();
                                                let frame = tokio_tungstenite::tungstenite::protocol::CloseFrame {
                                                    code: tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode::from(code),
                                                    reason: reason.into(),
                                                };
                                                let _ = write.send(WsMessage::Close(Some(frame))).await;
                                                break;
                                            }
                                        }
                                    }
                                    next_msg = read.next() => {
                                        match next_msg {
                                            Some(Ok(WsMessage::Text(text))) => {
                                                let _ = tx.send(JsEvent::WsMessage {
                                                    id,
                                                    data: text.to_string(),
                                                });
                                            }
                                            Some(Ok(WsMessage::Ping(payload))) => {
                                                let _ = write.send(WsMessage::Pong(payload)).await;
                                            }
                                            Some(Ok(WsMessage::Close(frame))) => {
                                                if let Some(f) = frame {
                                                    close_code = u16::from(f.code);
                                                    close_reason = f.reason.to_string();
                                                }
                                                break;
                                            }
                                            Some(Ok(_)) => {}
                                            Some(Err(e)) => {
                                                let _ = tx.send(JsEvent::WsError {
                                                    id,
                                                    error: e.to_string(),
                                                });
                                                close_code = 1006;
                                                close_reason = e.to_string();
                                                break;
                                            }
                                            None => break,
                                        }
                                    }
                                }
                            }
                            let _ = tx.send(JsEvent::WsClose {
                                id,
                                code: close_code,
                                reason: close_reason,
                            });
                        });
                    },
                )
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let sockets_send = Rc::clone(&sockets);
        globals
            .set(
                "__twirchat_ws_send",
                Function::new(ctx.clone(), move |id: f64, data: String| {
                    if let Some(tx) = sockets_send.borrow().get(&(id as u64)) {
                        let _ = tx.send(WsCommand::Text(data));
                    }
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        let sockets_close = Rc::clone(&sockets);
        globals
            .set(
                "__twirchat_ws_close",
                Function::new(ctx.clone(), move |id: f64, code: f64, reason: String| {
                    if let Some(tx) = sockets_close.borrow_mut().remove(&(id as u64)) {
                        let _ = tx.send(WsCommand::Close(code as u16, reason));
                    }
                })
                .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;

        // Evaluate bootstrap script
        ctx.eval::<(), _>(EMBEDDED_BOOTSTRAP_JS)
            .catch(&ctx)
            .map_err(|e| format!("plugin bootstrap error: {}", format_js_error(&ctx, e)))?;

        // Load, transpile, and evaluate the plugin entry ES module
        let entry_name = entry_path.to_string_lossy().into_owned();
        let entry_src = std::fs::read_to_string(&entry_path)
            .map_err(|e| format!("cannot read plugin entry: {e}"))?;
        let entry_js = match entry_path.extension().and_then(|e| e.to_str()) {
            Some("ts" | "mts" | "cts" | "tsx") => transpile_ts_module(&entry_path, &entry_src)?,
            _ => entry_src,
        };
        let declared = Module::declare(ctx.clone(), entry_name, entry_js)
            .catch(&ctx)
            .map_err(|e| format!("plugin module load failed: {}", format_js_error(&ctx, e)))?;
        let (module, eval_promise) = declared
            .eval()
            .catch(&ctx)
            .map_err(|e| format!("plugin module eval failed: {}", format_js_error(&ctx, e)))?;
        let _ = eval_promise;
        drain_jobs(&ctx, &stop_flag)?;
        let namespace = module
            .namespace()
            .catch(&ctx)
            .map_err(|e| format!("plugin module namespace error: {}", format_js_error(&ctx, e)))?;

        let activate_fn: Function = globals
            .get("__twirchat_activate")
            .map_err(|e| e.to_string())?;
        let _: rquickjs::Value = activate_fn
            .call((namespace, app_version.clone()))
            .catch(&ctx)
            .map_err(|e| format!("plugin activation error: {}", format_js_error(&ctx, e)))?;
        drain_jobs(&ctx, &stop_flag)?;
        Ok(())
    });

    if let Err(err) = init_res {
        emit_fatal(&outbound_tx, err);
        return;
    }

    // Event loop: dispatch incoming JSON-RPC frames, timers, fetches, and WebSocket events
    while !stop_flag.load(Ordering::Relaxed) {
        let Some(event) = tokio_rt.block_on(ev_rx.recv()) else {
            break;
        };
        if matches!(event, JsEvent::ExitRequested) {
            break;
        }
        let step_res: Result<(), String> = js_ctx.with(|ctx| {
            let globals = ctx.globals();
            match event {
                JsEvent::InboundRpc(line) => {
                    let f: Function = globals
                        .get("__twirchat_receive")
                        .map_err(|e| e.to_string())?;
                    f.call::<_, ()>((line,))
                        .catch(&ctx)
                        .map_err(|e| format_js_error(&ctx, e))
                }
                JsEvent::TimerFired { id } => {
                    timers.borrow_mut().remove(&id);
                    let f: Function = globals
                        .get("__twirchat_on_timer")
                        .map_err(|e| e.to_string())?;
                    f.call::<_, ()>((id as f64,))
                        .catch(&ctx)
                        .map_err(|e| format_js_error(&ctx, e))
                }
                JsEvent::FetchComplete { id, result } => {
                    fetches.borrow_mut().remove(&id);
                    let f: Function = globals
                        .get("__twirchat_on_fetch")
                        .map_err(|e| e.to_string())?;
                    let payload = match result {
                        Ok(data) => json!({
                            "ok": true,
                            "status": data.status,
                            "statusText": data.status_text,
                            "url": data.url,
                            "headersJson": data.headers_json,
                            "bodyText": data.body_text,
                        })
                        .to_string(),
                        Err(err) => json!({
                            "ok": false,
                            "error": err,
                        })
                        .to_string(),
                    };
                    f.call::<_, ()>((id as f64, payload))
                        .catch(&ctx)
                        .map_err(|e| format_js_error(&ctx, e))
                }
                JsEvent::WsOpen { id, protocol } => {
                    let f: Function = globals.get("__twirchat_on_ws").map_err(|e| e.to_string())?;
                    f.call::<_, ()>((id as f64, "open", protocol, String::new()))
                        .catch(&ctx)
                        .map_err(|e| format_js_error(&ctx, e))
                }
                JsEvent::WsMessage { id, data } => {
                    let f: Function = globals.get("__twirchat_on_ws").map_err(|e| e.to_string())?;
                    f.call::<_, ()>((id as f64, "message", data, String::new()))
                        .catch(&ctx)
                        .map_err(|e| format_js_error(&ctx, e))
                }
                JsEvent::WsError { id, error } => {
                    let f: Function = globals.get("__twirchat_on_ws").map_err(|e| e.to_string())?;
                    f.call::<_, ()>((id as f64, "error", error, String::new()))
                        .catch(&ctx)
                        .map_err(|e| format_js_error(&ctx, e))
                }
                JsEvent::WsClose { id, code, reason } => {
                    sockets.borrow_mut().remove(&id);
                    let f: Function = globals.get("__twirchat_on_ws").map_err(|e| e.to_string())?;
                    f.call::<_, ()>((id as f64, "close", i32::from(code), reason))
                        .catch(&ctx)
                        .map_err(|e| format_js_error(&ctx, e))
                }
                JsEvent::ExitRequested => Ok(()),
            }?;
            drain_jobs(&ctx, &stop_flag)
        });

        if let Err(err) = step_res {
            emit_fatal(&outbound_tx, err);
            break;
        }
    }

    // Cancel all active timers, fetches, and WebSockets on exit.
    for (_, tx) in timers.borrow_mut().drain() {
        let _ = tx.send(());
    }
    for (_, tx) in fetches.borrow_mut().drain() {
        let _ = tx.send(());
    }
    for (_, tx) in sockets.borrow_mut().drain() {
        let _ = tx.send(WsCommand::Close(1000, "plugin stopped".to_string()));
    }
}
