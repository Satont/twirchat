use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use cpui::Bitmap;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use uuid::Uuid;

/// OBS WebSocket v5 EventSubscription bitmask flags.
pub const OBS_EVENT_SUBSCRIPTION_ALL: u64 = 0x0000_07FF;
pub const OBS_EVENT_SUBSCRIPTION_INPUT_VOLUME_METERS: u64 = 1 << 16;

const METER_MIN_INTERVAL: Duration = Duration::from_millis(50);
const METER_SILENCE_FLOOR: f32 = 1e-4;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum ObsError {
    #[error("WebSocket connection failed: {0}")]
    Connect(String),
    #[error("OBS handshake failed: {0}")]
    Handshake(String),
    #[error("OBS request {request_type} failed (code {code}): {comment}")]
    RequestFailed {
        request_type: String,
        code: u64,
        comment: String,
    },
    #[error("OBS request timed out")]
    Timeout,
    #[error("OBS session closed")]
    Closed,
    #[error("failed to decode OBS screenshot: {0}")]
    ScreenshotDecode(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsSceneItem {
    pub id: i64,
    pub scene: String,
    pub name: String,
    pub enabled: bool,
    pub kind: String,
    pub children: Vec<ObsSceneItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsScene {
    pub name: String,
    pub items: Vec<ObsSceneItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsAudioInput {
    pub name: String,
    pub muted: bool,
    pub volume_db: f32,
    pub monitoring: String,
    pub active: bool,
    pub global: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsTransitionInfo {
    pub name: String,
    pub kind: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsOutputStatus {
    pub active: bool,
    pub paused: bool,
    pub duration_ms: u64,
    pub bytes: u64,
    pub frames: u64,
    pub skipped_frames: u64,
    pub congestion: f32,
    pub bitrate_kbps: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsStats {
    pub cpu_usage: f64,
    pub memory_usage: f64,
    pub available_disk_space: f64,
    pub active_fps: f64,
    pub average_frame_render_time: f64,
    pub render_skipped_frames: u64,
    pub render_total_frames: u64,
    pub output_skipped_frames: u64,
    pub output_total_frames: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ObsReplayBufferState {
    #[default]
    Unavailable,
    Stopped,
    Active,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsRemoteSnapshot {
    pub connected: bool,
    pub error: Option<String>,
    pub version: String,
    pub studio_mode: bool,
    pub scenes: Vec<ObsScene>,
    pub program_scene: String,
    pub preview_scene: String,
    pub transitions: Vec<ObsTransitionInfo>,
    pub transition: String,
    pub transition_duration_ms: u64,
    pub transition_fixed: bool,
    pub stream: ObsOutputStatus,
    pub record: ObsOutputStatus,
    pub virtual_camera: bool,
    pub virtual_camera_available: bool,
    pub replay_buffer: ObsReplayBufferState,
    pub profiles: Vec<String>,
    pub profile: String,
    pub collections: Vec<String>,
    pub collection: String,
    pub inputs: Vec<ObsAudioInput>,
    pub stats: Option<ObsStats>,
    pub panic_active: bool,
}

impl Default for ObsRemoteSnapshot {
    fn default() -> Self {
        Self {
            connected: false,
            error: None,
            version: String::new(),
            studio_mode: false,
            scenes: Vec::new(),
            program_scene: String::new(),
            preview_scene: String::new(),
            transitions: Vec::new(),
            transition: String::new(),
            transition_duration_ms: 300,
            transition_fixed: false,
            stream: ObsOutputStatus::default(),
            record: ObsOutputStatus::default(),
            virtual_camera: false,
            virtual_camera_available: false,
            replay_buffer: ObsReplayBufferState::Unavailable,
            profiles: Vec::new(),
            profile: String::new(),
            collections: Vec::new(),
            collection: String::new(),
            inputs: Vec::new(),
            stats: None,
            panic_active: false,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ObsRemoteEvent {
    Snapshot(Box<ObsRemoteSnapshot>),
    /// Stereo/multi-channel peak levels (0.0..=1.0 mul) throttled to 50ms.
    VolumeMeters(HashMap<String, Vec<f32>>),
    Disconnected(Option<String>),
}

/// Computes OBS WebSocket v5 SHA-256 authentication challenge response:
/// `base64(sha256(base64(sha256(password + salt)) + challenge))`.
pub fn compute_obs_auth(password: &str, salt: &str, challenge: &str) -> String {
    let mut secret_hasher = Sha256::new();
    secret_hasher.update(password.as_bytes());
    secret_hasher.update(salt.as_bytes());
    let base64_secret = BASE64.encode(secret_hasher.finalize());

    let mut auth_hasher = Sha256::new();
    auth_hasher.update(base64_secret.as_bytes());
    auth_hasher.update(challenge.as_bytes());
    BASE64.encode(auth_hasher.finalize())
}

/// Converts a normalized fader position `0.0..=1.0` to OBS dB (`-100.0..=0.0`, cubic taper).
pub fn fader_to_db(fader: f32) -> f32 {
    let f = fader.clamp(0.0, 1.0);
    if f <= 0.0 {
        -100.0
    } else {
        let mul = f * f * f;
        (20.0 * mul.log10()).clamp(-100.0, 0.0)
    }
}

/// Converts OBS dB (`-100.0..=0.0`) to a normalized fader position `0.0..=1.0`.
pub fn db_to_fader(db: f32) -> f32 {
    if db <= -100.0 || !db.is_finite() {
        return 0.0;
    }
    let mul = 10.0f32.powf(db.min(0.0) / 20.0);
    mul.cbrt().clamp(0.0, 1.0)
}

/// Decodes an OBS `GetSourceScreenshot` `data:image/png;base64,...` or `data:image/jpeg;base64,...`
/// string into a `cpui::Bitmap`.
pub fn decode_obs_screenshot_data_url(data_url: &str) -> Result<Bitmap, ObsError> {
    let Some((header, b64)) = data_url.split_once(',') else {
        return Err(ObsError::ScreenshotDecode(
            "missing data URL comma separator".to_string(),
        ));
    };
    let bytes = BASE64
        .decode(b64.trim())
        .map_err(|e| ObsError::ScreenshotDecode(e.to_string()))?;
    if header.contains("image/png") {
        Bitmap::from_png(&bytes).map_err(|e| ObsError::ScreenshotDecode(e.to_string()))
    } else if header.contains("image/jpeg") || header.contains("image/jpg") {
        Bitmap::from_jpeg(&bytes).map_err(|e| ObsError::ScreenshotDecode(e.to_string()))
    } else {
        let dyn_img = image::load_from_memory(&bytes)
            .map_err(|e| ObsError::ScreenshotDecode(e.to_string()))?;
        let rgba = dyn_img.to_rgba8();
        let (w, h) = rgba.dimensions();
        Bitmap::from_rgba(w, h, rgba.into_raw())
            .ok_or_else(|| ObsError::ScreenshotDecode("invalid decoded bitmap".to_string()))
    }
}

pub fn obs_active_sources(items: &[ObsSceneItem]) -> HashSet<String> {
    fn visit(items: &[ObsSceneItem], out: &mut HashSet<String>) {
        for item in items {
            if !item.enabled {
                continue;
            }
            out.insert(item.name.clone());
            visit(&item.children, out);
        }
    }
    let mut out = HashSet::new();
    visit(items, &mut out);
    out
}

type PendingRequests = Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value, ObsError>>>>>;

/// Production OBS WebSocket v5 client supporting full control, live events, audio mixer +
/// stereo peak meters, Panic mute / Undo-panic restore, and `GetSourceScreenshot`.
pub struct ObsRemoteClient {
    out_tx: mpsc::UnboundedSender<String>,
    pending: PendingRequests,
    snapshot: Arc<Mutex<ObsRemoteSnapshot>>,
    panic_mutes: Arc<Mutex<HashMap<String, bool>>>,
    groups: Arc<Mutex<HashSet<String>>>,
    metering: Arc<AtomicBool>,
    event_tx: mpsc::UnboundedSender<ObsRemoteEvent>,
}

impl ObsRemoteClient {
    /// Connects to an OBS WebSocket v5 server (op 0 Hello -> op 1 Identify -> op 2 Identified),
    /// then hydrates the initial `ObsRemoteSnapshot`.
    pub async fn connect(
        url: &str,
        password: &str,
        include_volume_meters: bool,
        event_tx: mpsc::UnboundedSender<ObsRemoteEvent>,
    ) -> Result<Self, ObsError> {
        let (ws_stream, _) = connect_async(url)
            .await
            .map_err(|e| ObsError::Connect(e.to_string()))?;
        let (mut write, mut read) = ws_stream.split();

        // 1. Expect Op 0 Hello
        let hello_text = tokio::time::timeout(REQUEST_TIMEOUT, async {
            while let Some(msg) = read.next().await {
                match msg {
                    Ok(WsMessage::Text(t)) => return Ok(t.to_string()),
                    Ok(WsMessage::Ping(p)) => {
                        let _ = write.send(WsMessage::Pong(p)).await;
                    }
                    Ok(WsMessage::Close(_)) => return Err(ObsError::Closed),
                    Err(e) => return Err(ObsError::Connect(e.to_string())),
                    _ => {}
                }
            }
            Err(ObsError::Closed)
        })
        .await
        .map_err(|_| ObsError::Timeout)??;

        let hello: Value = serde_json::from_str(&hello_text)
            .map_err(|e| ObsError::Handshake(format!("invalid Hello JSON: {e}")))?;
        if hello.get("op").and_then(Value::as_u64) != Some(0) {
            return Err(ObsError::Handshake("expected op 0 Hello".to_string()));
        }
        let hello_d = hello.get("d").unwrap_or(&Value::Null);
        let rpc_version = hello_d
            .get("rpcVersion")
            .and_then(Value::as_u64)
            .unwrap_or(1);

        let subs = if include_volume_meters {
            OBS_EVENT_SUBSCRIPTION_ALL | OBS_EVENT_SUBSCRIPTION_INPUT_VOLUME_METERS
        } else {
            OBS_EVENT_SUBSCRIPTION_ALL
        };

        let mut identify_d = serde_json::Map::new();
        identify_d.insert("rpcVersion".to_string(), json!(rpc_version));
        identify_d.insert("eventSubscriptions".to_string(), json!(subs));

        if let Some(auth) = hello_d.get("authentication")
            && let (Some(challenge), Some(salt)) = (
                auth.get("challenge").and_then(Value::as_str),
                auth.get("salt").and_then(Value::as_str),
            )
        {
            let response = compute_obs_auth(password, salt, challenge);
            identify_d.insert("authentication".to_string(), Value::String(response));
        }

        // 2. Send Op 1 Identify
        let identify = json!({ "op": 1, "d": Value::Object(identify_d) });
        write
            .send(WsMessage::Text(identify.to_string().into()))
            .await
            .map_err(|e| ObsError::Handshake(e.to_string()))?;

        // 3. Expect Op 2 Identified
        let identified_text = tokio::time::timeout(REQUEST_TIMEOUT, async {
            while let Some(msg) = read.next().await {
                match msg {
                    Ok(WsMessage::Text(t)) => return Ok(t.to_string()),
                    Ok(WsMessage::Close(frame)) => {
                        let reason = frame
                            .map(|f| format!("code {}: {}", u16::from(f.code), f.reason))
                            .unwrap_or_else(|| "closed".to_string());
                        return Err(ObsError::Handshake(reason));
                    }
                    Err(e) => return Err(ObsError::Handshake(e.to_string())),
                    _ => {}
                }
            }
            Err(ObsError::Closed)
        })
        .await
        .map_err(|_| ObsError::Timeout)??;

        let identified: Value = serde_json::from_str(&identified_text)
            .map_err(|e| ObsError::Handshake(format!("invalid Identified JSON: {e}")))?;
        if identified.get("op").and_then(Value::as_u64) != Some(2) {
            return Err(ObsError::Handshake("expected op 2 Identified".to_string()));
        }

        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();
        let pending: PendingRequests = Arc::new(Mutex::new(HashMap::new()));
        let snapshot = Arc::new(Mutex::new(ObsRemoteSnapshot {
            connected: true,
            ..Default::default()
        }));
        let panic_mutes = Arc::new(Mutex::new(HashMap::new()));
        let groups = Arc::new(Mutex::new(HashSet::new()));
        let metering = Arc::new(AtomicBool::new(include_volume_meters));

        let pending_bg = Arc::clone(&pending);
        let snapshot_bg = Arc::clone(&snapshot);
        let panic_bg = Arc::clone(&panic_mutes);
        let metering_bg = Arc::clone(&metering);
        let event_tx_bg = event_tx.clone();

        tokio::spawn(async move {
            let mut last_meter_emit = Instant::now() - METER_MIN_INTERVAL;
            let mut last_meters_silent = true;
            loop {
                tokio::select! {
                    maybe_out = out_rx.recv() => {
                        let Some(payload) = maybe_out else {
                            let _ = write.close().await;
                            break;
                        };
                        if write.send(WsMessage::Text(payload.into())).await.is_err() {
                            break;
                        }
                    }
                    maybe_in = read.next() => {
                        match maybe_in {
                            None => break,
                            Some(Err(e)) => {
                                let _ = event_tx_bg.send(ObsRemoteEvent::Disconnected(Some(e.to_string())));
                                break;
                            }
                            Some(Ok(WsMessage::Close(_))) => {
                                let _ = event_tx_bg.send(ObsRemoteEvent::Disconnected(None));
                                break;
                            }
                            Some(Ok(WsMessage::Ping(p))) => {
                                let _ = write.send(WsMessage::Pong(p)).await;
                            }
                            Some(Ok(WsMessage::Text(text))) => {
                                let Ok(msg) = serde_json::from_str::<Value>(&text) else {
                                    continue;
                                };
                                let op = msg.get("op").and_then(Value::as_u64).unwrap_or(u64::MAX);
                                let d = msg.get("d").unwrap_or(&Value::Null);
                                match op {
                                    // Op 7: RequestResponse
                                    7 => {
                                        if let Some(req_id) = d.get("requestId").and_then(Value::as_str) {
                                            let sender = pending_bg.lock().await.remove(req_id);
                                            if let Some(tx) = sender {
                                                let ok = d
                                                    .get("requestStatus")
                                                    .and_then(|s| s.get("result"))
                                                    .and_then(Value::as_bool)
                                                    .unwrap_or(false);
                                                if ok {
                                                    let data = d
                                                        .get("responseData")
                                                        .cloned()
                                                        .unwrap_or_else(|| json!({}));
                                                    let _ = tx.send(Ok(data));
                                                } else {
                                                    let code = d
                                                        .get("requestStatus")
                                                        .and_then(|s| s.get("code"))
                                                        .and_then(Value::as_u64)
                                                        .unwrap_or(0);
                                                    let comment = d
                                                        .get("requestStatus")
                                                        .and_then(|s| s.get("comment"))
                                                        .and_then(Value::as_str)
                                                        .unwrap_or("")
                                                        .to_string();
                                                    let request_type = d
                                                        .get("requestType")
                                                        .and_then(Value::as_str)
                                                        .unwrap_or("")
                                                        .to_string();
                                                    let _ = tx.send(Err(ObsError::RequestFailed {
                                                        request_type,
                                                        code,
                                                        comment,
                                                    }));
                                                }
                                            }
                                        }
                                    }
                                    // Op 5: Event
                                    5 => {
                                        handle_obs_event(
                                            d,
                                            &snapshot_bg,
                                            &panic_bg,
                                            &metering_bg,
                                            &event_tx_bg,
                                            &mut last_meter_emit,
                                            &mut last_meters_silent,
                                        )
                                        .await;
                                    }
                                    _ => {}
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }

            // Fail any in-flight requests cleanly on disconnect.
            let mut guard = pending_bg.lock().await;
            for (_, tx) in guard.drain() {
                let _ = tx.send(Err(ObsError::Closed));
            }
            let mut snap = snapshot_bg.lock().await;
            snap.connected = false;
        });

        let client = Self {
            out_tx,
            pending,
            snapshot,
            panic_mutes,
            groups,
            metering,
            event_tx,
        };
        Ok(client)
    }

    pub async fn request(
        &self,
        request_type: &str,
        request_data: Option<Value>,
    ) -> Result<Value, ObsError> {
        let req_id = Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(req_id.clone(), tx);

        let mut d = serde_json::Map::new();
        d.insert("requestType".to_string(), json!(request_type));
        d.insert("requestId".to_string(), json!(req_id));
        if let Some(data) = request_data {
            d.insert("requestData".to_string(), data);
        }
        let frame = json!({ "op": 6, "d": Value::Object(d) });
        if self.out_tx.send(frame.to_string()).is_err() {
            self.pending.lock().await.remove(&req_id);
            return Err(ObsError::Closed);
        }

        match tokio::time::timeout(REQUEST_TIMEOUT, rx).await {
            Ok(Ok(res)) => res,
            Ok(Err(_)) => Err(ObsError::Closed),
            Err(_) => {
                self.pending.lock().await.remove(&req_id);
                Err(ObsError::Timeout)
            }
        }
    }

    /// Returns whether `InputVolumeMeters` metering is currently enabled on this client.
    pub fn is_metering_enabled(&self) -> bool {
        self.metering.load(Ordering::Relaxed)
    }

    /// Sends Op 3 `Reidentify` to toggle `InputVolumeMeters` metering on/off.
    pub fn set_metering(&self, enabled: bool) -> Result<(), ObsError> {
        self.metering.store(enabled, Ordering::Relaxed);
        let subs = OBS_EVENT_SUBSCRIPTION_ALL
            | if enabled {
                OBS_EVENT_SUBSCRIPTION_INPUT_VOLUME_METERS
            } else {
                0
            };
        let frame = json!({ "op": 3, "d": { "eventSubscriptions": subs } });
        self.out_tx
            .send(frame.to_string())
            .map_err(|_| ObsError::Closed)
    }

    /// Refreshes the full OBS snapshot (version, scenes + nested items, studio mode, transitions,
    /// profiles, scene collections, audio inputs, stream/record/virtual-cam/replay status, stats).
    pub async fn refresh_snapshot(&self) -> Result<ObsRemoteSnapshot, ObsError> {
        let version = self.request("GetVersion", None).await?;
        let scene_list = self.request("GetSceneList", None).await?;
        let studio = self.request("GetStudioModeEnabled", None).await?;
        let transition_list = self.request("GetSceneTransitionList", None).await?;
        let transition = self.request("GetCurrentSceneTransition", None).await?;
        let profiles = self.request("GetProfileList", None).await?;
        let collections = self.request("GetSceneCollectionList", None).await?;
        let input_list = self.request("GetInputList", None).await?;
        let specials = self
            .request("GetSpecialInputs", None)
            .await
            .unwrap_or_else(|_| json!({}));

        let scene_names: Vec<String> = scene_list
            .get("scenes")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| {
                        s.get("sceneName")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();

        let scenes = self.read_scene_trees(&scene_names).await?;
        let program_scene = scene_list
            .get("currentProgramSceneName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let preview_scene = scene_list
            .get("currentPreviewSceneName")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let mut active = scenes
            .iter()
            .find(|s| s.name == program_scene)
            .map(|s| obs_active_sources(&s.items))
            .unwrap_or_default();

        let globals: HashSet<String> = specials
            .as_object()
            .map(|obj| {
                obj.values()
                    .filter_map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        active.extend(globals.iter().cloned());

        let mut input_names: HashSet<String> = input_list
            .get("inputs")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|i| {
                        i.get("inputName")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        input_names.extend(globals.iter().cloned());

        let mut inputs = Vec::new();
        for input_name in input_names {
            let vol = match self
                .request("GetInputVolume", Some(json!({ "inputName": input_name })))
                .await
            {
                Ok(v) => v,
                Err(ObsError::RequestFailed { code: 604, .. }) => continue,
                Err(e) => return Err(e),
            };
            let mute = self
                .request("GetInputMute", Some(json!({ "inputName": input_name })))
                .await?;
            let monitor = self
                .request(
                    "GetInputAudioMonitorType",
                    Some(json!({ "inputName": input_name })),
                )
                .await
                .unwrap_or_else(|_| json!({ "monitorType": "OBS_MONITORING_TYPE_NONE" }));
            inputs.push(ObsAudioInput {
                muted: mute
                    .get("inputMuted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                volume_db: vol
                    .get("inputVolumeDb")
                    .and_then(Value::as_f64)
                    .unwrap_or(-100.0) as f32,
                monitoring: monitor
                    .get("monitorType")
                    .and_then(Value::as_str)
                    .unwrap_or("OBS_MONITORING_TYPE_NONE")
                    .to_string(),
                active: active.contains(&input_name),
                global: globals.contains(&input_name),
                name: input_name,
            });
        }
        inputs.sort_by(|a, b| a.name.cmp(&b.name));

        let stream_val = self.request("GetStreamStatus", None).await?;
        let record_val = self.request("GetRecordStatus", None).await?;
        let vcam_val = match self.request("GetVirtualCamStatus", None).await {
            Ok(v) => Some(v),
            Err(ObsError::RequestFailed { code: 604, .. }) => None,
            Err(e) => return Err(e),
        };
        let replay_state = match self.request("GetReplayBufferStatus", None).await {
            Ok(v) => {
                if v.get("outputActive")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    ObsReplayBufferState::Active
                } else {
                    ObsReplayBufferState::Stopped
                }
            }
            Err(ObsError::RequestFailed { code: 604, .. }) => ObsReplayBufferState::Unavailable,
            Err(e) => return Err(e),
        };
        let stats_val = self.request("GetStats", None).await.ok();

        let transitions = transition_list
            .get("transitions")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|t| {
                        Some(ObsTransitionInfo {
                            name: t.get("transitionName")?.as_str()?.to_string(),
                            kind: t.get("transitionKind")?.as_str()?.to_string(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let panic_active = !self.panic_mutes.lock().await.is_empty();
        let snap = ObsRemoteSnapshot {
            connected: true,
            error: None,
            version: version
                .get("obsVersion")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            studio_mode: studio
                .get("studioModeEnabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            scenes,
            program_scene,
            preview_scene,
            transitions,
            transition: transition_list
                .get("currentSceneTransitionName")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            transition_duration_ms: transition
                .get("transitionDuration")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            transition_fixed: transition
                .get("transitionFixed")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            stream: ObsOutputStatus {
                active: stream_val
                    .get("outputActive")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                paused: false,
                duration_ms: stream_val
                    .get("outputDuration")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                bytes: stream_val
                    .get("outputBytes")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                frames: stream_val
                    .get("outputTotalFrames")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                skipped_frames: stream_val
                    .get("outputSkippedFrames")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                congestion: stream_val
                    .get("outputCongestion")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0) as f32,
                bitrate_kbps: 0.0,
            },
            record: ObsOutputStatus {
                active: record_val
                    .get("outputActive")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                paused: record_val
                    .get("outputPaused")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                duration_ms: record_val
                    .get("outputDuration")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                bytes: record_val
                    .get("outputBytes")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                ..Default::default()
            },
            virtual_camera: vcam_val
                .as_ref()
                .and_then(|v| v.get("outputActive"))
                .and_then(Value::as_bool)
                .unwrap_or(false),
            virtual_camera_available: vcam_val.is_some(),
            replay_buffer: replay_state,
            profiles: profiles
                .get("profiles")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            profile: profiles
                .get("currentProfileName")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            collections: collections
                .get("sceneCollections")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            collection: collections
                .get("currentSceneCollectionName")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            inputs,
            stats: stats_val.map(|s| ObsStats {
                cpu_usage: s.get("cpuUsage").and_then(Value::as_f64).unwrap_or(0.0),
                memory_usage: s.get("memoryUsage").and_then(Value::as_f64).unwrap_or(0.0),
                available_disk_space: s
                    .get("availableDiskSpace")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                active_fps: s.get("activeFps").and_then(Value::as_f64).unwrap_or(0.0),
                average_frame_render_time: s
                    .get("averageFrameRenderTime")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0),
                render_skipped_frames: s
                    .get("renderSkippedFrames")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                render_total_frames: s
                    .get("renderTotalFrames")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                output_skipped_frames: s
                    .get("outputSkippedFrames")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
                output_total_frames: s
                    .get("outputTotalFrames")
                    .and_then(Value::as_u64)
                    .unwrap_or(0),
            }),
            panic_active,
        };

        *self.snapshot.lock().await = snap.clone();
        let _ = self
            .event_tx
            .send(ObsRemoteEvent::Snapshot(Box::new(snap.clone())));
        Ok(snap)
    }

    async fn read_scene_trees(&self, names: &[String]) -> Result<Vec<ObsScene>, ObsError> {
        let mut raw_lists: HashMap<String, Vec<Value>> = HashMap::new();
        let mut groups = HashSet::new();
        let mut queued: HashSet<String> = names.iter().cloned().collect();
        let mut pending: Vec<(String, bool)> = names.iter().cloned().map(|n| (n, false)).collect();

        while let Some((name, is_group)) = pending.pop() {
            let req = if is_group {
                "GetGroupSceneItemList"
            } else {
                "GetSceneItemList"
            };
            let res = self
                .request(req, Some(json!({ "sceneName": name })))
                .await?;
            if is_group {
                groups.insert(name.clone());
            }
            let items = res
                .get("sceneItems")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for item in &items {
                let child_is_group = item
                    .get("isGroup")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let is_scene =
                    item.get("sourceType").and_then(Value::as_str) == Some("OBS_SOURCE_TYPE_SCENE");
                if (child_is_group || is_scene)
                    && let Some(src_name) = item.get("sourceName").and_then(Value::as_str)
                    && queued.len() < 512
                    && queued.insert(src_name.to_string())
                {
                    pending.push((src_name.to_string(), child_is_group));
                }
            }
            raw_lists.insert(name, items);
        }

        *self.groups.lock().await = groups;

        fn materialize(
            scene_name: &str,
            raw_lists: &HashMap<String, Vec<Value>>,
            ancestors: &mut HashSet<String>,
        ) -> Vec<ObsSceneItem> {
            if ancestors.len() >= 16 || !ancestors.insert(scene_name.to_string()) {
                return Vec::new();
            }
            let out = raw_lists
                .get(scene_name)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|item| {
                            let id = item.get("sceneItemId")?.as_i64()?;
                            let source_name = item.get("sourceName")?.as_str()?.to_string();
                            let enabled = item
                                .get("sceneItemEnabled")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let kind = item
                                .get("inputKind")
                                .and_then(Value::as_str)
                                .or_else(|| item.get("sourceType").and_then(Value::as_str))
                                .unwrap_or("")
                                .to_string();
                            let children = materialize(&source_name, raw_lists, ancestors);
                            Some(ObsSceneItem {
                                id,
                                scene: scene_name.to_string(),
                                name: source_name,
                                enabled,
                                kind,
                                children,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            ancestors.remove(scene_name);
            out
        }

        let mut out = Vec::with_capacity(names.len());
        for name in names {
            let mut ancestors = HashSet::new();
            let items = materialize(name, &raw_lists, &mut ancestors);
            out.push(ObsScene {
                name: name.clone(),
                items,
            });
        }
        Ok(out)
    }

    pub async fn set_program_scene(&self, scene: &str) -> Result<(), ObsError> {
        self.request(
            "SetCurrentProgramScene",
            Some(json!({ "sceneName": scene })),
        )
        .await?;
        Ok(())
    }

    pub async fn set_preview_scene(&self, scene: &str) -> Result<(), ObsError> {
        self.request(
            "SetCurrentPreviewScene",
            Some(json!({ "sceneName": scene })),
        )
        .await?;
        Ok(())
    }

    pub async fn set_studio_mode(&self, enabled: bool) -> Result<(), ObsError> {
        self.request(
            "SetStudioModeEnabled",
            Some(json!({ "studioModeEnabled": enabled })),
        )
        .await?;
        Ok(())
    }

    pub async fn trigger_transition(
        &self,
        name: Option<&str>,
        duration_ms: Option<u64>,
    ) -> Result<(), ObsError> {
        if let Some(n) = name {
            self.request(
                "SetCurrentSceneTransition",
                Some(json!({ "transitionName": n })),
            )
            .await?;
        }
        if let Some(ms) = duration_ms {
            let cur = self.request("GetCurrentSceneTransition", None).await?;
            if !cur
                .get("transitionFixed")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                self.request(
                    "SetCurrentSceneTransitionDuration",
                    Some(json!({ "transitionDuration": ms })),
                )
                .await?;
            }
        }
        self.request("TriggerStudioModeTransition", None).await?;
        Ok(())
    }

    pub async fn set_scene_item_enabled(
        &self,
        scene: &str,
        item_id: i64,
        enabled: bool,
    ) -> Result<(), ObsError> {
        self.request(
            "SetSceneItemEnabled",
            Some(json!({
                "sceneName": scene,
                "sceneItemId": item_id,
                "sceneItemEnabled": enabled,
            })),
        )
        .await?;
        Ok(())
    }

    pub async fn set_stream(&self, active: bool) -> Result<(), ObsError> {
        self.request(if active { "StartStream" } else { "StopStream" }, None)
            .await?;
        Ok(())
    }

    pub async fn set_record(&self, action: &str) -> Result<(), ObsError> {
        let req = match action {
            "start" => "StartRecord",
            "stop" => "StopRecord",
            "pause" => "PauseRecord",
            "resume" => "ResumeRecord",
            _ => {
                return Err(ObsError::Handshake(format!(
                    "unknown record action: {action}"
                )));
            }
        };
        self.request(req, None).await?;
        Ok(())
    }

    pub async fn set_virtual_camera(&self, active: bool) -> Result<(), ObsError> {
        self.request(
            if active {
                "StartVirtualCam"
            } else {
                "StopVirtualCam"
            },
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn set_replay_buffer(&self, active: bool) -> Result<(), ObsError> {
        self.request(
            if active {
                "StartReplayBuffer"
            } else {
                "StopReplayBuffer"
            },
            None,
        )
        .await?;
        Ok(())
    }

    pub async fn save_replay_buffer(&self) -> Result<(), ObsError> {
        self.request("SaveReplayBuffer", None).await?;
        Ok(())
    }

    pub async fn set_profile(&self, profile: &str) -> Result<(), ObsError> {
        self.request("SetCurrentProfile", Some(json!({ "profileName": profile })))
            .await?;
        Ok(())
    }

    pub async fn set_scene_collection(&self, collection: &str) -> Result<(), ObsError> {
        self.request(
            "SetCurrentSceneCollection",
            Some(json!({ "sceneCollectionName": collection })),
        )
        .await?;
        Ok(())
    }

    pub async fn set_input_mute(&self, input: &str, muted: bool) -> Result<(), ObsError> {
        self.request(
            "SetInputMute",
            Some(json!({ "inputName": input, "inputMuted": muted })),
        )
        .await?;
        Ok(())
    }

    pub async fn set_input_volume_db(&self, input: &str, volume_db: f32) -> Result<(), ObsError> {
        self.request(
            "SetInputVolume",
            Some(json!({ "inputName": input, "inputVolumeDb": volume_db.clamp(-100.0, 26.0) })),
        )
        .await?;
        Ok(())
    }

    pub async fn set_input_monitoring(&self, input: &str, mode: &str) -> Result<(), ObsError> {
        self.request(
            "SetInputAudioMonitorType",
            Some(json!({ "inputName": input, "monitorType": mode })),
        )
        .await?;
        Ok(())
    }

    /// Mutes all audio inputs and remembers their prior mute states for `undo_panic_mute`.
    pub async fn panic_mute(&self) -> Result<(), ObsError> {
        let input_names: Vec<String> = self
            .snapshot
            .lock()
            .await
            .inputs
            .iter()
            .map(|i| i.name.clone())
            .collect();
        for name in input_names {
            let already_saved = self.panic_mutes.lock().await.contains_key(&name);
            if !already_saved {
                let state = self
                    .request("GetInputMute", Some(json!({ "inputName": name })))
                    .await?;
                let was_muted = state
                    .get("inputMuted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                self.panic_mutes
                    .lock()
                    .await
                    .insert(name.clone(), was_muted);
            }
            self.set_input_mute(&name, true).await?;
        }
        let mut snap = self.snapshot.lock().await;
        snap.panic_active = !self.panic_mutes.lock().await.is_empty();
        for inp in &mut snap.inputs {
            inp.muted = true;
        }
        let _ = self
            .event_tx
            .send(ObsRemoteEvent::Snapshot(Box::new(snap.clone())));
        Ok(())
    }

    /// Restores every input's mute state captured before `panic_mute`.
    pub async fn undo_panic_mute(&self) -> Result<(), ObsError> {
        let saved: Vec<(String, bool)> = self.panic_mutes.lock().await.drain().collect();
        for (name, was_muted) in saved {
            match self.set_input_mute(&name, was_muted).await {
                Ok(()) | Err(ObsError::RequestFailed { code: 600, .. }) => {}
                Err(e) => return Err(e),
            }
        }
        let mut snap = self.snapshot.lock().await;
        snap.panic_active = false;
        let _ = self
            .event_tx
            .send(ObsRemoteEvent::Snapshot(Box::new(snap.clone())));
        Ok(())
    }

    /// Captures a source preview via `GetSourceScreenshot` and decodes it to a `cpui::Bitmap`.
    pub async fn get_source_screenshot(
        &self,
        source_name: &str,
        image_format: &str,
        width: u32,
    ) -> Result<Bitmap, ObsError> {
        let res = self
            .request(
                "GetSourceScreenshot",
                Some(json!({
                    "sourceName": source_name,
                    "imageFormat": image_format,
                    "imageWidth": width.clamp(64, 1280),
                    "imageCompressionQuality": 70,
                })),
            )
            .await?;
        let data_url = res
            .get("imageData")
            .and_then(Value::as_str)
            .ok_or_else(|| ObsError::ScreenshotDecode("missing imageData field".to_string()))?;
        decode_obs_screenshot_data_url(data_url)
    }

    pub async fn snapshot(&self) -> ObsRemoteSnapshot {
        self.snapshot.lock().await.clone()
    }
}

async fn handle_obs_event(
    d: &Value,
    snapshot: &Arc<Mutex<ObsRemoteSnapshot>>,
    panic_mutes: &Arc<Mutex<HashMap<String, bool>>>,
    metering: &Arc<AtomicBool>,
    event_tx: &mpsc::UnboundedSender<ObsRemoteEvent>,
    last_meter_emit: &mut Instant,
    last_meters_silent: &mut bool,
) {
    let event_type = d.get("eventType").and_then(Value::as_str).unwrap_or("");
    let data = d.get("eventData").unwrap_or(&Value::Null);

    match event_type {
        "InputVolumeMeters" => {
            if !metering.load(Ordering::Relaxed) {
                return;
            }
            if last_meter_emit.elapsed() < METER_MIN_INTERVAL {
                return;
            }
            let Some(inputs) = data.get("inputs").and_then(Value::as_array) else {
                return;
            };
            let mut meters = HashMap::new();
            for inp in inputs {
                let Some(name) = inp.get("inputName").and_then(Value::as_str) else {
                    continue;
                };
                let Some(levels) = inp.get("inputLevelsMul").and_then(Value::as_array) else {
                    continue;
                };
                let mut channels = Vec::with_capacity(levels.len());
                let mut audible = false;
                for ch in levels {
                    let peak = ch
                        .as_array()
                        .and_then(|arr| arr.get(1).or_else(|| arr.first()))
                        .and_then(Value::as_f64)
                        .unwrap_or(0.0) as f32;
                    if peak > METER_SILENCE_FLOOR {
                        audible = true;
                        channels.push(peak.clamp(0.0, 1.0));
                    } else {
                        channels.push(0.0);
                    }
                }
                if audible {
                    meters.insert(name.to_string(), channels);
                }
            }
            let new_silent = meters.is_empty();
            if new_silent && *last_meters_silent {
                return;
            }
            *last_meters_silent = new_silent;
            *last_meter_emit = Instant::now();
            let _ = event_tx.send(ObsRemoteEvent::VolumeMeters(meters));
        }
        "CurrentProgramSceneChanged" => {
            if let Some(scene) = data.get("sceneName").and_then(Value::as_str) {
                let mut snap = snapshot.lock().await;
                snap.program_scene = scene.to_string();
                let active = snap
                    .scenes
                    .iter()
                    .find(|s| s.name == scene)
                    .map(|s| obs_active_sources(&s.items))
                    .unwrap_or_default();
                for inp in &mut snap.inputs {
                    inp.active = inp.global || active.contains(&inp.name);
                }
                let _ = event_tx.send(ObsRemoteEvent::Snapshot(Box::new(snap.clone())));
            }
        }
        "CurrentPreviewSceneChanged" => {
            if let Some(scene) = data.get("sceneName").and_then(Value::as_str) {
                let mut snap = snapshot.lock().await;
                snap.preview_scene = scene.to_string();
                let _ = event_tx.send(ObsRemoteEvent::Snapshot(Box::new(snap.clone())));
            }
        }
        "InputMuteStateChanged" => {
            if let (Some(name), Some(muted)) = (
                data.get("inputName").and_then(Value::as_str),
                data.get("inputMuted").and_then(Value::as_bool),
            ) {
                let mut snap = snapshot.lock().await;
                if let Some(inp) = snap.inputs.iter_mut().find(|i| i.name == name) {
                    inp.muted = muted;
                }
                let _ = event_tx.send(ObsRemoteEvent::Snapshot(Box::new(snap.clone())));
            }
        }
        "InputVolumeChanged" => {
            if let (Some(name), Some(db)) = (
                data.get("inputName").and_then(Value::as_str),
                data.get("inputVolumeDb").and_then(Value::as_f64),
            ) {
                let mut snap = snapshot.lock().await;
                if let Some(inp) = snap.inputs.iter_mut().find(|i| i.name == name) {
                    inp.volume_db = db as f32;
                }
                let _ = event_tx.send(ObsRemoteEvent::Snapshot(Box::new(snap.clone())));
            }
        }
        "InputAudioMonitorTypeChanged" => {
            if let (Some(name), Some(mode)) = (
                data.get("inputName").and_then(Value::as_str),
                data.get("monitorType").and_then(Value::as_str),
            ) {
                let mut snap = snapshot.lock().await;
                if let Some(inp) = snap.inputs.iter_mut().find(|i| i.name == name) {
                    inp.monitoring = mode.to_string();
                }
                let _ = event_tx.send(ObsRemoteEvent::Snapshot(Box::new(snap.clone())));
            }
        }
        "CurrentSceneCollectionChanged" => {
            panic_mutes.lock().await.clear();
            let mut snap = snapshot.lock().await;
            snap.panic_active = false;
            if let Some(name) = data.get("sceneCollectionName").and_then(Value::as_str) {
                snap.collection = name.to_string();
            }
            let _ = event_tx.send(ObsRemoteEvent::Snapshot(Box::new(snap.clone())));
        }
        _ => {}
    }
}
