use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use cpui::Waker;
use futures_util::StreamExt;
use image::imageops::FilterType;

use crate::model::{
    ChatBadge, NotificationPreferences, Platform, StreamerMode, StreamerModeSettings,
};

use super::system::{SystemIntegrationError, play_notification_sound, validate_external_url};

pub const NOTIFICATION_CHANNEL_COOLDOWN: Duration = Duration::from_millis(1_500);
pub const NOTIFICATION_APP_NAME: &str = "TwirChat";
pub const NOTIFICATION_DESKTOP_ENTRY: &str = "dev.twirchat.app";
pub const NOTIFICATION_DEFAULT_ACTION: &str = "default";
pub const NOTIFICATION_DEFAULT_ACTION_LABEL: &str = "Open chat";
pub const NOTIFICATION_CATEGORY_IM: &str = "im.received";
pub const NOTIFICATION_AVATAR_SIZE_PX: u32 = 128;

const MAX_NOTIFICATION_AVATAR_BYTES: usize = 2 * 1024 * 1024;
const MAX_NOTIFICATION_AVATAR_CACHE: usize = 48;
const NOTIFICATION_AVATAR_FETCH_TIMEOUT: Duration = Duration::from_millis(2_500);
const MAX_TRACKED_NOTIFICATIONS: usize = 256;
const MAX_PENDING_NOTIFICATION_ACTIONS: usize = 32;
const MAX_NOTIFICATION_SUMMARY_CHARS: usize = 200;
const MAX_NOTIFICATION_BODY_CHARS: usize = 2_000;

/// Straight RGBA8 pixel buffer suitable for Freedesktop `image-data` notification hints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationImage {
    pub width: u32,
    pub height: u32,
    /// Straight RGBA8 pixels (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

/// Target chat location associated with a dispatched desktop notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationTarget {
    pub platform: Platform,
    pub channel_id: String,
    pub message_id: Option<String>,
}

/// User click action received from the OS notification center.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationAction {
    pub platform: Platform,
    pub channel_id: String,
    pub message_id: Option<String>,
    pub activation_token: Option<String>,
}

#[derive(Debug, Clone)]
pub struct NotificationContext<'a> {
    pub platform: Platform,
    pub channel_id: &'a str,
    pub message_id: Option<&'a str>,
    pub author_name: &'a str,
    pub author_badges: &'a [ChatBadge],
    pub title: &'a str,
    pub body: &'a str,
    pub icon_path: Option<&'a Path>,
    pub icon_image: Option<&'a NotificationImage>,
    pub window_focused: bool,
    pub streamer_mode_active: bool,
    pub is_mention: bool,
    pub play_sound: bool,
}

// ============================================================
// Global Click Action Queue & UI Waker
// ============================================================

fn notification_action_queue() -> &'static Mutex<VecDeque<NotificationAction>> {
    static QUEUE: OnceLock<Mutex<VecDeque<NotificationAction>>> = OnceLock::new();
    QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn notification_waker_slot() -> &'static Mutex<Option<Waker>> {
    static WAKER: OnceLock<Mutex<Option<Waker>>> = OnceLock::new();
    WAKER.get_or_init(|| Mutex::new(None))
}

fn wake_ui_for_notification() {
    let waker = notification_waker_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    if let Some(waker) = waker {
        waker.wake();
    }
}

/// Registers (or clears) the UI event-loop [`Waker`] notified when a desktop notification is clicked.
pub fn set_notification_waker(waker: Option<Waker>) {
    *notification_waker_slot()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = waker;
}

/// Enqueues a [`NotificationAction`] into the bounded click queue and wakes the UI event loop.
pub fn enqueue_notification_action(action: NotificationAction) -> bool {
    let mut queue = notification_action_queue()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    while queue.len() >= MAX_PENDING_NOTIFICATION_ACTIONS {
        queue.pop_front();
    }
    queue.push_back(action);
    drop(queue);
    wake_ui_for_notification();
    true
}

/// Drains all pending notification click actions in FIFO order.
pub fn drain_notification_actions() -> Vec<NotificationAction> {
    let mut queue = notification_action_queue()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    queue.drain(..).collect()
}

/// Clears any pending notification click actions (useful for test isolation).
pub fn clear_notification_actions() {
    notification_action_queue()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}

// ============================================================
// Bounded Pending Notification Registry
// ============================================================

#[derive(Debug, Clone)]
struct PendingNotificationEntry {
    target: NotificationTarget,
    activation_token: Option<String>,
}

/// Maps live OS notification IDs to their chat targets and single-use XDG activation tokens.
///
/// Bounded to `MAX_TRACKED_NOTIFICATIONS` entries with FIFO eviction so memory stays bounded even
/// if a notification daemon never emits `NotificationClosed`.
#[derive(Debug, Default)]
pub struct PendingNotificationRegistry {
    entries: HashMap<u32, PendingNotificationEntry>,
    order: VecDeque<u32>,
}

impl PendingNotificationRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn register(&mut self, id: u32, target: NotificationTarget) {
        if id == 0 {
            return;
        }
        if self.entries.contains_key(&id) {
            self.order.retain(|&existing| existing != id);
        } else {
            while self.entries.len() >= MAX_TRACKED_NOTIFICATIONS {
                let Some(oldest) = self.order.pop_front() else {
                    break;
                };
                self.entries.remove(&oldest);
            }
        }
        self.order.push_back(id);
        self.entries.insert(
            id,
            PendingNotificationEntry {
                target,
                activation_token: None,
            },
        );
    }

    pub fn record_activation_token(&mut self, id: u32, token: &str) {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(entry) = self.entries.get_mut(&id) {
            entry.activation_token = Some(trimmed.to_string());
        }
    }

    pub fn invoke_action(&mut self, id: u32, action_key: &str) -> Option<NotificationAction> {
        if action_key != NOTIFICATION_DEFAULT_ACTION {
            return None;
        }
        let entry = self.entries.get_mut(&id)?;
        let activation_token = entry.activation_token.take();
        Some(NotificationAction {
            platform: entry.target.platform,
            channel_id: entry.target.channel_id.clone(),
            message_id: entry.target.message_id.clone(),
            activation_token,
        })
    }

    pub fn close(&mut self, id: u32) -> bool {
        let removed = self.entries.remove(&id).is_some();
        if removed {
            self.order.retain(|&existing| existing != id);
        }
        removed
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }
}

// ============================================================
// Formatting & Avatar Image Decoding / Bounded LRU Cache
// ============================================================

/// Sanitizes a notification summary (plain text, single line, capped length).
pub fn sanitize_notification_summary(input: &str) -> String {
    let mut out = String::with_capacity(input.len().min(MAX_NOTIFICATION_SUMMARY_CHARS));
    for ch in input.chars().take(MAX_NOTIFICATION_SUMMARY_CHARS) {
        match ch {
            '\r' | '\n' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Formats a notification body (normalizes newlines, drops control chars, caps length, and
/// XML-escapes `&`, `<`, `>` when the daemon parses Freedesktop `body-markup`).
pub fn format_notification_body(input: &str, escape_markup: bool) -> String {
    let normalized = input.replace("\r\n", "\n");
    let mut out = String::with_capacity(normalized.len().min(MAX_NOTIFICATION_BODY_CHARS));
    for ch in normalized.chars().take(MAX_NOTIFICATION_BODY_CHARS) {
        let ch = if ch == '\r' { '\n' } else { ch };
        if ch.is_control() && ch != '\n' && ch != '\t' {
            continue;
        }
        if escape_markup {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                other => out.push(other),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Decodes a raster avatar image (PNG/JPEG/GIF/WebP) into a square straight-RGBA8
/// [`NotificationImage`] sized for OS notification daemons.
pub fn decode_notification_image(bytes: &[u8], target_size: u32) -> Option<NotificationImage> {
    if bytes.is_empty() || bytes.len() > MAX_NOTIFICATION_AVATAR_BYTES {
        return None;
    }
    let size = target_size.clamp(16, 256);
    let img = image::load_from_memory(bytes).ok()?;
    let rgba = img
        .resize_to_fill(size, size, FilterType::Lanczos3)
        .to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(NotificationImage {
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

#[derive(Default)]
struct NotificationAvatarCacheInner {
    entries: HashMap<String, NotificationImage>,
    order: VecDeque<String>,
}

impl NotificationAvatarCacheInner {
    fn get(&mut self, url: &str) -> Option<NotificationImage> {
        let image = self.entries.get(url).cloned()?;
        self.order.retain(|existing| existing != url);
        self.order.push_back(url.to_string());
        Some(image)
    }

    fn insert(&mut self, url: String, image: NotificationImage) {
        if self.entries.contains_key(&url) {
            self.order.retain(|existing| existing != &url);
        } else {
            while self.entries.len() >= MAX_NOTIFICATION_AVATAR_CACHE {
                let Some(oldest) = self.order.pop_front() else {
                    break;
                };
                self.entries.remove(&oldest);
            }
        }
        self.order.push_back(url.clone());
        self.entries.insert(url, image);
    }
}

#[derive(Clone, Default)]
struct NotificationAvatarCache {
    inner: Arc<Mutex<NotificationAvatarCacheInner>>,
}

impl NotificationAvatarCache {
    fn get(&self, url: &str) -> Option<NotificationImage> {
        self.inner.lock().ok().and_then(|mut guard| guard.get(url))
    }

    fn insert(&self, url: String, image: NotificationImage) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.insert(url, image);
        }
    }

    async fn fetch(&self, avatar_url: &str) -> Option<NotificationImage> {
        let parsed = validate_external_url(avatar_url).ok()?;
        let cache_key = parsed.as_str().to_string();
        if let Some(cached) = self.get(&cache_key) {
            return Some(cached);
        }

        let response = crate::net::http::shared_http_client()
            .get(parsed)
            .timeout(NOTIFICATION_AVATAR_FETCH_TIMEOUT)
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        if response
            .content_length()
            .is_some_and(|len| len > MAX_NOTIFICATION_AVATAR_BYTES as u64)
        {
            return None;
        }

        let mut bytes = Vec::with_capacity(
            response
                .content_length()
                .and_then(|len| usize::try_from(len).ok())
                .map_or(16 * 1024, |len| len.min(MAX_NOTIFICATION_AVATAR_BYTES)),
        );
        let mut stream = response.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.ok()?;
            if bytes.len().saturating_add(chunk.len()) > MAX_NOTIFICATION_AVATAR_BYTES {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }

        let decoded = tokio::task::spawn_blocking(move || {
            decode_notification_image(&bytes, NOTIFICATION_AVATAR_SIZE_PX)
        })
        .await
        .ok()
        .flatten()?;

        self.insert(cache_key, decoded.clone());
        Some(decoded)
    }
}

// ============================================================
// Linux Freedesktop D-Bus Notifications Client (swaync / spec 1.2)
// ============================================================

#[cfg(target_os = "linux")]
mod linux_dbus {
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::{Arc, Mutex as StdMutex, Weak};
    use std::time::Duration;

    use futures_util::StreamExt;
    use tokio::sync::Mutex as AsyncMutex;
    use zbus::zvariant::{StructureBuilder, Value};

    use super::{
        NOTIFICATION_APP_NAME, NOTIFICATION_CATEGORY_IM, NOTIFICATION_DEFAULT_ACTION,
        NOTIFICATION_DEFAULT_ACTION_LABEL, NOTIFICATION_DESKTOP_ENTRY, NotificationImage,
        NotificationTarget, PendingNotificationRegistry, enqueue_notification_action,
        format_notification_body, sanitize_notification_summary,
    };
    use crate::integrations::system::SystemIntegrationError;
    use crate::integrations::tray::linux_session_bus_configured;

    const FREEDESKTOP_NOTIFICATIONS_SERVICE: &str = "org.freedesktop.Notifications";
    const FREEDESKTOP_NOTIFICATIONS_PATH: &str = "/org/freedesktop/Notifications";
    const FREEDESKTOP_NOTIFICATIONS_IFACE: &str = "org.freedesktop.Notifications";
    const DBUS_CALL_TIMEOUT: Duration = Duration::from_secs(3);

    /// Serializes a [`NotificationImage`] into the Freedesktop Spec 1.2 `image-data` hint struct
    /// with wire signature `(iiibiiay)`.
    pub fn build_freedesktop_image_data_value(image: &NotificationImage) -> Option<Value<'static>> {
        let width = i32::try_from(image.width).ok()?;
        let height = i32::try_from(image.height).ok()?;
        if width <= 0 || height <= 0 {
            return None;
        }
        let rowstride = width.checked_mul(4)?;
        let expected_len = usize::try_from(rowstride)
            .ok()?
            .checked_mul(usize::try_from(height).ok()?)?;
        if image.rgba.len() != expected_len {
            return None;
        }
        let structure = StructureBuilder::new()
            .add_field(width)
            .add_field(height)
            .add_field(rowstride)
            .add_field(true)
            .add_field(8_i32)
            .add_field(4_i32)
            .add_field(image.rgba.clone())
            .build()
            .ok()?;
        Some(Value::Structure(structure))
    }

    struct LinuxNotificationSession {
        connection: zbus::Connection,
        supports_body_markup: bool,
        supports_actions: bool,
        listener_task: tokio::task::JoinHandle<()>,
    }

    impl Drop for LinuxNotificationSession {
        fn drop(&mut self) {
            self.listener_task.abort();
        }
    }

    struct LinuxNotificationClientInner {
        session: AsyncMutex<Option<LinuxNotificationSession>>,
        registry: StdMutex<PendingNotificationRegistry>,
    }

    #[derive(Clone)]
    pub struct LinuxNotificationClient {
        inner: Arc<LinuxNotificationClientInner>,
    }

    impl Default for LinuxNotificationClient {
        fn default() -> Self {
            Self::new()
        }
    }

    impl LinuxNotificationClient {
        pub fn new() -> Self {
            Self {
                inner: Arc::new(LinuxNotificationClientInner {
                    session: AsyncMutex::new(None),
                    registry: StdMutex::new(PendingNotificationRegistry::new()),
                }),
            }
        }

        async fn ensure_session(
            &self,
        ) -> Result<(zbus::Connection, bool, bool), SystemIntegrationError> {
            let mut guard = self.inner.session.lock().await;
            if let Some(existing) = guard.as_ref()
                && !existing.listener_task.is_finished()
            {
                return Ok((
                    existing.connection.clone(),
                    existing.supports_body_markup,
                    existing.supports_actions,
                ));
            }
            // Drop any dead session and clear stale IDs before establishing a fresh one.
            *guard = None;
            if let Ok(mut reg) = self.inner.registry.lock() {
                reg.clear();
            }

            let dbus_addr = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok();
            let xdg_runtime = std::env::var("XDG_RUNTIME_DIR").ok();
            if !linux_session_bus_configured(dbus_addr.as_deref(), xdg_runtime.as_deref()) {
                return Err(SystemIntegrationError::HelperUnavailable);
            }

            let connection = tokio::time::timeout(DBUS_CALL_TIMEOUT, zbus::Connection::session())
                .await
                .map_err(|_| SystemIntegrationError::HelperUnavailable)?
                .map_err(|err| {
                    tracing::debug!(error = %err, "Failed to connect to Linux session D-Bus");
                    SystemIntegrationError::HelperUnavailable
                })?;

            let (supports_body_markup, supports_actions) = query_capabilities(&connection).await;

            let rule = zbus::MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface(FREEDESKTOP_NOTIFICATIONS_IFACE)
                .map_err(|_| SystemIntegrationError::HelperUnavailable)?
                .path(FREEDESKTOP_NOTIFICATIONS_PATH)
                .map_err(|_| SystemIntegrationError::HelperUnavailable)?
                .build();

            let stream = tokio::time::timeout(
                DBUS_CALL_TIMEOUT,
                zbus::MessageStream::for_match_rule(rule, &connection, Some(64)),
            )
            .await
            .map_err(|_| SystemIntegrationError::HelperUnavailable)?
            .map_err(|err| {
                tracing::debug!(error = %err, "Failed to subscribe to notification D-Bus signals");
                SystemIntegrationError::HelperUnavailable
            })?;

            let weak_inner = Arc::downgrade(&self.inner);
            let listener_task = tokio::spawn(run_signal_listener(stream, weak_inner));

            let conn_clone = connection.clone();
            *guard = Some(LinuxNotificationSession {
                connection,
                supports_body_markup,
                supports_actions,
                listener_task,
            });
            Ok((conn_clone, supports_body_markup, supports_actions))
        }

        async fn reset_session(&self) {
            let mut guard = self.inner.session.lock().await;
            *guard = None;
            if let Ok(mut reg) = self.inner.registry.lock() {
                reg.clear();
            }
        }

        pub async fn notify(
            &self,
            title: &str,
            body: &str,
            icon_path: Option<&Path>,
            icon_image: Option<&NotificationImage>,
            target: Option<NotificationTarget>,
        ) -> Result<u32, SystemIntegrationError> {
            for attempt in 0..2 {
                let (connection, supports_body_markup, supports_actions) =
                    self.ensure_session().await?;

                match call_notify(
                    &connection,
                    title,
                    body,
                    icon_path,
                    icon_image,
                    supports_body_markup,
                    supports_actions && target.is_some(),
                )
                .await
                {
                    Ok(notification_id) => {
                        if let Some(target) = target
                            && let Ok(mut reg) = self.inner.registry.lock()
                        {
                            reg.register(notification_id, target);
                        }
                        return Ok(notification_id);
                    }
                    Err(err) if attempt == 0 => {
                        tracing::debug!(
                            error = %err,
                            "D-Bus Notify failed; resetting session and retrying once"
                        );
                        self.reset_session().await;
                    }
                    Err(err) => {
                        tracing::warn!(error = %err, "Failed to send Freedesktop notification");
                        return Err(SystemIntegrationError::HelperUnavailable);
                    }
                }
            }
            Err(SystemIntegrationError::HelperUnavailable)
        }
    }

    async fn query_capabilities(connection: &zbus::Connection) -> (bool, bool) {
        let reply = tokio::time::timeout(
            DBUS_CALL_TIMEOUT,
            connection.call_method(
                Some(FREEDESKTOP_NOTIFICATIONS_SERVICE),
                FREEDESKTOP_NOTIFICATIONS_PATH,
                Some(FREEDESKTOP_NOTIFICATIONS_IFACE),
                "GetCapabilities",
                &(),
            ),
        )
        .await;

        let Ok(Ok(msg)) = reply else {
            return (false, true);
        };
        let Ok(caps) = msg.body().deserialize::<Vec<String>>() else {
            return (false, true);
        };
        let supports_body_markup = caps.iter().any(|cap| cap == "body-markup");
        let supports_actions = caps.iter().any(|cap| cap == "actions");
        (supports_body_markup, supports_actions)
    }

    async fn call_notify(
        connection: &zbus::Connection,
        title: &str,
        body: &str,
        icon_path: Option<&Path>,
        icon_image: Option<&NotificationImage>,
        supports_body_markup: bool,
        include_default_action: bool,
    ) -> Result<u32, zbus::Error> {
        let summary = sanitize_notification_summary(title);
        let formatted_body = format_notification_body(body, supports_body_markup);

        let actions: &[&str] = if include_default_action {
            &[
                NOTIFICATION_DEFAULT_ACTION,
                NOTIFICATION_DEFAULT_ACTION_LABEL,
            ]
        } else {
            &[]
        };

        let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
        hints.insert("desktop-entry", Value::from(NOTIFICATION_DESKTOP_ENTRY));
        hints.insert("category", Value::from(NOTIFICATION_CATEGORY_IM));
        hints.insert("suppress-sound", Value::from(true));

        if let Some(image) = icon_image
            && let Some(image_data) = build_freedesktop_image_data_value(image)
        {
            hints.insert("image-data", image_data);
        } else if let Some(path) = icon_path
            && path.exists()
            && let Some(path_str) = path.to_str()
        {
            hints.insert("image-path", Value::from(path_str));
        }

        let reply = tokio::time::timeout(
            DBUS_CALL_TIMEOUT,
            connection.call_method(
                Some(FREEDESKTOP_NOTIFICATIONS_SERVICE),
                FREEDESKTOP_NOTIFICATIONS_PATH,
                Some(FREEDESKTOP_NOTIFICATIONS_IFACE),
                "Notify",
                &(
                    NOTIFICATION_APP_NAME,
                    0_u32,
                    NOTIFICATION_DESKTOP_ENTRY,
                    summary.as_str(),
                    formatted_body.as_str(),
                    actions,
                    hints,
                    -1_i32,
                ),
            ),
        )
        .await
        .map_err(|_| zbus::Error::Failure("D-Bus Notify call timed out".to_string()))??;

        reply.body().deserialize::<u32>()
    }

    async fn run_signal_listener(
        mut stream: zbus::MessageStream,
        weak_inner: Weak<LinuxNotificationClientInner>,
    ) {
        while let Some(item) = stream.next().await {
            let Ok(msg) = item else {
                break;
            };
            let Some(inner) = weak_inner.upgrade() else {
                break;
            };

            let member = msg.header().member().map(|m| m.as_str().to_string());
            match member.as_deref() {
                Some("ActivationToken") => {
                    if let Ok((id, token)) = msg.body().deserialize::<(u32, String)>()
                        && let Ok(mut reg) = inner.registry.lock()
                    {
                        reg.record_activation_token(id, &token);
                    }
                }
                Some("ActionInvoked") => {
                    if let Ok((id, action_key)) = msg.body().deserialize::<(u32, String)>() {
                        let action = inner
                            .registry
                            .lock()
                            .ok()
                            .and_then(|mut reg| reg.invoke_action(id, &action_key));
                        if let Some(action) = action {
                            enqueue_notification_action(action);
                        }
                    }
                }
                Some("NotificationClosed") => {
                    if let Ok((id, _reason)) = msg.body().deserialize::<(u32, u32)>()
                        && let Ok(mut reg) = inner.registry.lock()
                    {
                        reg.close(id);
                    }
                }
                _ => {}
            }
        }

        if let Some(inner) = weak_inner.upgrade()
            && let Ok(mut reg) = inner.registry.lock()
        {
            reg.clear();
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux_dbus::build_freedesktop_image_data_value;

// ============================================================
// Notification Dispatcher
// ============================================================

/// Stateful desktop notification dispatcher enforcing:
/// - 1.5s per-channel cooldown
/// - bot badge exclusion, excluded users, muted channels
/// - background-only & Streamer Mode filtering
/// - Linux Freedesktop D-Bus `org.freedesktop.Notifications` (swaync/dunst/mako/GNOME/KDE) with
///   user avatar `image-data` and click-to-open-chat (`ActionInvoked` + `ActivationToken`)
/// - macOS `osascript` / Windows WinRT Toast + native audio alerts
#[derive(Clone, Default)]
pub struct NotificationDispatcher {
    last_sent_by_channel: Arc<Mutex<HashMap<String, Instant>>>,
    avatar_cache: NotificationAvatarCache,
    #[cfg(target_os = "linux")]
    linux_client: linux_dbus::LinuxNotificationClient,
}

impl NotificationDispatcher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates all filters & cooldowns without spawning external processes or D-Bus calls.
    pub fn should_dispatch(
        &self,
        ctx: &NotificationContext<'_>,
        prefs: &NotificationPreferences,
        streamer: &StreamerModeSettings,
        now: Instant,
    ) -> bool {
        if !self.passes_filters(ctx, prefs, streamer) {
            return false;
        }
        let chan_key = format!(
            "{}:{}",
            ctx.platform.as_str(),
            ctx.platform.normalize_channel_id(ctx.channel_id)
        );
        if let Ok(guard) = self.last_sent_by_channel.lock()
            && let Some(&prev) = guard.get(&chan_key)
            && now.saturating_duration_since(prev) < NOTIFICATION_CHANNEL_COOLDOWN
        {
            return false;
        }
        true
    }

    fn passes_filters(
        &self,
        ctx: &NotificationContext<'_>,
        prefs: &NotificationPreferences,
        streamer: &StreamerModeSettings,
    ) -> bool {
        if !prefs.enabled {
            return false;
        }
        if ctx.is_mention && !prefs.mentions_enabled {
            return false;
        }
        if prefs.background_only && ctx.window_focused {
            return false;
        }

        let effective_streamer_mode = match streamer.mode {
            StreamerMode::On => true,
            StreamerMode::Off => false,
            StreamerMode::Auto => ctx.streamer_mode_active,
        };
        if effective_streamer_mode && ctx.is_mention && streamer.mute_mentions {
            return false;
        }

        let norm_channel = ctx.platform.normalize_channel_id(ctx.channel_id);
        let chan_key = format!("{}:{norm_channel}", ctx.platform.as_str());
        if prefs.muted_channels.iter().any(|m| {
            let trimmed = m.trim().to_ascii_lowercase();
            trimmed == chan_key || trimmed == norm_channel
        }) {
            return false;
        }

        let author_low = ctx.author_name.trim().to_ascii_lowercase();
        if prefs
            .excluded_users
            .iter()
            .any(|u| u.trim().eq_ignore_ascii_case(&author_low))
        {
            return false;
        }

        if prefs.exclude_bot_badges
            && ctx.author_badges.iter().any(|b| {
                let ty = b.badge_type.to_ascii_lowercase();
                ty == "bot" || ty == "bot-badge"
            })
        {
            return false;
        }

        true
    }

    /// Atomically checks filters + per-channel cooldown and claims the dispatch slot when allowed.
    ///
    /// Callers can run this before resolving/fetching user avatars so suppressed notifications
    /// incur zero network or image-decode work.
    pub fn try_claim_dispatch(
        &self,
        ctx: &NotificationContext<'_>,
        prefs: &NotificationPreferences,
        streamer: &StreamerModeSettings,
    ) -> bool {
        if !self.passes_filters(ctx, prefs, streamer) {
            return false;
        }
        let now = Instant::now();
        let chan_key = format!(
            "{}:{}",
            ctx.platform.as_str(),
            ctx.platform.normalize_channel_id(ctx.channel_id)
        );
        let Ok(mut guard) = self.last_sent_by_channel.lock() else {
            return false;
        };
        if let Some(&prev) = guard.get(&chan_key)
            && now.saturating_duration_since(prev) < NOTIFICATION_CHANNEL_COOLDOWN
        {
            return false;
        }
        if guard.len() >= 256 {
            guard.retain(|_, ts| now.saturating_duration_since(*ts) < Duration::from_secs(60));
        }
        guard.insert(chan_key, now);
        true
    }

    /// Marks a channel as having just dispatched a notification (starts the 1.5s cooldown).
    pub fn record_dispatch(&self, platform: Platform, channel_id: &str, now: Instant) {
        let chan_key = format!(
            "{}:{}",
            platform.as_str(),
            platform.normalize_channel_id(channel_id)
        );
        if let Ok(mut guard) = self.last_sent_by_channel.lock() {
            if guard.len() >= 256 {
                guard.retain(|_, ts| now.saturating_duration_since(*ts) < Duration::from_secs(60));
            }
            guard.insert(chan_key, now);
        }
    }

    /// Downloads (or returns from the bounded LRU cache) and decodes a user's avatar for a desktop
    /// notification. Returns `None` on invalid URL, timeout, oversized payload, or decode failure.
    pub async fn fetch_notification_avatar(&self, avatar_url: &str) -> Option<NotificationImage> {
        self.avatar_cache.fetch(avatar_url).await
    }

    /// Dispatches a desktop notification and/or audio alert if allowed by rules and cooldowns.
    pub async fn dispatch(
        &self,
        ctx: &NotificationContext<'_>,
        prefs: &NotificationPreferences,
        streamer: &StreamerModeSettings,
    ) -> Result<bool, SystemIntegrationError> {
        if !self.try_claim_dispatch(ctx, prefs, streamer) {
            return Ok(false);
        }
        self.dispatch_claimed(ctx, prefs).await?;
        Ok(true)
    }

    /// Sends the desktop notification and/or audio alert for a dispatch slot already claimed via
    /// [`Self::try_claim_dispatch`].
    pub async fn dispatch_claimed(
        &self,
        ctx: &NotificationContext<'_>,
        prefs: &NotificationPreferences,
    ) -> Result<(), SystemIntegrationError> {
        if prefs.desktop_enabled {
            let target = NotificationTarget {
                platform: ctx.platform,
                channel_id: ctx.platform.normalize_channel_id(ctx.channel_id),
                message_id: ctx.message_id.map(str::to_string),
            };
            self.send_desktop_notification(
                ctx.title,
                ctx.body,
                ctx.icon_path,
                ctx.icon_image,
                Some(target),
            )
            .await?;
        }
        if prefs.sound_enabled && ctx.play_sound {
            let sound_path = prefs.sound_path.as_deref().filter(|s| !s.trim().is_empty());
            let _ = play_notification_sound(sound_path).await;
        }
        Ok(())
    }

    /// Sends a native OS desktop notification, attaching `icon_image` / `target` when supported.
    pub async fn send_desktop_notification(
        &self,
        title: &str,
        body: &str,
        icon_path: Option<&Path>,
        icon_image: Option<&NotificationImage>,
        target: Option<NotificationTarget>,
    ) -> Result<(), SystemIntegrationError> {
        #[cfg(target_os = "linux")]
        {
            self.linux_client
                .notify(title, body, icon_path, icon_image, target)
                .await
                .map(|_| ())
        }

        #[cfg(not(target_os = "linux"))]
        {
            let _ = (icon_image, target);
            let title = sanitize_notification_summary(title);
            let body = format_notification_body(body, false);
            send_desktop_notification(&title, &body, icon_path).await
        }
    }
}

/// Sends a one-shot OS desktop notification without click-action tracking.
#[cfg(target_os = "linux")]
pub async fn send_desktop_notification(
    title: &str,
    body: &str,
    icon_path: Option<&Path>,
) -> Result<(), SystemIntegrationError> {
    let client = linux_dbus::LinuxNotificationClient::new();
    client
        .notify(title, body, icon_path, None, None)
        .await
        .map(|_| ())
}

#[cfg(target_os = "macos")]
pub async fn send_desktop_notification(
    title: &str,
    body: &str,
    _icon_path: Option<&Path>,
) -> Result<(), SystemIntegrationError> {
    use std::process::Stdio;
    use tokio::process::Command;

    let escaped_title = super::system::escape_applescript_string(title);
    let escaped_body = super::system::escape_applescript_string(body);
    let script = format!("display notification \"{escaped_body}\" with title \"{escaped_title}\"");
    let status = Command::new("osascript")
        .arg("-e")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map_err(|e| SystemIntegrationError::SpawnFailed {
            command: "osascript".to_string(),
            error: e.to_string(),
        })?;
    if !status.success() {
        return Err(SystemIntegrationError::HelperUnavailable);
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub async fn send_desktop_notification(
    title: &str,
    body: &str,
    _icon_path: Option<&Path>,
) -> Result<(), SystemIntegrationError> {
    use std::process::Stdio;
    use tokio::process::Command;

    // Pass title/body via environment variables and XML-escape inside PowerShell so arbitrary
    // chat text can never inject script commands.
    let ps_script = concat!(
        "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; ",
        "[Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime] > $null; ",
        "$t = [System.Security.SecurityElement]::Escape($env:TWIRCHAT_NOTIFY_TITLE); ",
        "$b = [System.Security.SecurityElement]::Escape($env:TWIRCHAT_NOTIFY_BODY); ",
        "$xml = New-Object Windows.Data.Xml.Dom.XmlDocument; ",
        "$xml.LoadXml(\"<toast><visual><binding template='ToastText02'><text id='1'>$t</text><text id='2'>$b</text></binding></visual><audio silent='true'/></toast>\"); ",
        "$toast = [Windows.UI.Notifications.ToastNotification]::new($xml); ",
        "$notifier = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('velopack.dev.twirchat.app'); ",
        "$notifier.Show($toast);"
    );

    let mut cmd = Command::new("powershell.exe");
    super::system::configure_background_command(&mut cmd);
    let status = cmd
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            ps_script,
        ])
        .env("TWIRCHAT_NOTIFY_TITLE", title)
        .env("TWIRCHAT_NOTIFY_BODY", body)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map_err(|e| SystemIntegrationError::SpawnFailed {
            command: "powershell.exe".to_string(),
            error: e.to_string(),
        })?;
    if !status.success() {
        return Err(SystemIntegrationError::HelperUnavailable);
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
pub async fn send_desktop_notification(
    _title: &str,
    _body: &str,
    _icon_path: Option<&Path>,
) -> Result<(), SystemIntegrationError> {
    Err(SystemIntegrationError::HelperUnavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_summary_and_escape_markup_preserve_chat_text() {
        assert_eq!(
            sanitize_notification_summary("alice\nin #forsen\r\t!"),
            "alice in #forsen !"
        );
        assert_eq!(
            format_notification_body("hey @satont <3 & <b>hi</b>\r\nnext", true),
            "hey @satont &lt;3 &amp; &lt;b&gt;hi&lt;/b&gt;\nnext"
        );
        assert_eq!(
            format_notification_body("hey @satont <3 & hi", false),
            "hey @satont <3 & hi"
        );
    }

    #[test]
    fn pending_registry_pairs_activation_token_with_default_action_and_cleans_up() {
        let mut reg = PendingNotificationRegistry::new();
        reg.register(
            42,
            NotificationTarget {
                platform: Platform::Twitch,
                channel_id: "forsen".to_string(),
                message_id: Some("msg-1".to_string()),
            },
        );
        // Unknown IDs (from other apps on the bus) are ignored.
        reg.record_activation_token(99, "other-app-token");
        assert!(reg.invoke_action(99, NOTIFICATION_DEFAULT_ACTION).is_none());

        // Non-default action keys are ignored.
        assert!(reg.invoke_action(42, "dismiss").is_none());

        // ActivationToken emitted right before ActionInvoked is consumed once.
        reg.record_activation_token(42, "xdg-token-abc");
        let action = reg
            .invoke_action(42, NOTIFICATION_DEFAULT_ACTION)
            .expect("registered default action should resolve");
        assert_eq!(action.platform, Platform::Twitch);
        assert_eq!(action.channel_id, "forsen");
        assert_eq!(action.message_id.as_deref(), Some("msg-1"));
        assert_eq!(action.activation_token.as_deref(), Some("xdg-token-abc"));

        // Clicking again from notification center still works without reusing a stale token.
        let second = reg
            .invoke_action(42, NOTIFICATION_DEFAULT_ACTION)
            .expect("entry remains clickable until NotificationClosed");
        assert_eq!(second.activation_token, None);

        // NotificationClosed evicts the entry.
        assert!(reg.close(42));
        assert!(reg.is_empty());
        assert!(reg.invoke_action(42, NOTIFICATION_DEFAULT_ACTION).is_none());
    }

    #[test]
    fn pending_registry_evicts_oldest_entries_past_cap() {
        let mut reg = PendingNotificationRegistry::new();
        for id in 1..=(MAX_TRACKED_NOTIFICATIONS as u32 + 10) {
            reg.register(
                id,
                NotificationTarget {
                    platform: Platform::Twitch,
                    channel_id: format!("chan{id}"),
                    message_id: None,
                },
            );
        }
        assert_eq!(reg.len(), MAX_TRACKED_NOTIFICATIONS);
        assert!(reg.invoke_action(1, NOTIFICATION_DEFAULT_ACTION).is_none());
        assert!(
            reg.invoke_action(
                MAX_TRACKED_NOTIFICATIONS as u32 + 10,
                NOTIFICATION_DEFAULT_ACTION
            )
            .is_some()
        );
    }

    #[test]
    fn decode_notification_image_crops_to_square_rgba8() {
        let mut png_bytes = Vec::new();
        let src =
            image::RgbaImage::from_fn(200, 100, |x, y| image::Rgba([x as u8, y as u8, 180, 255]));
        let dyn_img = image::DynamicImage::ImageRgba8(src);
        dyn_img
            .write_to(
                &mut std::io::Cursor::new(&mut png_bytes),
                image::ImageFormat::Png,
            )
            .expect("encode test png");

        let decoded = decode_notification_image(&png_bytes, 64).expect("decode png");
        assert_eq!(decoded.width, 64);
        assert_eq!(decoded.height, 64);
        assert_eq!(decoded.rgba.len(), 64 * 64 * 4);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn freedesktop_image_data_value_has_spec_signature() {
        let img = NotificationImage {
            width: 4,
            height: 4,
            rgba: vec![255; 4 * 4 * 4],
        };
        let val = build_freedesktop_image_data_value(&img).expect("valid image-data value");
        assert_eq!(val.value_signature().to_string(), "(iiibiiay)");

        let malformed = NotificationImage {
            width: 4,
            height: 4,
            rgba: vec![0; 10],
        };
        assert!(build_freedesktop_image_data_value(&malformed).is_none());
    }

    #[tokio::test]
    async fn notification_avatar_fetch_decodes_and_caches_in_lru() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        use axum::{Router, routing::get};

        let mut png_bytes = Vec::new();
        let src =
            image::RgbaImage::from_fn(96, 96, |x, y| image::Rgba([x as u8, y as u8, 220, 255]));
        image::DynamicImage::ImageRgba8(src)
            .write_to(
                &mut std::io::Cursor::new(&mut png_bytes),
                image::ImageFormat::Png,
            )
            .expect("encode png");

        let hits = Arc::new(AtomicUsize::new(0));
        let hits_for_route = Arc::clone(&hits);
        let payload = Arc::new(png_bytes);
        let app = Router::new().route(
            "/avatar.png",
            get(move || {
                let hits = Arc::clone(&hits_for_route);
                let payload = Arc::clone(&payload);
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    (
                        [(axum::http::header::CONTENT_TYPE, "image/png")],
                        (*payload).clone(),
                    )
                }
            }),
        );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test server");
        let addr = listener.local_addr().expect("local addr");
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let dispatcher = NotificationDispatcher::new();
        let url = format!("http://{addr}/avatar.png");

        let first = dispatcher
            .fetch_notification_avatar(&url)
            .await
            .expect("first fetch should decode avatar");
        assert_eq!(first.width, NOTIFICATION_AVATAR_SIZE_PX);
        assert_eq!(first.height, NOTIFICATION_AVATAR_SIZE_PX);
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        let second = dispatcher
            .fetch_notification_avatar(&url)
            .await
            .expect("second fetch should hit LRU cache");
        assert_eq!(second, first);
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        // Non-http(s) URLs must be rejected before any request.
        assert!(
            dispatcher
                .fetch_notification_avatar("file:///etc/passwd")
                .await
                .is_none()
        );

        server.abort();
    }
}
