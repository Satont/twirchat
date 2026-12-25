use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, broadcast, oneshot};
use tracing::{error, info};
use url::Url;

use super::auth::{AuthSignInEvent, KickAuth, VkPlayAuth, YouTubeAuth};
use super::error::NetError;
use super::http::{build_http_client, now_unix_ms};
use super::pkce::{generate_code_challenge, generate_code_verifier, generate_state};

pub const TWIR_UPLOAD_CLIENT_ID: &str = "egf1qr_loCDEMb01_s1DfKLu2cbX9Hg4XhrusaO8qS0";
pub const DEFAULT_TWIR_UPLOAD_RESOURCE: &str = "https://twir.app/api";
pub const TWIR_UPLOAD_SCOPE: &str = "files:edit";
pub const TWIR_UPLOAD_CALLBACK_PATH: &str = "/auth/twir/callback";

#[derive(Clone)]
struct AuthServerState {
    youtube: Option<YouTubeAuth>,
    kick: Option<KickAuth>,
    vkplay: Option<VkPlayAuth>,
    sign_in_tx: broadcast::Sender<AuthSignInEvent>,
}

pub struct AuthServerHandle {
    addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    sign_in_tx: broadcast::Sender<AuthSignInEvent>,
}

impl AuthServerHandle {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn subscribe_sign_ins(&self) -> broadcast::Receiver<AuthSignInEvent> {
        self.sign_in_tx.subscribe()
    }

    pub fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for AuthServerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Starts the local OAuth callback server on `127.0.0.1:{port}` (pass `0` for ephemeral port).
/// Each platform provider is optional so YouTube/VKPlay callbacks still start even when Kick
/// backend auth is unavailable.
pub async fn start_auth_server(
    port: u16,
    youtube: impl Into<Option<YouTubeAuth>>,
    kick: impl Into<Option<KickAuth>>,
    vkplay: impl Into<Option<VkPlayAuth>>,
) -> Result<AuthServerHandle, NetError> {
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let addr = listener.local_addr()?;
    let (sign_in_tx, _) = broadcast::channel(32);

    let state = AuthServerState {
        youtube: youtube.into(),
        kick: kick.into(),
        vkplay: vkplay.into(),
        sign_in_tx: sign_in_tx.clone(),
    };

    let app = Router::new()
        .route("/auth/youtube/callback", get(handle_youtube_callback))
        .route("/auth/kick/callback", get(handle_kick_callback))
        .route(
            "/auth/vkplay/callback",
            get(handle_vkplay_page).post(handle_vkplay_post),
        )
        .with_state(state);

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    info!(%addr, "local OAuth callback server listening");

    tokio::spawn(async move {
        let server = axum::serve(listener, app).with_graceful_shutdown(async move {
            let _ = shutdown_rx.await;
        });
        if let Err(err) = server.await {
            error!(error = %err, "local OAuth callback server exited with error");
        }
    });

    Ok(AuthServerHandle {
        addr,
        shutdown_tx: Some(shutdown_tx),
        sign_in_tx,
    })
}

async fn handle_youtube_callback(
    State(state): State<AuthServerState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if let Some(err) = params.get("error") {
        let desc = params.get("error_description").cloned().unwrap_or_default();
        return error_html(format!("YouTube OAuth error: {err} {desc}"));
    }
    let (Some(code), Some(oauth_state)) = (params.get("code"), params.get("state")) else {
        return error_html("Missing code or state in YouTube callback.".to_string());
    };
    let Some(youtube) = &state.youtube else {
        return error_html("YouTube OAuth is not configured.".to_string());
    };
    match youtube.handle_callback(code, oauth_state).await {
        Ok(event) => {
            let _ = state.sign_in_tx.send(event);
            success_html("YouTube")
        }
        Err(err) => error_html(err.to_string()),
    }
}

async fn handle_kick_callback(
    State(state): State<AuthServerState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    if let Some(err) = params.get("error") {
        let desc = params.get("error_description").cloned().unwrap_or_default();
        return error_html(format!("Kick OAuth error: {err} {desc}"));
    }
    let (Some(code), Some(oauth_state)) = (params.get("code"), params.get("state")) else {
        return error_html("Missing code or state in Kick callback.".to_string());
    };
    let Some(kick) = &state.kick else {
        return error_html("Kick OAuth is not configured.".to_string());
    };
    match kick.handle_callback(code, oauth_state).await {
        Ok(event) => {
            let _ = state.sign_in_tx.send(event);
            success_html("Kick")
        }
        Err(err) => error_html(err.to_string()),
    }
}

async fn handle_vkplay_page() -> Response {
    (
        StatusCode::OK,
        Html(
            r#"<!DOCTYPE html>
<html>
<head><meta charset="utf-8"><title>VK Play Live</title></head>
<body style="font-family:sans-serif;padding:2rem;background:#1a1a1a;color:#e5e7eb;">
  <p id="status">Completing VK Play Live sign-in…</p>
  <script>
    const fragment = new URLSearchParams(location.hash.slice(1));
    history.replaceState(null, '', location.pathname);
    if (!fragment.toString()) {
      document.getElementById('status').textContent = 'VK Play Live returned no token.';
    } else {
      fetch(location.pathname, {
        method: 'POST',
        headers: { 'Content-Type': 'application/x-www-form-urlencoded' },
        body: fragment.toString(),
      }).then(async (response) => {
        document.open();
        document.write(await response.text());
        document.close();
      }).catch(() => {
        document.getElementById('status').textContent = 'VK Play Live sign-in failed.';
      });
    }
  </script>
</body>
</html>"#,
        ),
    )
        .into_response()
}

async fn handle_vkplay_post(State(state): State<AuthServerState>, body: String) -> Response {
    let params: HashMap<String, String> = url::form_urlencoded::parse(body.as_bytes())
        .into_owned()
        .collect();
    let Some(vkplay) = &state.vkplay else {
        return error_html("VK Play Live OAuth is not configured.".to_string());
    };
    match vkplay.handle_token_params(&params).await {
        Ok(event) => {
            let _ = state.sign_in_tx.send(event);
            success_html("VK Play Live")
        }
        Err(err) => error_html(err.to_string()),
    }
}

fn escape_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(ch),
        }
    }
    out
}

fn success_html(platform: &str) -> Response {
    let escaped = escape_html(platform);
    (
        StatusCode::OK,
        Html(format!(
            r#"<!DOCTYPE html>
<html>
<head><meta charset="utf-8"><title>Authentication Successful</title></head>
<body style="font-family:sans-serif;padding:2rem;background:#1a1a1a;color:#4caf50;">
  <h1>Successfully connected to {escaped}!</h1>
  <p>You can close this window and return to TwirChat.</p>
  <script>setTimeout(() => window.close(), 2000);</script>
</body>
</html>"#
        )),
    )
        .into_response()
}

fn error_html(message: String) -> Response {
    let escaped = escape_html(&message);
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Html(format!(
            r#"<!DOCTYPE html>
<html>
<head><meta charset="utf-8"><title>Auth Error</title></head>
<body style="font-family:sans-serif;padding:2rem;background:#1a1a1a;color:#ff6b6b;">
  <h1>Authentication Error</h1>
  <p>{escaped}</p>
  <p>You can close this window.</p>
</body>
</html>"#
        )),
    )
        .into_response()
}

// ============================================================
// Ephemeral Twir Image Uploader OAuth (`127.0.0.1:0`)
// ============================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwirUploadTokens {
    pub access_token: String,
    pub refresh_token: String,
    #[serde(alias = "expiresAt")]
    pub expires_at_ms: i64,
}

#[derive(Debug, Deserialize)]
struct TwirUploadTokenResponse {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
    token_type: String,
    scope: String,
}

type TwirCodeSenderSlot = Arc<Mutex<Option<oneshot::Sender<Result<String, NetError>>>>>;

#[derive(Clone)]
struct TwirCallbackState {
    expected_state: String,
    tx: TwirCodeSenderSlot,
}

pub struct EphemeralTwirAuthFlow {
    pub authorize_url: String,
    pub redirect_uri: String,
    pub state: String,
    code_verifier: String,
    resource_base: String,
    http: Client,
    code_rx: oneshot::Receiver<Result<String, NetError>>,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl EphemeralTwirAuthFlow {
    pub async fn start(resource_base: Option<&str>) -> Result<Self, NetError> {
        let resource = resource_base
            .unwrap_or(DEFAULT_TWIR_UPLOAD_RESOURCE)
            .trim_end_matches('/')
            .to_string();
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let addr = listener.local_addr()?;
        let redirect_uri = format!("http://{addr}{TWIR_UPLOAD_CALLBACK_PATH}");
        let state = generate_state();
        let code_verifier = generate_code_verifier();
        let code_challenge = generate_code_challenge(&code_verifier);

        let mut authorize = Url::parse(&format!("{resource}/oauth/authorize"))?;
        authorize
            .query_pairs_mut()
            .append_pair("client_id", TWIR_UPLOAD_CLIENT_ID)
            .append_pair("redirect_uri", &redirect_uri)
            .append_pair("response_type", "code")
            .append_pair("scope", TWIR_UPLOAD_SCOPE)
            .append_pair("resource", &resource)
            .append_pair("state", &state)
            .append_pair("code_challenge", &code_challenge)
            .append_pair("code_challenge_method", "S256");

        let (code_tx, code_rx) = oneshot::channel();
        let (shutdown_tx, shutdown_rx) = oneshot::channel();
        let cb_state = TwirCallbackState {
            expected_state: state.clone(),
            tx: Arc::new(Mutex::new(Some(code_tx))),
        };
        let app = Router::new()
            .route(TWIR_UPLOAD_CALLBACK_PATH, get(handle_twir_upload_callback))
            .with_state(cb_state);

        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = shutdown_rx.await;
                })
                .await;
        });

        Ok(Self {
            authorize_url: authorize.to_string(),
            redirect_uri,
            state,
            code_verifier,
            resource_base: resource,
            http: build_http_client()?,
            code_rx,
            shutdown_tx: Some(shutdown_tx),
        })
    }

    pub async fn wait_and_exchange(
        mut self,
        timeout: Duration,
    ) -> Result<TwirUploadTokens, NetError> {
        let code = tokio::time::timeout(timeout, &mut self.code_rx)
            .await
            .map_err(|_| NetError::Timeout("Twir upload OAuth timed out".to_string()))?
            .map_err(|_| NetError::Cancelled)??;

        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }

        request_twir_upload_tokens(
            &self.http,
            &self.resource_base,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("code_verifier", &self.code_verifier),
                ("redirect_uri", &self.redirect_uri),
            ],
        )
        .await
    }
}

impl Drop for EphemeralTwirAuthFlow {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

async fn handle_twir_upload_callback(
    State(state): State<TwirCallbackState>,
    Query(params): Query<HashMap<String, String>>,
) -> Response {
    let mut slot = state.tx.lock().await;
    if params.get("state").map(String::as_str) != Some(state.expected_state.as_str())
        || slot.is_none()
    {
        return (
            StatusCode::BAD_REQUEST,
            "This Twir sign-in request is invalid or no longer active.",
        )
            .into_response();
    }
    let Some(sender) = slot.take() else {
        return (StatusCode::BAD_REQUEST, "Already consumed.").into_response();
    };

    if params.contains_key("error") {
        let _ = sender.send(Err(NetError::OAuth(
            "Twir sign-in was declined or did not complete".to_string(),
        )));
        return (
            StatusCode::BAD_REQUEST,
            "Twir sign-in did not complete. Return to TwirChat to try again.",
        )
            .into_response();
    }
    let Some(code) = params.get("code").filter(|c| !c.is_empty()) else {
        let _ = sender.send(Err(NetError::OAuth(
            "Missing code in Twir callback".to_string(),
        )));
        return (StatusCode::BAD_REQUEST, "Missing authorization code.").into_response();
    };
    let _ = sender.send(Ok(code.clone()));
    (
        StatusCode::OK,
        "Twir sign-in received. You can close this tab and return to TwirChat.",
    )
        .into_response()
}

pub async fn refresh_twir_upload_tokens(
    resource_base: Option<&str>,
    refresh_token: &str,
) -> Result<TwirUploadTokens, NetError> {
    let http = build_http_client()?;
    let resource = resource_base
        .unwrap_or(DEFAULT_TWIR_UPLOAD_RESOURCE)
        .trim_end_matches('/');
    request_twir_upload_tokens(
        &http,
        resource,
        &[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ],
    )
    .await
}

pub async fn revoke_twir_upload_token(
    resource_base: Option<&str>,
    refresh_token: &str,
) -> Result<(), NetError> {
    let http = build_http_client()?;
    let resource = resource_base
        .unwrap_or(DEFAULT_TWIR_UPLOAD_RESOURCE)
        .trim_end_matches('/');
    let url = format!("{resource}/oauth/revoke");
    let resp = http
        .post(&url)
        .form(&[
            ("client_id", TWIR_UPLOAD_CLIENT_ID),
            ("token", refresh_token),
            ("token_type_hint", "refresh_token"),
        ])
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(NetError::HttpStatus {
            status: resp.status().as_u16(),
            body: resp.text().await.unwrap_or_default(),
        });
    }
    Ok(())
}

async fn request_twir_upload_tokens(
    http: &Client,
    resource: &str,
    fields: &[(&str, &str)],
) -> Result<TwirUploadTokens, NetError> {
    let url = format!("{resource}/oauth/token");
    let mut form: Vec<(&str, &str)> =
        vec![("client_id", TWIR_UPLOAD_CLIENT_ID), ("resource", resource)];
    form.extend_from_slice(fields);
    let resp = http.post(&url).form(&form).send().await?;
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        if body.contains("invalid_grant") || body.contains("invalid_token") {
            return Err(NetError::InvalidRefreshToken {
                platform: "twir-upload".to_string(),
            });
        }
        return Err(NetError::HttpStatus {
            status: status.as_u16(),
            body,
        });
    }
    let parsed: TwirUploadTokenResponse = serde_json::from_str(&body)?;
    if !parsed.token_type.eq_ignore_ascii_case("bearer")
        || !parsed
            .scope
            .split_whitespace()
            .any(|s| s == TWIR_UPLOAD_SCOPE)
    {
        return Err(NetError::OAuth(
            "Twir returned an invalid authorization response".to_string(),
        ));
    }
    Ok(TwirUploadTokens {
        access_token: parsed.access_token,
        refresh_token: parsed.refresh_token,
        expires_at_ms: now_unix_ms() + i64::try_from(parsed.expires_in).unwrap_or(3600) * 1000,
    })
}
