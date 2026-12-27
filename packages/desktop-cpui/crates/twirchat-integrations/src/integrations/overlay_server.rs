use std::net::SocketAddr;
use std::sync::Arc;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message as AxumWsMessage, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::get;
use serde::Serialize;
use tokio::sync::{broadcast, oneshot};

use crate::assets::INTER_VARIABLE_TTF;
use crate::model::{
    NormalizedChatMessage, NormalizedEvent, OverlayAnimation, OverlayConfig, OverlayPosition,
};

const BROADCAST_CAPACITY: usize = 512;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum OverlayBroadcastFrame {
    ChatMessage {
        data: Box<OverlayChatMessagePayload>,
    },
    ChatEvent {
        data: Box<NormalizedEvent>,
    },
    DeleteMessage {
        #[serde(rename = "messageId")]
        message_id: String,
    },
    ClearUser {
        #[serde(rename = "userId")]
        user_id: String,
        username: String,
    },
    Clear,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayChatMessagePayload {
    pub message: NormalizedChatMessage,
}

#[derive(Clone)]
struct OverlayState {
    tx: broadcast::Sender<Arc<String>>,
}

/// Handle to a running local OBS Browser Overlay HTTP + WebSocket server.
pub struct OverlayServerHandle {
    pub addr: SocketAddr,
    tx: broadcast::Sender<Arc<String>>,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl OverlayServerHandle {
    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn subscriber_count(&self) -> usize {
        self.tx.receiver_count()
    }

    pub fn push_message(&self, message: NormalizedChatMessage) {
        if self.tx.receiver_count() == 0 {
            return;
        }
        let frame = OverlayBroadcastFrame::ChatMessage {
            data: Box::new(OverlayChatMessagePayload { message }),
        };
        self.broadcast(&frame);
    }

    pub fn push_event(&self, event: NormalizedEvent) {
        if self.tx.receiver_count() == 0 {
            return;
        }
        let frame = OverlayBroadcastFrame::ChatEvent {
            data: Box::new(event),
        };
        self.broadcast(&frame);
    }

    pub fn delete_message(&self, message_id: impl Into<String>) {
        if self.tx.receiver_count() == 0 {
            return;
        }
        self.broadcast(&OverlayBroadcastFrame::DeleteMessage {
            message_id: message_id.into(),
        });
    }

    pub fn clear_user(&self, user_id: impl Into<String>, username: impl Into<String>) {
        if self.tx.receiver_count() == 0 {
            return;
        }
        self.broadcast(&OverlayBroadcastFrame::ClearUser {
            user_id: user_id.into(),
            username: username.into(),
        });
    }

    pub fn clear(&self) {
        self.broadcast(&OverlayBroadcastFrame::Clear);
    }

    fn broadcast(&self, frame: &OverlayBroadcastFrame) {
        if let Ok(json) = serde_json::to_string(frame) {
            let _ = self.tx.send(Arc::new(json));
        }
    }

    pub fn build_url(&self, config: &OverlayConfig) -> String {
        build_overlay_url(self.addr.port(), config)
    }

    pub fn stop(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for OverlayServerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

/// Formats an OBS Browser Source URL encoding all `OverlayConfig` query parameters.
pub fn build_overlay_url(port: u16, config: &OverlayConfig) -> String {
    let anim = match config.animation {
        OverlayAnimation::Slide => "slide",
        OverlayAnimation::Fade => "fade",
        OverlayAnimation::None => "none",
    };
    let pos = match config.position {
        OverlayPosition::Bottom => "bottom",
        OverlayPosition::Top => "top",
    };
    format!(
        "http://127.0.0.1:{port}/?bg={}&textColor={}&fontSize={}&fontFamily={}&maxMessages={}&timeout={}&showPlatform={}&showAvatar={}&showBadges={}&animation={anim}&position={pos}",
        urlencoding::encode(&config.background),
        urlencoding::encode(&config.text_color),
        config.font_size,
        urlencoding::encode(&config.font_family),
        config.max_messages,
        config.message_timeout,
        u8::from(config.show_platform_icon),
        u8::from(config.show_avatar),
        u8::from(config.show_badges),
    )
}

/// Starts the local `axum` OBS Browser Overlay HTTP + WebSocket server bound to `127.0.0.1:{port}`.
/// Pass `port = 0` to bind an OS-assigned ephemeral port (useful for tests).
pub async fn start_overlay_server(port: u16) -> std::io::Result<OverlayServerHandle> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let addr = listener.local_addr()?;
    let (tx, _) = broadcast::channel::<Arc<String>>(BROADCAST_CAPACITY);
    let state = OverlayState { tx: tx.clone() };

    let app = Router::new()
        .route("/", get(index_or_ws))
        .route("/index.html", get(index_html))
        .route("/ws", get(ws_handler))
        .route("/fonts/InterVariable.ttf", get(inter_font_handler))
        .with_state(state);

    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async {
                let _ = shutdown_rx.await;
            })
            .await;
    });

    Ok(OverlayServerHandle {
        addr,
        tx,
        shutdown_tx: Some(shutdown_tx),
    })
}

async fn index_or_ws(
    State(state): State<OverlayState>,
    ws: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Response {
    if let Ok(upgrade) = ws {
        return upgrade.on_upgrade(move |socket| handle_ws(socket, state));
    }
    Html(OVERLAY_HTML).into_response()
}

async fn index_html() -> Html<&'static str> {
    Html(OVERLAY_HTML)
}

async fn ws_handler(State(state): State<OverlayState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

async fn inter_font_handler() -> Response {
    let mut resp = (StatusCode::OK, INTER_VARIABLE_TTF).into_response();
    resp.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("font/ttf"));
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    resp
}

async fn handle_ws(mut socket: WebSocket, state: OverlayState) {
    let mut rx = state.tx.subscribe();
    loop {
        tokio::select! {
            recv = rx.recv() => {
                match recv {
                    Ok(payload) => {
                        if socket.send(AxumWsMessage::Text((*payload).clone().into())).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            inbound = socket.recv() => {
                match inbound {
                    Some(Ok(AxumWsMessage::Close(_))) | None => break,
                    Some(Ok(AxumWsMessage::Ping(p))) => {
                        if socket.send(AxumWsMessage::Pong(p)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
        }
    }
}

const OVERLAY_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>TwirChat OBS Overlay</title>
<style>
  @font-face {
    font-family: 'Inter';
    src: url('/fonts/InterVariable.ttf') format('truetype');
    font-weight: 100 900;
    font-display: swap;
  }
  * { box-sizing: border-box; margin: 0; padding: 0; }
  html, body {
    width: 100%;
    height: 100%;
    overflow: hidden;
    background: var(--bg, transparent);
    color: var(--text-color, #ffffff);
    font-family: var(--font-family, 'Inter', sans-serif);
    font-size: var(--font-size, 14px);
    line-height: 1.45;
    -webkit-font-smoothing: antialiased;
  }
  #feed {
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    gap: 6px;
    width: 100%;
    height: 100%;
    padding: 10px 12px;
    overflow: hidden;
  }
  #feed.pos-top { justify-content: flex-start; }
  .msg {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 5px;
    padding: 5px 9px;
    border-radius: 6px;
    background: rgba(14, 14, 16, 0.55);
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.85);
    word-break: break-word;
  }
  .msg.anim-slide { animation: slideIn 180ms ease-out; }
  .msg.anim-fade { animation: fadeIn 200ms ease-out; }
  @keyframes slideIn { from { opacity: 0; transform: translateY(10px); } to { opacity: 1; transform: translateY(0); } }
  @keyframes fadeIn { from { opacity: 0; } to { opacity: 1; } }
  .avatar { width: 1.35em; height: 1.35em; border-radius: 999px; object-fit: cover; }
  .badge { height: 1.15em; width: auto; vertical-align: middle; }
  .plat { font-size: 0.72em; font-weight: 700; text-transform: uppercase; opacity: 0.85; padding: 1px 4px; border-radius: 3px; background: rgba(255,255,255,0.14); }
  .author { font-weight: 700; }
  .emote { height: 1.65em; width: auto; vertical-align: middle; }
  .event-row { font-weight: 600; background: rgba(145, 70, 255, 0.28); border-left: 3px solid #9146ff; }
</style>
</head>
<body>
<div id="feed"></div>
<script>
(function() {
  const q = new URLSearchParams(location.search);
  const bg = q.get('bg') || 'transparent';
  const textColor = q.get('textColor') || '#ffffff';
  const fontSize = Math.max(8, Math.min(72, Number(q.get('fontSize') || 14)));
  const fontFamily = q.get('fontFamily') || 'Inter, sans-serif';
  const maxMessages = Math.max(1, Math.min(200, Number(q.get('maxMessages') || 20)));
  const timeoutSec = Math.max(0, Number(q.get('timeout') || 0));
  const showPlatform = q.get('showPlatform') !== '0';
  const showAvatar = q.get('showAvatar') !== '0';
  const showBadges = q.get('showBadges') !== '0';
  const animation = q.get('animation') || 'slide';
  const position = q.get('position') || 'bottom';
  const platformsRaw = q.get('platforms');
  const allowedPlatforms = platformsRaw ? new Set(platformsRaw.split(',').map(s => s.trim().toLowerCase()).filter(Boolean)) : null;

  const root = document.documentElement;
  root.style.setProperty('--bg', bg);
  root.style.setProperty('--text-color', textColor);
  root.style.setProperty('--font-size', fontSize + 'px');
  root.style.setProperty('--font-family', fontFamily === 'inter' ? "'Inter', sans-serif" : fontFamily);

  const feed = document.getElementById('feed');
  if (position === 'top') feed.classList.add('pos-top');

  function appendRow(el) {
    if (animation === 'slide') el.classList.add('anim-slide');
    else if (animation === 'fade') el.classList.add('anim-fade');
    if (position === 'top') feed.prepend(el);
    else feed.appendChild(el);
    while (feed.children.length > maxMessages) {
      if (position === 'top') feed.lastElementChild.remove();
      else feed.firstElementChild.remove();
    }
    if (timeoutSec > 0) {
      setTimeout(() => el.remove(), timeoutSec * 1000);
    }
  }

  function renderMessage(msg) {
    const rawPlatform = String(msg.platform || '').toLowerCase();
    const rawChannelId = String(msg.channelId || '');
    const pluginPlatform = rawPlatform === 'plugin' && rawChannelId.startsWith('plugin:')
      ? rawChannelId.split('/')[0].toLowerCase()
      : '';
    if (
      allowedPlatforms &&
      !allowedPlatforms.has(rawPlatform) &&
      !(pluginPlatform && allowedPlatforms.has(pluginPlatform))
    ) return;
    const row = document.createElement('div');
    row.className = 'msg';
    if (msg.id) row.dataset.msgId = String(msg.id);
    if (msg.author && msg.author.id) row.dataset.authorId = String(msg.author.id).toLowerCase();
    if (msg.author && msg.author.username) row.dataset.authorLogin = String(msg.author.username).toLowerCase();
    if (showPlatform && msg.platform) {
      const p = document.createElement('span');
      p.className = 'plat';
      p.textContent = pluginPlatform ? (pluginPlatform.split(':')[1] || msg.platform) : msg.platform;
      row.appendChild(p);
    }
    if (showAvatar && msg.author && msg.author.avatarUrl) {
      const av = document.createElement('img');
      av.className = 'avatar';
      av.src = msg.author.avatarUrl;
      row.appendChild(av);
    }
    if (showBadges && msg.author && Array.isArray(msg.author.badges)) {
      for (const b of msg.author.badges) {
        if (!b.imageUrl) continue;
        const img = document.createElement('img');
        img.className = 'badge';
        img.src = b.imageUrl;
        img.alt = b.text || '';
        row.appendChild(img);
      }
    }
    const author = document.createElement('span');
    author.className = 'author';
    author.textContent = ((msg.author && msg.author.displayName) || 'User') + ':';
    if (msg.author && msg.author.color) author.style.color = msg.author.color;
    row.appendChild(author);

    const text = String(msg.text || '');
    const chars = Array.from(text);
    const spans = [];
    if (Array.isArray(msg.emotes)) {
      for (const e of msg.emotes) {
        if (!Array.isArray(e.positions)) continue;
        for (const pos of e.positions) spans.push({ start: pos.start, end: pos.end, emote: e });
      }
    }
    spans.sort((a, b) => a.start - b.start);
    let cursor = 0;
    for (const s of spans) {
      if (s.start < cursor || s.start >= chars.length) continue;
      if (s.start > cursor) {
        const span = document.createElement('span');
        span.textContent = chars.slice(cursor, s.start).join('');
        row.appendChild(span);
      }
      const img = document.createElement('img');
      img.className = 'emote';
      img.src = s.emote.imageUrl;
      img.alt = s.emote.name || '';
      row.appendChild(img);
      cursor = Math.min(chars.length, s.end + 1);
    }
    if (cursor < chars.length) {
      const span = document.createElement('span');
      span.textContent = chars.slice(cursor).join('');
      row.appendChild(span);
    }
    appendRow(row);
  }

  function renderEvent(ev) {
    if (allowedPlatforms && !allowedPlatforms.has(String(ev.platform || '').toLowerCase())) return;
    const row = document.createElement('div');
    row.className = 'msg event-row';
    const user = (ev.user && ev.user.displayName) || 'Someone';
    row.textContent = user + ' — ' + String(ev.type || 'event');
    appendRow(row);
  }

  function connect() {
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const ws = new WebSocket(proto + '//' + location.host + '/ws');
    ws.onmessage = (ev) => {
      try {
        const frame = JSON.parse(ev.data);
        if (frame.type === 'chat_message' && frame.data && frame.data.message) renderMessage(frame.data.message);
        else if (frame.type === 'chat_event' && frame.data) renderEvent(frame.data);
        else if (frame.type === 'delete_message' && frame.messageId) {
          for (const el of feed.querySelectorAll('.msg')) {
            if (el.dataset.msgId === String(frame.messageId)) el.remove();
          }
        } else if (frame.type === 'clear_user') {
          const uid = String(frame.userId || '').toLowerCase();
          const uname = String(frame.username || '').toLowerCase();
          for (const el of feed.querySelectorAll('.msg')) {
            if ((uid && el.dataset.authorId === uid) || (uname && el.dataset.authorLogin === uname)) el.remove();
          }
        } else if (frame.type === 'clear') feed.innerHTML = '';
      } catch (_) {}
    };
    ws.onclose = () => setTimeout(connect, 2000);
  }
  connect();
})();
</script>
</body>
</html>
"#;
