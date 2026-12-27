use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::process::Command;
use url::Url;

use crate::model::{
    ChatBadge, ExternalPlayerConfig, NotificationPreferences, Platform, PlayerSettings,
    StreamerMode, StreamerModeSettings,
};

pub const NOTIFICATION_CHANNEL_COOLDOWN: Duration = Duration::from_millis(1_500);
#[cfg(target_os = "linux")]
const DEFAULT_FREEDESKTOP_SOUND: &str = "/usr/share/sounds/freedesktop/stereo/message.oga";
#[cfg(target_os = "macos")]
const DEFAULT_MACOS_SOUND: &str = "/System/Library/Sounds/Glass.aiff";
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Configures a child process command so that spawning helper binaries on Windows
/// (under `windows_subsystem = "windows"`) never flashes a console window.
fn configure_background_command(cmd: &mut Command) -> &mut Command {
    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Escapes a string literal for safe embedding inside an AppleScript double-quoted string.
pub fn escape_applescript_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' | '\n' => out.push(' '),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

#[derive(Debug, thiserror::Error)]
pub enum SystemIntegrationError {
    #[error("invalid or disallowed external URL: {0}")]
    InvalidUrl(String),
    #[error("player executable is not configured")]
    MissingExecutable,
    #[error("notification sound file does not exist: {0}")]
    MissingSoundFile(String),
    #[error("failed to spawn helper process `{command}`: {error}")]
    SpawnFailed { command: String, error: String },
    #[error("no native notification or audio helper succeeded")]
    HelperUnavailable,
}

/// Strictly validates that `raw` is a clean `http://` or `https://` URL with a host and no
/// control characters or embedded newlines.
pub fn validate_external_url(raw: &str) -> Result<Url, SystemIntegrationError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 4_096
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(SystemIntegrationError::InvalidUrl(
            "URL is empty, too long, or contains whitespace/control chars".to_string(),
        ));
    }
    let parsed =
        Url::parse(trimmed).map_err(|e| SystemIntegrationError::InvalidUrl(e.to_string()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(SystemIntegrationError::InvalidUrl(format!(
            "scheme `{}` is not allowed (only http/https)",
            parsed.scheme()
        )));
    }
    if parsed.host_str().is_none() {
        return Err(SystemIntegrationError::InvalidUrl(
            "URL has no host".to_string(),
        ));
    }
    Ok(parsed)
}

/// Opens a validated `http://` or `https://` URL using the platform default browser launcher
/// (`open` on macOS, `rundll32.exe url.dll,FileProtocolHandler` on Windows, `xdg-open` on Linux).
pub async fn open_external_url(raw_url: &str) -> Result<(), SystemIntegrationError> {
    let url = validate_external_url(raw_url)?;
    #[cfg(target_os = "macos")]
    let (program, args): (&str, Vec<&str>) = ("open", vec![url.as_str()]);
    #[cfg(target_os = "windows")]
    let (program, args): (&str, Vec<&str>) = (
        "rundll32.exe",
        vec!["url.dll,FileProtocolHandler", url.as_str()],
    );
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let (program, args): (&str, Vec<&str>) = ("xdg-open", vec![url.as_str()]);

    let mut cmd = Command::new(program);
    configure_background_command(&mut cmd);
    let mut child = cmd
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| SystemIntegrationError::SpawnFailed {
            command: program.to_string(),
            error: e.to_string(),
        })?;
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    Ok(())
}

/// Builds the canonical browser/stream URL for a channel on any supported platform.
pub fn channel_stream_url(platform: Platform, channel_slug: &str) -> String {
    let clean = platform.normalize_channel_slug(channel_slug);
    match platform {
        Platform::Twitch => format!("https://www.twitch.tv/{clean}"),
        Platform::Kick => format!("https://kick.com/{clean}"),
        Platform::YouTube => {
            if clean.starts_with("UC") {
                format!("https://www.youtube.com/channel/{clean}/live")
            } else {
                let handle = clean.trim_start_matches('@');
                format!("https://www.youtube.com/@{handle}/live")
            }
        }
        Platform::VkPlay => format!("https://live.vkvideo.ru/{clean}"),
        Platform::Plugin => String::new(),
    }
}

/// Launches `streamlink` (or configured streamlink executable) for a channel URL.
pub async fn launch_streamlink(
    settings: &PlayerSettings,
    platform: Platform,
    channel_slug: &str,
) -> Result<(), SystemIntegrationError> {
    let url = channel_stream_url(platform, channel_slug);
    launch_external_player(&settings.streamlink, &url).await
}

/// Launches a custom media player (such as `mpv`) for a channel URL.
/// Replaces `{url}` placeholders in configured arguments, or appends the URL as the final arg.
pub async fn launch_custom_player(
    settings: &PlayerSettings,
    platform: Platform,
    channel_slug: &str,
) -> Result<(), SystemIntegrationError> {
    let url = channel_stream_url(platform, channel_slug);
    launch_external_player(&settings.custom, &url).await
}

pub async fn launch_external_player(
    config: &ExternalPlayerConfig,
    raw_url: &str,
) -> Result<(), SystemIntegrationError> {
    let executable = config.executable.trim();
    if executable.is_empty() {
        return Err(SystemIntegrationError::MissingExecutable);
    }
    let url = validate_external_url(raw_url)?;
    let mut args = Vec::with_capacity(config.arguments.len() + 1);
    let mut substituted = false;
    for arg in &config.arguments {
        if arg.contains("{url}") {
            args.push(arg.replace("{url}", url.as_str()));
            substituted = true;
        } else {
            args.push(arg.clone());
        }
    }
    if !substituted {
        // For streamlink: `streamlink <url> <quality...>` puts URL before quality args.
        let is_streamlink = Path::new(executable)
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| {
                n.eq_ignore_ascii_case("streamlink") || n.eq_ignore_ascii_case("streamlink.exe")
            });
        if is_streamlink {
            args.insert(0, url.as_str().to_string());
        } else {
            args.push(url.as_str().to_string());
        }
    }

    let mut cmd = Command::new(executable);
    configure_background_command(&mut cmd);
    let mut child = cmd
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| SystemIntegrationError::SpawnFailed {
            command: executable.to_string(),
            error: e.to_string(),
        })?;
    tokio::spawn(async move {
        let _ = child.wait().await;
    });
    Ok(())
}

// ============================================================
// Desktop Notifications + Per-Channel Cooldown + Audio Alerts
// ============================================================

#[derive(Debug, Clone)]
pub struct NotificationContext<'a> {
    pub platform: Platform,
    pub channel_id: &'a str,
    pub author_name: &'a str,
    pub author_badges: &'a [ChatBadge],
    pub title: &'a str,
    pub body: &'a str,
    pub icon_path: Option<&'a Path>,
    pub window_focused: bool,
    pub streamer_mode_active: bool,
    pub is_mention: bool,
    pub play_sound: bool,
}

/// Stateful desktop notification dispatcher enforcing:
/// - 1.5s per-channel cooldown
/// - bot badge exclusion, excluded users, muted channels
/// - background-only & Streamer Mode filtering
/// - Linux `notify-send` + `pw-play`/`paplay`/`aplay`/`canberra-gtk-play` playback
#[derive(Clone, Default)]
pub struct NotificationDispatcher {
    last_sent_by_channel: Arc<Mutex<HashMap<String, Instant>>>,
}

impl NotificationDispatcher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates all filters & cooldowns without spawning external processes.
    pub fn should_dispatch(
        &self,
        ctx: &NotificationContext<'_>,
        prefs: &NotificationPreferences,
        streamer: &StreamerModeSettings,
        now: Instant,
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

        if let Ok(guard) = self.last_sent_by_channel.lock()
            && let Some(&prev) = guard.get(&chan_key)
            && now.saturating_duration_since(prev) < NOTIFICATION_CHANNEL_COOLDOWN
        {
            return false;
        }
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

    /// Dispatches a desktop notification (`notify-send`) and/or audio alert if allowed by rules.
    pub async fn dispatch(
        &self,
        ctx: &NotificationContext<'_>,
        prefs: &NotificationPreferences,
        streamer: &StreamerModeSettings,
    ) -> Result<bool, SystemIntegrationError> {
        let now = Instant::now();
        if !self.should_dispatch(ctx, prefs, streamer, now) {
            return Ok(false);
        }
        self.record_dispatch(ctx.platform, ctx.channel_id, now);

        if prefs.desktop_enabled {
            let title: String = ctx.title.chars().take(200).collect();
            let body: String = ctx.body.chars().take(2_000).collect();
            send_desktop_notification(&title, &body, ctx.icon_path).await?;
        }
        if prefs.sound_enabled && ctx.play_sound {
            let sound_path = prefs.sound_path.as_deref().filter(|s| !s.trim().is_empty());
            let _ = play_notification_sound(sound_path).await;
        }
        Ok(true)
    }
}

#[cfg(target_os = "linux")]
pub async fn send_desktop_notification(
    title: &str,
    body: &str,
    icon_path: Option<&Path>,
) -> Result<(), SystemIntegrationError> {
    let mut cmd = Command::new("notify-send");
    cmd.arg("--app-name=TwirChat")
        .arg("--hint=boolean:suppress-sound:true");
    if let Some(icon) = icon_path
        && icon.exists()
        && let Some(icon_str) = icon.to_str()
    {
        cmd.arg(format!("--icon={icon_str}"))
            .arg(format!("--hint=string:image-path:{icon_str}"));
    }
    cmd.arg("--").arg(title).arg(body);

    let status = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map_err(|e| SystemIntegrationError::SpawnFailed {
            command: "notify-send".to_string(),
            error: e.to_string(),
        })?;
    if !status.success() {
        return Err(SystemIntegrationError::HelperUnavailable);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub async fn send_desktop_notification(
    title: &str,
    body: &str,
    _icon_path: Option<&Path>,
) -> Result<(), SystemIntegrationError> {
    let escaped_title = escape_applescript_string(title);
    let escaped_body = escape_applescript_string(body);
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
    configure_background_command(&mut cmd);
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

/// Plays a notification alert sound using native OS audio helpers:
/// - Linux: `pw-play`, `paplay`, `aplay`, or `canberra-gtk-play`
/// - macOS: `afplay` (defaults to `/System/Library/Sounds/Glass.aiff`)
/// - Windows: `powershell.exe` (`CREATE_NO_WINDOW`) via `Media.SoundPlayer` / `SystemSounds`
#[cfg(target_os = "linux")]
pub async fn play_notification_sound(
    custom_sound_path: Option<&str>,
) -> Result<(), SystemIntegrationError> {
    let candidates: Vec<(&str, Vec<String>)> = if let Some(path) = custom_sound_path {
        if !Path::new(path).exists() {
            return Err(SystemIntegrationError::MissingSoundFile(path.to_string()));
        }
        vec![
            ("pw-play", vec![path.to_string()]),
            ("paplay", vec![path.to_string()]),
            ("aplay", vec!["-q".to_string(), path.to_string()]),
        ]
    } else {
        vec![
            (
                "canberra-gtk-play",
                vec!["-i".to_string(), "message-new-instant".to_string()],
            ),
            ("pw-play", vec![DEFAULT_FREEDESKTOP_SOUND.to_string()]),
            ("paplay", vec![DEFAULT_FREEDESKTOP_SOUND.to_string()]),
        ]
    };

    for (bin, args) in candidates {
        if let Ok(status) = Command::new(bin)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            && status.success()
        {
            return Ok(());
        }
    }
    Err(SystemIntegrationError::HelperUnavailable)
}

#[cfg(target_os = "macos")]
pub async fn play_notification_sound(
    custom_sound_path: Option<&str>,
) -> Result<(), SystemIntegrationError> {
    let sound_path = match custom_sound_path {
        Some(path) => {
            if !Path::new(path).exists() {
                return Err(SystemIntegrationError::MissingSoundFile(path.to_string()));
            }
            path
        }
        None => DEFAULT_MACOS_SOUND,
    };

    let status = Command::new("afplay")
        .arg(sound_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .map_err(|e| SystemIntegrationError::SpawnFailed {
            command: "afplay".to_string(),
            error: e.to_string(),
        })?;
    if !status.success() {
        return Err(SystemIntegrationError::HelperUnavailable);
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub async fn play_notification_sound(
    custom_sound_path: Option<&str>,
) -> Result<(), SystemIntegrationError> {
    let mut cmd = Command::new("powershell.exe");
    configure_background_command(&mut cmd);
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden"]);

    if let Some(path) = custom_sound_path {
        if !Path::new(path).exists() {
            return Err(SystemIntegrationError::MissingSoundFile(path.to_string()));
        }
        cmd.arg("-Command")
            .arg("(New-Object System.Media.SoundPlayer $env:TWIRCHAT_SOUND_PATH).PlaySync()")
            .env("TWIRCHAT_SOUND_PATH", path);
    } else {
        cmd.arg("-Command")
            .arg("[System.Media.SystemSounds]::Asterisk.Play()");
    }

    let status = cmd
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
pub async fn play_notification_sound(
    _custom_sound_path: Option<&str>,
) -> Result<(), SystemIntegrationError> {
    Err(SystemIntegrationError::HelperUnavailable)
}

const UNIX_STREAMING_PROCESSES: &[&str] = &["obs", "twitch studio", "streamlabs desktop"];
const WINDOWS_STREAMING_PROCESSES: &[&str] = &[
    "obs.exe",
    "obs64.exe",
    "prismlivestudio.exe",
    "xsplit.core.exe",
    "twitchstudio.exe",
    "twitch studio.exe",
    "vmix64.exe",
    "streamlabs desktop.exe",
    "streamlabs obs.exe",
    "streamlabsdesktop.exe",
];

pub fn is_streaming_process_name(raw: &str, is_windows: bool) -> bool {
    let targets = if is_windows {
        WINDOWS_STREAMING_PROCESSES
    } else {
        UNIX_STREAMING_PROCESSES
    };
    let trimmed = raw.trim();
    targets
        .iter()
        .any(|target| trimmed.eq_ignore_ascii_case(target))
}

pub fn has_streaming_process_name(names: &[String], is_windows: bool) -> bool {
    names
        .iter()
        .any(|raw| is_streaming_process_name(raw, is_windows))
}

#[cfg(any(target_os = "macos", test))]
fn extract_unix_process_name(raw_bytes: &[u8]) -> Option<std::borrow::Cow<'_, str>> {
    let mut bytes = raw_bytes.split(|&b| b == 0).next().unwrap_or(raw_bytes);
    while bytes.last() == Some(&b'/') {
        bytes = &bytes[..bytes.len() - 1];
    }
    let basename = bytes.rsplit(|&b| b == b'/').next().unwrap_or(bytes);
    if basename.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(basename))
}

#[cfg(any(target_os = "windows", test))]
fn decode_windows_utf16_nul(buf: &[u16]) -> String {
    let nul = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..nul])
}

/// Detects whether a known streaming/broadcasting process (OBS, Streamlabs, Twitch Studio,
/// XSplit, PRISM, vMix) is currently running on the host OS without blocking the UI thread
/// or spawning external helper processes.
pub async fn detect_streaming_process_running() -> bool {
    tokio::task::spawn_blocking(detect_streaming_process_blocking)
        .await
        .unwrap_or(false)
}

#[cfg(target_os = "linux")]
fn detect_streaming_process_blocking() -> bool {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return false;
    };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let s = fname.to_string_lossy();
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if let Ok(comm) = std::fs::read_to_string(entry.path().join("comm"))
            && is_streaming_process_name(&comm, false)
        {
            return true;
        }
    }
    false
}

#[cfg(target_os = "macos")]
fn detect_streaming_process_blocking() -> bool {
    use std::ffi::{c_int, c_void};

    // Query running processes in-process via `libproc` (re-exported by `libSystem`)
    // instead of spawning `ps` every 10 seconds.
    unsafe extern "C" {
        fn proc_listallpids(buffer: *mut c_void, buffersize: c_int) -> c_int;
        fn proc_pidpath(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
        fn proc_name(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
    }

    const PROC_PIDPATHINFO_MAXSIZE: usize = 4096;
    const PROC_NAME_BUF_SIZE: usize = 256;

    // SAFETY: Passing null/0 queries the current process count from `libproc`.
    let count = unsafe { proc_listallpids(std::ptr::null_mut(), 0) };
    if count <= 0 {
        return false;
    }

    let capacity = (count as usize).saturating_add(64);
    let mut pids = vec![0 as c_int; capacity];
    let Ok(byte_len) = c_int::try_from(pids.len().saturating_mul(std::mem::size_of::<c_int>()))
    else {
        return false;
    };

    // SAFETY: `pids` is valid for `byte_len` bytes and properly aligned for `c_int`.
    let filled = unsafe { proc_listallpids(pids.as_mut_ptr().cast::<c_void>(), byte_len) };
    if filled <= 0 {
        return false;
    }

    let pid_count = (filled as usize).min(pids.len());
    let mut path_buf = [0u8; PROC_PIDPATHINFO_MAXSIZE];
    let mut name_buf = [0u8; PROC_NAME_BUF_SIZE];

    for &pid in &pids[..pid_count] {
        if pid <= 0 {
            continue;
        }

        // SAFETY: `path_buf` is valid for `PROC_PIDPATHINFO_MAXSIZE` bytes.
        let path_len = unsafe {
            proc_pidpath(
                pid,
                path_buf.as_mut_ptr().cast::<c_void>(),
                PROC_PIDPATHINFO_MAXSIZE as u32,
            )
        };
        if path_len > 0 {
            let slice = &path_buf[..(path_len as usize).min(path_buf.len())];
            if let Some(name) = extract_unix_process_name(slice)
                && is_streaming_process_name(&name, false)
            {
                return true;
            }
            continue;
        }

        // SAFETY: `name_buf` is valid for `PROC_NAME_BUF_SIZE` bytes.
        let name_len = unsafe {
            proc_name(
                pid,
                name_buf.as_mut_ptr().cast::<c_void>(),
                PROC_NAME_BUF_SIZE as u32,
            )
        };
        if name_len > 0 {
            let slice = &name_buf[..(name_len as usize).min(name_buf.len())];
            if let Some(name) = extract_unix_process_name(slice)
                && is_streaming_process_name(&name, false)
            {
                return true;
            }
        }
    }

    false
}

#[cfg(target_os = "windows")]
fn detect_streaming_process_blocking() -> bool {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const MAX_PATH: usize = 260;

    // Fields mandated by the Win32 `PROCESSENTRY32W` ABI layout.
    #[allow(dead_code)]
    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; MAX_PATH],
    }

    // Query running processes in-process via Toolhelp32 instead of spawning `tasklist.exe`
    // every 10 seconds (which flashed a console window under `windows_subsystem = "windows"`).
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> Handle;
        fn Process32FirstW(h_snapshot: Handle, lppe: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(h_snapshot: Handle, lppe: *mut ProcessEntry32W) -> i32;
        fn CloseHandle(h_object: Handle) -> i32;
    }

    struct SnapshotGuard(Handle);
    impl Drop for SnapshotGuard {
        fn drop(&mut self) {
            // SAFETY: `self.0` is a valid snapshot handle returned by `CreateToolhelp32Snapshot`.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }

    // SAFETY: `CreateToolhelp32Snapshot` takes a snapshot flag bitmask and PID (0 for all).
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    let invalid_handle = std::ptr::without_provenance_mut::<c_void>(usize::MAX);
    if snapshot.is_null() || snapshot == invalid_handle {
        return false;
    }
    let _guard = SnapshotGuard(snapshot);

    let Ok(entry_size) = u32::try_from(std::mem::size_of::<ProcessEntry32W>()) else {
        return false;
    };
    let mut entry = ProcessEntry32W {
        dw_size: entry_size,
        cnt_usage: 0,
        th32_process_id: 0,
        th32_default_heap_id: 0,
        th32_module_id: 0,
        cnt_threads: 0,
        th32_parent_process_id: 0,
        pc_pri_class_base: 0,
        dw_flags: 0,
        sz_exe_file: [0u16; MAX_PATH],
    };

    // SAFETY: `snapshot` is valid and `entry.dw_size` is initialized to `size_of::<ProcessEntry32W>()`.
    let mut ok = unsafe { Process32FirstW(snapshot, &mut entry) };
    while ok != 0 {
        let name = decode_windows_utf16_nul(&entry.sz_exe_file);
        if is_streaming_process_name(&name, true) {
            return true;
        }
        // SAFETY: `snapshot` and `entry` remain valid across iteration steps.
        ok = unsafe { Process32NextW(snapshot, &mut entry) };
    }

    false
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn detect_streaming_process_blocking() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::{
        decode_windows_utf16_nul, extract_unix_process_name, has_streaming_process_name,
        is_streaming_process_name,
    };

    #[test]
    fn detects_streaming_process_names_across_os() {
        assert!(has_streaming_process_name(
            &["firefox".into(), "OBS".into()],
            false
        ));
        assert!(!has_streaming_process_name(
            &["obs-helper".into(), "firefox".into()],
            false
        ));
        assert!(has_streaming_process_name(
            &["explorer.exe".into(), "obs64.exe".into()],
            true
        ));
        assert!(has_streaming_process_name(
            &["Streamlabs Desktop.exe".into()],
            true
        ));
        assert!(!has_streaming_process_name(&["notepad.exe".into()], true));
    }

    #[test]
    fn extracts_macos_process_name_from_libproc_buffers() {
        let obs_path = b"/Applications/OBS.app/Contents/MacOS/OBS\0trailing";
        let obs_name = extract_unix_process_name(obs_path).expect("obs name");
        assert_eq!(obs_name, "OBS");
        assert!(is_streaming_process_name(&obs_name, false));

        let sl_path = b"/Applications/Streamlabs Desktop.app/Contents/MacOS/Streamlabs Desktop\0";
        let sl_name = extract_unix_process_name(sl_path).expect("streamlabs name");
        assert_eq!(sl_name, "Streamlabs Desktop");
        assert!(is_streaming_process_name(&sl_name, false));

        let plain_name = b"Twitch Studio\0\0";
        let ts_name = extract_unix_process_name(plain_name).expect("twitch studio name");
        assert_eq!(ts_name, "Twitch Studio");
        assert!(is_streaming_process_name(&ts_name, false));

        assert!(extract_unix_process_name(b"\0ignored").is_none());
        assert!(extract_unix_process_name(b"/").is_none());
    }

    #[test]
    fn decodes_windows_utf16_process_names() {
        let mut buf = [0u16; 32];
        for (slot, unit) in buf.iter_mut().zip("obs64.exe".encode_utf16()) {
            *slot = unit;
        }
        buf[12] = u16::from(b'X'); // Garbage after NUL must be ignored.
        let decoded = decode_windows_utf16_nul(&buf);
        assert_eq!(decoded, "obs64.exe");
        assert!(is_streaming_process_name(&decoded, true));
    }
}
