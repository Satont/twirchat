use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use cpui::Bitmap;
use image::{ColorType, ImageEncoder};
use rand::RngCore;
use regex::Regex;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, oneshot};
use url::Url;

use crate::model::{ImageUploaderProvider, ImageUploaderSettings};

pub const TWIR_UPLOAD_CLIENT_ID: &str = "egf1qr_loCDEMb01_s1DfKLu2cbX9Hg4XhrusaO8qS0";
pub const TWIR_API_RESOURCE: &str = "https://twir.app/api";
pub const TWIR_UPLOAD_URL: &str = "https://twir.app/api/v1/uploader/files";
pub const TWIR_UPLOAD_SCOPE: &str = "files:edit";
pub const TWIR_OAUTH_CALLBACK_PATH: &str = "/auth/twir/callback";
pub const MAX_CLIPBOARD_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const MAX_UPLOAD_RESPONSE_BYTES: usize = 256 * 1024;
const MAX_SHAREX_JSON_BYTES: usize = 64 * 1024;
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(60);
const OAUTH_TIMEOUT: Duration = Duration::from_secs(10);

const MANAGED_HEADERS: &[&str] = &[
    "content-type",
    "content-length",
    "host",
    "transfer-encoding",
];

#[derive(Debug, thiserror::Error)]
pub enum ImageUploaderError {
    #[error("image uploader is disabled")]
    Disabled,
    #[error("clipboard image is empty")]
    EmptyImage,
    #[error("clipboard image exceeds 20 MiB limit")]
    ImageTooLarge,
    #[error("unsupported or corrupted image bytes")]
    UnsupportedImage,
    #[error("invalid uploader settings: {0}")]
    InvalidSettings(String),
    #[error("invalid ShareX .sxcu JSON: {0}")]
    InvalidShareX(String),
    #[error("Twir uploader cannot be exported as ShareX .sxcu")]
    CannotExportTwir,
    #[error("image upload HTTP status {0}")]
    HttpStatus(u16),
    #[error("image upload redirected (disallowed)")]
    Redirected,
    #[error("image upload network error: {0}")]
    Network(String),
    #[error("upload response too large")]
    ResponseTooLarge,
    #[error("upload response did not yield a valid http(s) URL")]
    InvalidResponseLink,
    #[error("Twir OAuth session expired; reconnect required")]
    TwirReconnectRequired,
    #[error("Twir OAuth error: {0}")]
    OAuth(String),
    #[error("PNG encoding failed: {0}")]
    PngEncode(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardUploadImage {
    pub mime_type: String,
    pub extension: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageUploadResult {
    pub image_url: String,
    pub deletion_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwirUploadTokens {
    pub access_token: String,
    pub refresh_token: String,
    /// Unix epoch milliseconds.
    pub expires_at_ms: i64,
}

pub fn twir_image_uploader_settings(enabled: bool, confirm: bool) -> ImageUploaderSettings {
    ImageUploaderSettings {
        provider: ImageUploaderProvider::Twir,
        enabled,
        confirm,
        request_url: TWIR_UPLOAD_URL.to_string(),
        form_field: "file".to_string(),
        headers: String::new(),
        image_link: "{data.link}".to_string(),
        deletion_link: "{data.delete_link}".to_string(),
    }
}

/// Encodes a `cpui::Bitmap` (straight RGBA) to PNG bytes ready for clipboard upload.
pub fn encode_bitmap_to_png(bitmap: &Bitmap) -> Result<ClipboardUploadImage, ImageUploaderError> {
    let (w, h) = bitmap.size();
    if w == 0 || h == 0 {
        return Err(ImageUploaderError::EmptyImage);
    }
    let mut png_bytes = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(Cursor::new(&mut png_bytes));
    encoder
        .write_image(bitmap.rgba(), w, h, ColorType::Rgba8.into())
        .map_err(|e| ImageUploaderError::PngEncode(e.to_string()))?;
    if png_bytes.len() > MAX_CLIPBOARD_IMAGE_BYTES {
        return Err(ImageUploaderError::ImageTooLarge);
    }
    Ok(ClipboardUploadImage {
        mime_type: "image/png".to_string(),
        extension: "png".to_string(),
        bytes: png_bytes,
    })
}

/// Verifies magic bytes for PNG, JPEG, GIF, WebP, BMP, TIFF, ICO, and PNM.
pub fn detect_raster_image(
    bytes: &[u8],
) -> Result<(&'static str, &'static str), ImageUploaderError> {
    if bytes.is_empty() {
        return Err(ImageUploaderError::EmptyImage);
    }
    if bytes.len() > MAX_CLIPBOARD_IMAGE_BYTES {
        return Err(ImageUploaderError::ImageTooLarge);
    }
    if bytes.len() >= 33 && bytes.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]) {
        return Ok(("image/png", "png"));
    }
    if bytes.len() >= 16 && bytes.starts_with(&[255, 216, 255]) {
        return Ok(("image/jpeg", "jpg"));
    }
    if bytes.len() >= 13 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Ok(("image/gif", "gif"));
    }
    if bytes.len() >= 20 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok(("image/webp", "webp"));
    }
    if bytes.len() >= 26 && bytes.starts_with(b"BM") {
        return Ok(("image/bmp", "bmp"));
    }
    if bytes.len() >= 8
        && (bytes.starts_with(&[73, 73, 42, 0]) || bytes.starts_with(&[77, 77, 0, 42]))
    {
        return Ok(("image/tiff", "tiff"));
    }
    if bytes.len() >= 22 && bytes.starts_with(&[0, 0, 1, 0]) {
        return Ok(("image/ico", "ico"));
    }
    if bytes.len() >= 8
        && bytes[0] == b'P'
        && (b'1'..=b'6').contains(&bytes[1])
        && matches!(bytes[2], b' ' | b'\t' | b'\r' | b'\n')
    {
        return Ok(("image/x-portable-anymap", "pnm"));
    }
    Err(ImageUploaderError::UnsupportedImage)
}

fn validate_http_url(raw: &str) -> Result<Url, ImageUploaderError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err(ImageUploaderError::InvalidSettings(
            "URL contains invalid whitespace or control characters".to_string(),
        ));
    }
    let parsed = Url::parse(trimmed)
        .map_err(|e| ImageUploaderError::InvalidSettings(format!("invalid URL: {e}")))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.host_str().is_none()
    {
        return Err(ImageUploaderError::InvalidSettings(
            "URL must be http(s) without credentials".to_string(),
        ));
    }
    Ok(parsed)
}

fn is_http_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}

fn split_header_entries(input: &str) -> Vec<&str> {
    let mut entries = Vec::new();
    for raw_line in input.lines() {
        let mut start = 0usize;
        let bytes = raw_line.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b';' {
                // Split on `;` only when followed by `<optional whitespace><header-token><optional ws>:`
                let mut j = i + 1;
                while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                    j += 1;
                }
                let tok_start = j;
                while j < bytes.len() && is_http_token_char(bytes[j]) {
                    j += 1;
                }
                let tok_end = j;
                while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                    j += 1;
                }
                if tok_end > tok_start && j < bytes.len() && bytes[j] == b':' {
                    entries.push(&raw_line[start..i]);
                    start = i + 1;
                }
            }
            i += 1;
        }
        entries.push(&raw_line[start..]);
    }
    entries
}

pub fn parse_uploader_headers(input: &str) -> Result<Vec<(String, String)>, ImageUploaderError> {
    let trimmed = input.trim().trim_end_matches(';');
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in split_header_entries(trimmed) {
        let line = part.trim();
        if line.is_empty() {
            continue;
        }
        let Some(colon) = line.find(':') else {
            return Err(ImageUploaderError::InvalidSettings(format!(
                "invalid header line: {line}"
            )));
        };
        let name = line[..colon].trim();
        let value = line[colon + 1..].trim();
        if name.is_empty() {
            return Err(ImageUploaderError::InvalidSettings(
                "empty header name".to_string(),
            ));
        }
        if MANAGED_HEADERS.contains(&name.to_ascii_lowercase().as_str()) {
            return Err(ImageUploaderError::InvalidSettings(format!(
                "managed header cannot be overridden: {name}"
            )));
        }
        HeaderName::from_bytes(name.as_bytes()).map_err(|e| {
            ImageUploaderError::InvalidSettings(format!("invalid header name: {e}"))
        })?;
        HeaderValue::from_str(value).map_err(|e| {
            ImageUploaderError::InvalidSettings(format!("invalid header value: {e}"))
        })?;
        out.push((name.to_string(), value.to_string()));
    }
    Ok(out)
}

pub fn validate_image_uploader_settings(
    settings: &ImageUploaderSettings,
) -> Result<(), ImageUploaderError> {
    if settings.enabled || !settings.request_url.trim().is_empty() {
        validate_http_url(&settings.request_url)?;
    }
    if (settings.enabled && settings.form_field.trim().is_empty())
        || settings
            .form_field
            .chars()
            .any(|c| c.is_control() || c == '"')
    {
        return Err(ImageUploaderError::InvalidSettings(
            "invalid form field name".to_string(),
        ));
    }
    parse_uploader_headers(&settings.headers)?;
    Ok(())
}

/// Converts ShareX `{json:data.link}` / `{json:foo|data.items[0].url}` syntax to `{data.link}`.
fn import_sharex_link_template(raw: &str) -> String {
    if raw.trim().eq_ignore_ascii_case("{response}") {
        return String::new();
    }
    let sharex_re = Regex::new(r"(?i)\{json:([^{}]*(?:\{[^{}]*\}[^{}]*)*)\}").expect("sharex re");
    let array_idx_re = Regex::new(r"\[(\d+)\]").expect("array idx re");
    sharex_re
        .replace_all(raw, |caps: &regex::Captures<'_>| {
            let inner = &caps[1];
            let field = inner.rsplit('|').next().unwrap_or(inner).trim();
            let dotted = array_idx_re.replace_all(field, ".$1");
            format!("{{{dotted}}}")
        })
        .into_owned()
}

/// Imports a standard ShareX `.sxcu` JSON configuration into `ImageUploaderSettings`.
pub fn import_sharex_sxcu(
    json_str: &str,
    confirm: bool,
) -> Result<ImageUploaderSettings, ImageUploaderError> {
    if json_str.len() > MAX_SHAREX_JSON_BYTES {
        return Err(ImageUploaderError::InvalidShareX(
            "configuration exceeds 64 KiB".to_string(),
        ));
    }
    let val: Value = serde_json::from_str(json_str)
        .map_err(|e| ImageUploaderError::InvalidShareX(e.to_string()))?;
    if val.get("Version").is_none() {
        return Err(ImageUploaderError::InvalidShareX(
            "missing Version field".to_string(),
        ));
    }
    let request_url = val
        .get("RequestURL")
        .and_then(Value::as_str)
        .ok_or_else(|| ImageUploaderError::InvalidShareX("missing RequestURL".to_string()))?
        .trim()
        .to_string();
    let form_field = val
        .get("FileFormName")
        .and_then(Value::as_str)
        .ok_or_else(|| ImageUploaderError::InvalidShareX("missing FileFormName".to_string()))?
        .trim()
        .to_string();
    let url_tpl = val
        .get("URL")
        .and_then(Value::as_str)
        .ok_or_else(|| ImageUploaderError::InvalidShareX("missing URL".to_string()))?;
    let deletion_tpl = val
        .get("DeletionURL")
        .and_then(Value::as_str)
        .map(import_sharex_link_template)
        .unwrap_or_default();

    let headers = val
        .get("Headers")
        .and_then(Value::as_object)
        .map(|obj| {
            obj.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| format!("{k}: {s}")))
                .collect::<Vec<_>>()
                .join("; ")
        })
        .unwrap_or_default();

    let settings = ImageUploaderSettings {
        provider: ImageUploaderProvider::Custom,
        enabled: true,
        confirm,
        request_url,
        form_field,
        headers,
        image_link: import_sharex_link_template(url_tpl),
        deletion_link: deletion_tpl,
    };
    validate_image_uploader_settings(&settings)?;
    Ok(settings)
}

/// Exports custom `ImageUploaderSettings` as ShareX `.sxcu` JSON.
pub fn export_sharex_sxcu(settings: &ImageUploaderSettings) -> Result<String, ImageUploaderError> {
    if settings.provider == ImageUploaderProvider::Twir {
        return Err(ImageUploaderError::CannotExportTwir);
    }
    let header_pairs = parse_uploader_headers(&settings.headers)?;
    let mut obj = serde_json::Map::new();
    obj.insert("Version".to_string(), json!("1.0.0"));
    obj.insert(
        "Name".to_string(),
        json!("TwirChat Image Uploader Settings"),
    );
    obj.insert("RequestMethod".to_string(), json!("POST"));
    obj.insert("Body".to_string(), json!("MultipartFormData"));
    obj.insert("RequestURL".to_string(), json!(settings.request_url));
    obj.insert("FileFormName".to_string(), json!(settings.form_field));
    obj.insert("URL".to_string(), json!(settings.image_link));
    obj.insert("DeletionURL".to_string(), json!(settings.deletion_link));
    if !header_pairs.is_empty() {
        let map: serde_json::Map<String, Value> = header_pairs
            .into_iter()
            .map(|(k, v)| (k, Value::String(v)))
            .collect();
        obj.insert("Headers".to_string(), Value::Object(map));
    }
    serde_json::to_string_pretty(&Value::Object(obj))
        .map_err(|e| ImageUploaderError::InvalidShareX(e.to_string()))
}

/// Evaluates a `{json.path}` template against parsed JSON (supporting dot paths and numeric array
/// indices like `{data.items.0.link}`).
pub fn render_json_template(template: &str, data: &Value) -> Option<String> {
    let re = Regex::new(r"\{([^{}]+)\}").expect("template regex");
    let mut missing = false;
    let out = re.replace_all(template, |caps: &regex::Captures<'_>| {
        let path = &caps[1];
        let mut current = data;
        for segment in path.split('.') {
            if let Some(obj) = current.as_object() {
                if let Some(next) = obj.get(segment) {
                    current = next;
                } else {
                    missing = true;
                    return String::new();
                }
            } else if let Some(arr) = current.as_array() {
                if let Ok(idx) = segment.parse::<usize>()
                    && let Some(next) = arr.get(idx)
                {
                    current = next;
                } else {
                    missing = true;
                    return String::new();
                }
            } else {
                missing = true;
                return String::new();
            }
        }
        if let Some(s) = current.as_str() {
            s.to_string()
        } else {
            missing = true;
            String::new()
        }
    });
    if missing {
        None
    } else {
        Some(out.trim().to_string())
    }
}

pub fn extract_upload_links(
    body: &str,
    settings: &ImageUploaderSettings,
) -> Result<ImageUploadResult, ImageUploaderError> {
    let needs_json = settings.image_link.contains('{') || settings.deletion_link.contains('{');
    let parsed_json = if needs_json {
        serde_json::from_str::<Value>(body).unwrap_or(Value::Null)
    } else {
        Value::Null
    };

    let image_url = if settings.image_link.trim().is_empty() {
        body.trim().to_string()
    } else {
        render_json_template(&settings.image_link, &parsed_json)
            .ok_or(ImageUploaderError::InvalidResponseLink)?
    };
    if image_url.len() > 4096 || validate_http_url(&image_url).is_err() {
        return Err(ImageUploaderError::InvalidResponseLink);
    }

    let deletion_url = if settings.deletion_link.trim().is_empty() {
        None
    } else {
        render_json_template(&settings.deletion_link, &parsed_json)
            .filter(|u| u.len() <= 4096 && validate_http_url(u).is_ok())
    };

    Ok(ImageUploadResult {
        image_url,
        deletion_url,
    })
}

/// Multipart clipboard image uploader supporting Twir OAuth and custom ShareX endpoints.
#[derive(Clone)]
pub struct ImageUploaderClient {
    http: reqwest::Client,
    twir_resource_base: String,
    twir_upload_url: String,
}

impl Default for ImageUploaderClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ImageUploaderClient {
    pub fn new() -> Self {
        Self::with_twir_endpoints(TWIR_API_RESOURCE, TWIR_UPLOAD_URL)
    }

    pub fn with_twir_endpoints(
        twir_resource_base: impl Into<String>,
        twir_upload_url: impl Into<String>,
    ) -> Self {
        let http = crate::net::http::shared_no_redirect_http_client();
        Self {
            http,
            twir_resource_base: twir_resource_base.into().trim_end_matches('/').to_string(),
            twir_upload_url: twir_upload_url.into(),
        }
    }

    pub async fn upload_custom(
        &self,
        image: &ClipboardUploadImage,
        settings: &ImageUploaderSettings,
    ) -> Result<ImageUploadResult, ImageUploaderError> {
        self.upload_inner(image, settings, None).await
    }

    pub async fn upload_twir(
        &self,
        image: &ClipboardUploadImage,
        access_token: &str,
    ) -> Result<ImageUploadResult, ImageUploaderError> {
        let mut settings = twir_image_uploader_settings(true, true);
        settings.request_url = self.twir_upload_url.clone();
        self.upload_inner(image, &settings, Some(format!("Bearer {access_token}")))
            .await
    }

    async fn upload_inner(
        &self,
        image: &ClipboardUploadImage,
        settings: &ImageUploaderSettings,
        authorization: Option<String>,
    ) -> Result<ImageUploadResult, ImageUploaderError> {
        if !settings.enabled {
            return Err(ImageUploaderError::Disabled);
        }
        validate_image_uploader_settings(settings)?;
        let (detected_mime, detected_ext) = detect_raster_image(&image.bytes)?;

        let mut header_map = HeaderMap::new();
        for (name, val) in parse_uploader_headers(&settings.headers)? {
            let hn = HeaderName::from_bytes(name.as_bytes())
                .map_err(|e| ImageUploaderError::InvalidSettings(e.to_string()))?;
            let hv = HeaderValue::from_str(&val)
                .map_err(|e| ImageUploaderError::InvalidSettings(e.to_string()))?;
            header_map.insert(hn, hv);
        }
        if let Some(auth) = authorization {
            let hv = HeaderValue::from_str(&auth)
                .map_err(|e| ImageUploaderError::InvalidSettings(e.to_string()))?;
            header_map.insert(reqwest::header::AUTHORIZATION, hv);
        }

        let part = reqwest::multipart::Part::bytes(image.bytes.clone())
            .file_name(format!("control_v.{detected_ext}"))
            .mime_str(detected_mime)
            .map_err(|e| ImageUploaderError::InvalidSettings(e.to_string()))?;
        let form = reqwest::multipart::Form::new().part(settings.form_field.clone(), part);

        let resp = self
            .http
            .post(&settings.request_url)
            .timeout(UPLOAD_TIMEOUT)
            .headers(header_map)
            .multipart(form)
            .send()
            .await
            .map_err(|e| ImageUploaderError::Network(e.to_string()))?;

        let status = resp.status().as_u16();
        if (300..400).contains(&status) {
            return Err(ImageUploaderError::Redirected);
        }
        if !resp.status().is_success() {
            return Err(ImageUploaderError::HttpStatus(status));
        }

        let bytes = resp
            .bytes()
            .await
            .map_err(|e| ImageUploaderError::Network(e.to_string()))?;
        if bytes.len() > MAX_UPLOAD_RESPONSE_BYTES {
            return Err(ImageUploaderError::ResponseTooLarge);
        }
        let body = String::from_utf8_lossy(&bytes);
        extract_upload_links(&body, settings)
    }

    /// Generates PKCE `verifier`, S256 `challenge`, and random `state`.
    pub fn generate_pkce() -> (String, String, String) {
        let mut verifier_raw = [0u8; 32];
        let mut state_raw = [0u8; 24];
        rand::thread_rng().fill_bytes(&mut verifier_raw);
        rand::thread_rng().fill_bytes(&mut state_raw);
        let verifier = URL_SAFE_NO_PAD.encode(verifier_raw);
        let state = URL_SAFE_NO_PAD.encode(state_raw);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        (verifier, challenge, state)
    }

    /// Starts an ephemeral loopback callback server on `127.0.0.1:0` for Twir OAuth PKCE,
    /// returns the authorize URL and a future that resolves once the browser redirects back
    /// and exchanges the authorization code for `TwirUploadTokens`.
    pub async fn start_twir_oauth_pkce(
        &self,
    ) -> Result<
        (
            String,
            impl std::future::Future<Output = Result<TwirUploadTokens, ImageUploaderError>>,
        ),
        ImageUploaderError,
    > {
        let (verifier, challenge, state) = Self::generate_pkce();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| ImageUploaderError::OAuth(format!("bind loopback failed: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| ImageUploaderError::OAuth(e.to_string()))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}{TWIR_OAUTH_CALLBACK_PATH}");

        let (code_tx, code_rx) = oneshot::channel::<Result<String, String>>();
        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

        type CodeSenderSlot = Arc<Mutex<Option<oneshot::Sender<Result<String, String>>>>>;

        #[derive(Clone)]
        struct CallbackState {
            expected_state: String,
            tx: CodeSenderSlot,
        }

        async fn callback_handler(
            State(st): State<CallbackState>,
            Query(params): Query<HashMap<String, String>>,
        ) -> impl IntoResponse {
            let mut guard = st.tx.lock().await;
            let Some(tx) = guard.take() else {
                return (
                    StatusCode::BAD_REQUEST,
                    "This Twir sign-in request is no longer active.",
                );
            };
            if params.get("state").map(String::as_str) != Some(st.expected_state.as_str()) {
                let _ = tx.send(Err("state mismatch".to_string()));
                return (StatusCode::BAD_REQUEST, "Invalid OAuth state.");
            }
            if params.contains_key("error") {
                let _ = tx.send(Err("Twir sign-in was declined".to_string()));
                return (StatusCode::BAD_REQUEST, "Twir sign-in was declined.");
            }
            let Some(code) = params.get("code").filter(|c| !c.is_empty()) else {
                let _ = tx.send(Err("missing authorization code".to_string()));
                return (StatusCode::BAD_REQUEST, "Missing authorization code.");
            };
            let _ = tx.send(Ok(code.clone()));
            (
                StatusCode::OK,
                "Twir sign-in received. You can close this tab and return to TwirChat.",
            )
        }

        let app = Router::new()
            .route(TWIR_OAUTH_CALLBACK_PATH, get(callback_handler))
            .with_state(CallbackState {
                expected_state: state.clone(),
                tx: Arc::new(Mutex::new(Some(code_tx))),
            });

        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = shutdown_rx.await;
                })
                .await;
        });

        let mut authorize_url = Url::parse(&format!("{}/oauth/authorize", self.twir_resource_base))
            .map_err(|e| ImageUploaderError::OAuth(e.to_string()))?;
        authorize_url
            .query_pairs_mut()
            .append_pair("client_id", TWIR_UPLOAD_CLIENT_ID)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", TWIR_UPLOAD_SCOPE)
            .append_pair("resource", &self.twir_resource_base)
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");

        let client = self.clone();
        let fut = async move {
            let code_res = tokio::time::timeout(Duration::from_secs(300), code_rx)
                .await
                .map_err(|_| ImageUploaderError::OAuth("Twir sign-in timed out".to_string()))?
                .map_err(|_| ImageUploaderError::OAuth("callback server closed".to_string()))?;
            let _ = shutdown_tx.send(());
            let code = code_res.map_err(ImageUploaderError::OAuth)?;
            client
                .exchange_twir_code(&code, &verifier, &redirect_uri)
                .await
        };

        Ok((authorize_url.to_string(), fut))
    }

    pub async fn exchange_twir_code(
        &self,
        code: &str,
        code_verifier: &str,
        redirect_uri: &str,
    ) -> Result<TwirUploadTokens, ImageUploaderError> {
        self.request_twir_tokens(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", code_verifier),
            ("redirect_uri", redirect_uri),
        ])
        .await
    }

    pub async fn refresh_twir_tokens(
        &self,
        refresh_token: &str,
    ) -> Result<TwirUploadTokens, ImageUploaderError> {
        self.request_twir_tokens(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ])
        .await
    }

    pub async fn revoke_twir_tokens(&self, refresh_token: &str) -> Result<(), ImageUploaderError> {
        let url = format!("{}/oauth/revoke", self.twir_resource_base);
        let resp = self
            .http
            .post(&url)
            .timeout(OAUTH_TIMEOUT)
            .form(&[
                ("client_id", TWIR_UPLOAD_CLIENT_ID),
                ("token", refresh_token),
                ("token_type_hint", "refresh_token"),
            ])
            .send()
            .await
            .map_err(|e| ImageUploaderError::OAuth(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(ImageUploaderError::OAuth(format!(
                "revoke returned HTTP {}",
                resp.status()
            )));
        }
        Ok(())
    }

    async fn request_twir_tokens(
        &self,
        extra: &[(&str, &str)],
    ) -> Result<TwirUploadTokens, ImageUploaderError> {
        let url = format!("{}/oauth/token", self.twir_resource_base);
        let mut params: Vec<(&str, &str)> = vec![
            ("client_id", TWIR_UPLOAD_CLIENT_ID),
            ("resource", &self.twir_resource_base),
        ];
        params.extend_from_slice(extra);

        let resp = self
            .http
            .post(&url)
            .timeout(OAUTH_TIMEOUT)
            .form(&params)
            .send()
            .await
            .map_err(|e| ImageUploaderError::OAuth(e.to_string()))?;
        let status = resp.status();
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let err_code = body.get("error").and_then(Value::as_str).unwrap_or("");
            if extra
                .iter()
                .any(|&(k, v)| k == "grant_type" && v == "refresh_token")
                && matches!(err_code, "invalid_grant" | "invalid_token")
            {
                return Err(ImageUploaderError::TwirReconnectRequired);
            }
            return Err(ImageUploaderError::OAuth(format!(
                "token endpoint HTTP {status}"
            )));
        }

        let access_token = body
            .get("access_token")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ImageUploaderError::OAuth("missing access_token".to_string()))?;
        let refresh_token = body
            .get("refresh_token")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ImageUploaderError::OAuth("missing refresh_token".to_string()))?;
        let expires_in = body
            .get("expires_in")
            .and_then(Value::as_i64)
            .filter(|&v| v > 0)
            .ok_or_else(|| ImageUploaderError::OAuth("missing expires_in".to_string()))?;

        Ok(TwirUploadTokens {
            access_token: access_token.to_string(),
            refresh_token: refresh_token.to_string(),
            expires_at_ms: Utc::now().timestamp_millis() + expires_in * 1_000,
        })
    }
}

pub const MAX_CLIPBOARD_UPLOAD_BATCH: usize = 10;

const CLIPBOARD_IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "ico", "pnm", "ppm", "pgm", "pbm",
];

/// Decodes any supported raster image bytes into a bounded thumbnail `Bitmap` (max 288×144)
/// for the inline composer confirmation bar.
pub fn decode_upload_preview_bitmap(bytes: &[u8]) -> Option<Bitmap> {
    if bytes.is_empty() || bytes.len() > MAX_CLIPBOARD_IMAGE_BYTES {
        return None;
    }
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let img = reader.decode().ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 || (w as u64).saturating_mul(h as u64) > 40_000_000 {
        return None;
    }
    let resized = if w > 288 || h > 144 {
        img.resize(288, 144, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = resized.to_rgba8();
    let (rw, rh) = rgba.dimensions();
    Bitmap::from_rgba(rw, rh, rgba.into_raw())
}

pub fn is_clipboard_image_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            CLIPBOARD_IMAGE_EXTENSIONS
                .iter()
                .any(|allowed| ext.eq_ignore_ascii_case(allowed))
        })
}

/// Parses `file://` URIs (including `text/uri-list` and `x-special/gnome-copied-files`) into
/// validated local image file paths.
pub fn parse_clipboard_image_file_uris(raw: &str) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "copy" || trimmed == "cut" {
            continue;
        }
        let path_opt = if let Ok(url) = Url::parse(trimmed)
            && url.scheme() == "file"
        {
            url.to_file_path().ok()
        } else {
            None
        };
        if let Some(path) = path_opt
            && path.is_absolute()
            && is_clipboard_image_path(&path)
            && !out.contains(&path)
        {
            out.push(path);
            if out.len() >= MAX_CLIPBOARD_UPLOAD_BATCH {
                break;
            }
        }
    }
    out
}

/// Reads and validates a single local image file for clipboard upload (max 20 MiB).
pub fn read_clipboard_upload_file(
    path: &std::path::Path,
) -> Result<ClipboardUploadImage, ImageUploaderError> {
    let meta = std::fs::metadata(path)
        .map_err(|e| ImageUploaderError::InvalidSettings(format!("cannot read file: {e}")))?;
    if !meta.is_file() {
        return Err(ImageUploaderError::UnsupportedImage);
    }
    if meta.len() as usize > MAX_CLIPBOARD_IMAGE_BYTES {
        return Err(ImageUploaderError::ImageTooLarge);
    }
    let bytes = std::fs::read(path)
        .map_err(|e| ImageUploaderError::InvalidSettings(format!("cannot read file: {e}")))?;
    let (mime, ext) = detect_raster_image(&bytes)?;
    Ok(ClipboardUploadImage {
        mime_type: mime.to_string(),
        extension: ext.to_string(),
        bytes,
    })
}

#[cfg(target_os = "linux")]
fn read_linux_clipboard_payload_blocking() -> Vec<ClipboardUploadImage> {
    use std::process::{Command, Stdio};

    let run_bounded = |program: &str, args: &[&str]| -> Option<Vec<u8>> {
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let mut stdout = child.stdout.take()?;
        let handle = std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            while let Ok(n) = stdout.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                if buf.len().saturating_add(n) > MAX_CLIPBOARD_IMAGE_BYTES {
                    return None;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            Some(buf)
        });
        let deadline = std::time::Instant::now() + Duration::from_millis(450);
        let status = loop {
            match child.try_wait() {
                Ok(Some(st)) => break Some(st),
                Ok(None) if std::time::Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break None;
                }
            }
        };
        let data = handle.join().ok().flatten()?;
        if status.is_some_and(|s| s.success()) && !data.is_empty() {
            Some(data)
        } else {
            None
        }
    };

    let is_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let listed_types = if is_wayland {
        run_bounded("wl-paste", &["--list-types"])
            .or_else(|| run_bounded("xclip", &["-selection", "clipboard", "-t", "TARGETS", "-o"]))
    } else {
        run_bounded("xclip", &["-selection", "clipboard", "-t", "TARGETS", "-o"])
            .or_else(|| run_bounded("wl-paste", &["--list-types"]))
    };
    let Some(types_bytes) = listed_types else {
        return Vec::new();
    };
    let types_text = String::from_utf8_lossy(&types_bytes);
    let offers: Vec<&str> = types_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();

    let read_mime = |mime: &str| -> Option<Vec<u8>> {
        if is_wayland {
            run_bounded("wl-paste", &["--type", mime])
                .or_else(|| run_bounded("xclip", &["-selection", "clipboard", "-t", mime, "-o"]))
        } else {
            run_bounded("xclip", &["-selection", "clipboard", "-t", mime, "-o"])
                .or_else(|| run_bounded("wl-paste", &["--type", mime]))
        }
    };

    // 1. Prefer copied image file URIs (supports multi-file batch upload from file managers).
    for uri_mime in ["text/uri-list", "x-special/gnome-copied-files"] {
        if offers.iter().any(|m| m.eq_ignore_ascii_case(uri_mime))
            && let Some(raw) = read_mime(uri_mime)
        {
            let text = String::from_utf8_lossy(&raw);
            let paths = parse_clipboard_image_file_uris(&text);
            if !paths.is_empty() {
                let images: Vec<ClipboardUploadImage> = paths
                    .iter()
                    .filter_map(|p| read_clipboard_upload_file(p).ok())
                    .collect();
                if !images.is_empty() {
                    return images;
                }
            }
        }
    }

    // 2. Otherwise read non-PNG (or PNG) image MIME types directly, preserving original format.
    for img_mime in [
        "image/png",
        "image/jpeg",
        "image/webp",
        "image/gif",
        "image/bmp",
        "image/tiff",
    ] {
        if offers.iter().any(|m| m.eq_ignore_ascii_case(img_mime))
            && let Some(bytes) = read_mime(img_mime)
            && let Ok((mime, ext)) = detect_raster_image(&bytes)
        {
            return vec![ClipboardUploadImage {
                mime_type: mime.to_string(),
                extension: ext.to_string(),
                bytes,
            }];
        }
    }

    Vec::new()
}

/// Collects one or more validated `ClipboardUploadImage` items on a blocking worker thread
/// from pasted file URIs, CPUI's PNG clipboard image, or Linux non-PNG/URI-list clipboard targets.
pub async fn collect_clipboard_upload_images(
    png_fallback: Option<Vec<u8>>,
    clipboard_text: Option<String>,
) -> Vec<ClipboardUploadImage> {
    tokio::task::spawn_blocking(move || {
        // 1. Check file:// URIs in clipboard text (cross-platform multi-file paste).
        if let Some(text) = clipboard_text.as_deref() {
            let paths = parse_clipboard_image_file_uris(text);
            if !paths.is_empty() {
                let images: Vec<ClipboardUploadImage> = paths
                    .iter()
                    .filter_map(|p| read_clipboard_upload_file(p).ok())
                    .collect();
                if !images.is_empty() {
                    return images;
                }
            }
        }

        // 2. Use CPUI's direct clipboard PNG if already captured.
        if let Some(bytes) = png_fallback
            && let Ok((mime, ext)) = detect_raster_image(&bytes)
        {
            return vec![ClipboardUploadImage {
                mime_type: mime.to_string(),
                extension: ext.to_string(),
                bytes,
            }];
        }

        // 3. On Linux, probe Wayland/X11 clipboard for text/uri-list or JPEG/WebP/GIF/BMP/TIFF.
        #[cfg(target_os = "linux")]
        {
            read_linux_clipboard_payload_blocking()
        }
        #[cfg(not(target_os = "linux"))]
        {
            Vec::new()
        }
    })
    .await
    .unwrap_or_default()
}
