use std::ffi::OsString;
use std::path::{Path, PathBuf};

use url::Url;

pub const DEFAULT_AUTH_SERVER_PORT: u16 = 45_821;
pub const DEFAULT_OVERLAY_SERVER_PORT: u16 = 45_823;
pub const DEV_PORT_OFFSET: u16 = 10_000;

pub const DEFAULT_APP_NAME: &str = "TwirChat";
pub const DEFAULT_BACKEND_URL: &str = "http://127.0.0.1:3000";
pub const DEFAULT_PROD_BACKEND_URL: &str = "https://chat.twir.app";
pub const DESKTOP_WEBSOCKET_PATH: &str = "/ws";
pub const DESKTOP_CLIENT_SECRET_HEADER: &str = "X-Client-Secret";

/// Raw compile-time application version (`RELEASE_VERSION` if set, else `CARGO_PKG_VERSION`).
pub const RAW_APP_VERSION: &str = match option_env!("RELEASE_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

/// Normalizes a raw version string by trimming whitespace and stripping a leading `v`/`V`.
pub fn normalize_version_str(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed)
        .trim();
    if stripped.is_empty() {
        None
    } else {
        Some(stripped)
    }
}

/// Returns the resolved application version baked at compile time via `RELEASE_VERSION`
/// (with any leading `v` stripped), falling back to `CARGO_PKG_VERSION`.
pub fn app_version() -> &'static str {
    if let Some(raw) = option_env!("RELEASE_VERSION")
        && let Some(normalized) = normalize_version_str(raw)
    {
        return normalized;
    }
    env!("CARGO_PKG_VERSION")
}

/// Returns the Velopack release channel name for the compiled target platform/architecture.
pub const fn release_target_channel() -> &'static str {
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "linux-x64"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-arm64"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "win-x64"
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "win-arm64"
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "osx-arm64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "osx-x64"
    }
    #[cfg(not(any(
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
    )))]
    {
        std::env::consts::OS
    }
}

pub const DEFAULT_TWITCH_IRC_WS_URL: &str = "wss://irc-ws.chat.twitch.tv:443";
pub const DEFAULT_TWITCH_HELIX_URL: &str = "https://api.twitch.tv/helix";
pub const DEFAULT_TWITCH_AUTH_URL: &str = "https://id.twitch.tv/oauth2";
pub const DEFAULT_TWITCH_EVENTSUB_WS_URL: &str = "wss://eventsub.wss.twitch.tv/ws";
pub const DEFAULT_TWITCH_GQL_URL: &str = "https://gql.twitch.tv/gql";

pub const DEFAULT_SEVENTV_API_URL: &str = "https://7tv.io";
pub const DEFAULT_SEVENTV_EVENTS_WS_URL: &str = "wss://events.7tv.io/v3";

pub const DEFAULT_KICK_API_URL: &str = "https://kick.com";
pub const DEFAULT_KICK_PUBLIC_API_URL: &str = "https://api.kick.com/public/v1";
pub const DEFAULT_KICK_REALTIME_URL: &str = "https://web.kick.com/api/v1/realtime";

pub const DEFAULT_BTTV_API_URL: &str = "https://api.betterttv.net/3";
pub const DEFAULT_FFZ_API_URL: &str = "https://api.frankerfacez.com/v1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpstreamEndpoints {
    pub backend_url: String,
    pub backend_ws_url: String,
    pub twitch_irc_ws_url: String,
    pub twitch_helix_url: String,
    pub twitch_auth_url: String,
    pub twitch_eventsub_ws_url: String,
    pub twitch_gql_url: String,
    pub seventv_api_url: String,
    pub seventv_events_ws_url: String,
    pub kick_api_url: String,
    pub kick_public_api_url: String,
    pub kick_realtime_url: String,
    pub bttv_api_url: String,
    pub ffz_api_url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OAuthClientConfig {
    pub twitch_client_id: Option<String>,
    pub kick_client_id: Option<String>,
    pub youtube_client_id: Option<String>,
    pub youtube_client_secret: Option<String>,
    pub vkplay_client_id: Option<String>,
    pub donationalerts_client_id: Option<String>,
    pub donatex_client_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppConfig {
    pub is_dev: bool,
    pub app_name: String,
    pub profile_dir: PathBuf,
    pub db_path: PathBuf,
    pub chat_logs_dir: PathBuf,
    pub image_cache_dir: PathBuf,
    pub plugins_dir: PathBuf,
    pub auth_server_port: u16,
    pub overlay_server_port: u16,
    pub endpoints: UpstreamEndpoints,
    pub oauth_clients: OAuthClientConfig,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let home = resolve_user_home_dir();
        Self::from_lookup(|key| std::env::var(key).ok(), &home)
    }

    /// Loads configuration from process environment variables, falling back to `.env` files
    /// in debug builds (`cargo run` / `bun run dev:desktop`). Process env vars always take
    /// precedence, and release builds ignore `.env` files.
    pub fn from_env_with_dev_dotenv(paths: &[PathBuf]) -> Self {
        if !cfg!(debug_assertions) {
            return Self::from_env();
        }
        let mut fallback = std::collections::HashMap::new();
        for path in paths {
            if let Ok(contents) = std::fs::read_to_string(path) {
                for (key, value) in parse_dotenv(&contents) {
                    fallback.entry(key).or_insert(value);
                }
            }
        }
        let home = resolve_user_home_dir();
        Self::from_lookup(
            |key| {
                std::env::var(key)
                    .ok()
                    .or_else(|| fallback.get(key).cloned())
            },
            &home,
        )
    }

    pub fn from_lookup<F>(lookup: F, home_dir: &Path) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let env_non_empty = |key: &str| -> Option<String> {
            lookup(key).and_then(|value| {
                let trimmed = value.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed.to_string())
                }
            })
        };

        let is_dev = env_non_empty("TWIRCHAT_DEV")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            || env_non_empty("NODE_ENV").is_some_and(|v| v.eq_ignore_ascii_case("development"));

        let app_name = env_non_empty("APP_NAME").unwrap_or_else(|| DEFAULT_APP_NAME.to_string());

        let default_profile_dir = if is_dev {
            home_dir.join(".twirchat-dev")
        } else {
            home_dir.join(".twirchat")
        };

        let (profile_dir, db_path) = match env_non_empty("DB_PATH") {
            Some(override_path) => {
                let db = PathBuf::from(override_path);
                let dir = db
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| default_profile_dir.clone());
                (dir, db)
            }
            None => {
                let db = default_profile_dir.join("db.sqlite");
                (default_profile_dir, db)
            }
        };

        let port_offset = if is_dev { DEV_PORT_OFFSET } else { 0 };
        let auth_server_port = env_non_empty("AUTH_SERVER_PORT")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(DEFAULT_AUTH_SERVER_PORT.saturating_add(port_offset));
        let overlay_server_port = env_non_empty("OVERLAY_SERVER_PORT")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(DEFAULT_OVERLAY_SERVER_PORT.saturating_add(port_offset));

        let compile_opt = |opt: Option<&'static str>| -> Option<String> {
            opt.map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };

        let backend_url = env_non_empty("CHATRIX_BACKEND_URL")
            .or_else(|| env_non_empty("TWIRCHAT_BACKEND_URL"))
            .unwrap_or_else(|| {
                if is_dev {
                    DEFAULT_BACKEND_URL.to_string()
                } else {
                    compile_opt(option_env!("TWIRCHAT_BACKEND_URL"))
                        .or_else(|| compile_opt(option_env!("CHATRIX_BACKEND_URL")))
                        .unwrap_or_else(|| DEFAULT_PROD_BACKEND_URL.to_string())
                }
            });
        let backend_ws_url = env_non_empty("CHATRIX_BACKEND_WS_URL")
            .unwrap_or_else(|| derive_backend_ws_url(&backend_url));

        let endpoints = UpstreamEndpoints {
            backend_url,
            backend_ws_url,
            twitch_irc_ws_url: env_non_empty("TWIRCHAT_TWITCH_IRC_WS_URL")
                .unwrap_or_else(|| DEFAULT_TWITCH_IRC_WS_URL.to_string()),
            twitch_helix_url: env_non_empty("TWIRCHAT_TWITCH_HELIX_URL")
                .unwrap_or_else(|| DEFAULT_TWITCH_HELIX_URL.to_string()),
            twitch_auth_url: env_non_empty("TWIRCHAT_TWITCH_AUTH_URL")
                .unwrap_or_else(|| DEFAULT_TWITCH_AUTH_URL.to_string()),
            twitch_eventsub_ws_url: env_non_empty("TWIRCHAT_TWITCH_EVENTSUB_WS_URL")
                .unwrap_or_else(|| DEFAULT_TWITCH_EVENTSUB_WS_URL.to_string()),
            twitch_gql_url: env_non_empty("TWIRCHAT_TWITCH_GQL_URL")
                .unwrap_or_else(|| DEFAULT_TWITCH_GQL_URL.to_string()),
            seventv_api_url: env_non_empty("TWIRCHAT_SEVENTV_API_URL")
                .unwrap_or_else(|| DEFAULT_SEVENTV_API_URL.to_string()),
            seventv_events_ws_url: env_non_empty("TWIRCHAT_SEVENTV_EVENTS_WS_URL")
                .unwrap_or_else(|| DEFAULT_SEVENTV_EVENTS_WS_URL.to_string()),
            kick_api_url: env_non_empty("TWIRCHAT_KICK_API_URL")
                .unwrap_or_else(|| DEFAULT_KICK_API_URL.to_string()),
            kick_public_api_url: env_non_empty("TWIRCHAT_KICK_PUBLIC_API_URL")
                .unwrap_or_else(|| DEFAULT_KICK_PUBLIC_API_URL.to_string()),
            kick_realtime_url: env_non_empty("TWIRCHAT_KICK_REALTIME_URL")
                .unwrap_or_else(|| DEFAULT_KICK_REALTIME_URL.to_string()),
            bttv_api_url: env_non_empty("TWIRCHAT_BTTV_API_URL")
                .unwrap_or_else(|| DEFAULT_BTTV_API_URL.to_string()),
            ffz_api_url: env_non_empty("TWIRCHAT_FFZ_API_URL")
                .unwrap_or_else(|| DEFAULT_FFZ_API_URL.to_string()),
        };

        let donationalerts_client_id = env_non_empty("TWIRCHAT_DONATIONALERTS_CLIENT_ID")
            .or_else(|| compile_opt(option_env!("TWIRCHAT_DONATIONALERTS_CLIENT_ID")))
            .filter(|v| {
                !v.is_empty() && !v.starts_with('0') && v.bytes().all(|b| b.is_ascii_digit())
            });
        let donatex_client_id = env_non_empty("TWIRCHAT_DONATEX_CLIENT_ID")
            .or_else(|| compile_opt(option_env!("TWIRCHAT_DONATEX_CLIENT_ID")))
            .filter(|v| {
                !v.is_empty() && v.len() <= 256 && v.bytes().all(|b| (0x21..=0x7e).contains(&b))
            });

        let oauth_clients = OAuthClientConfig {
            twitch_client_id: env_non_empty("TWIRCHAT_TWITCH_CLIENT_ID")
                .or_else(|| compile_opt(option_env!("TWIRCHAT_TWITCH_CLIENT_ID"))),
            kick_client_id: env_non_empty("TWIRCHAT_KICK_CLIENT_ID")
                .or_else(|| compile_opt(option_env!("TWIRCHAT_KICK_CLIENT_ID"))),
            youtube_client_id: env_non_empty("TWIRCHAT_YOUTUBE_CLIENT_ID")
                .or_else(|| compile_opt(option_env!("TWIRCHAT_YOUTUBE_CLIENT_ID"))),
            youtube_client_secret: env_non_empty("TWIRCHAT_YOUTUBE_CLIENT_SECRET")
                .or_else(|| compile_opt(option_env!("TWIRCHAT_YOUTUBE_CLIENT_SECRET"))),
            vkplay_client_id: env_non_empty("TWIRCHAT_VKPLAY_CLIENT_ID")
                .or_else(|| env_non_empty("TWIRCHAT_VK_CLIENT_ID"))
                .or_else(|| compile_opt(option_env!("TWIRCHAT_VKPLAY_CLIENT_ID")))
                .or_else(|| compile_opt(option_env!("TWIRCHAT_VK_CLIENT_ID"))),
            donationalerts_client_id,
            donatex_client_id,
        };

        Self {
            is_dev,
            app_name,
            chat_logs_dir: profile_dir.join("chat-logs"),
            image_cache_dir: profile_dir.join("cache").join("images"),
            plugins_dir: profile_dir.join("plugins"),
            profile_dir,
            db_path,
            auth_server_port,
            overlay_server_port,
            endpoints,
            oauth_clients,
        }
    }

    pub fn backend_ws_url(&self) -> &str {
        &self.endpoints.backend_ws_url
    }

    pub fn auth_callback_base(&self) -> String {
        format!("http://localhost:{}", self.auth_server_port)
    }

    pub fn youtube_redirect_uri(&self) -> String {
        format!(
            "http://127.0.0.1:{}/auth/youtube/callback",
            self.auth_server_port
        )
    }

    pub fn kick_redirect_uri(&self) -> String {
        format!(
            "http://localhost:{}/auth/kick/callback",
            self.auth_server_port
        )
    }

    pub fn vkplay_redirect_uri(&self) -> String {
        format!(
            "http://127.0.0.1:{}/auth/vkplay/callback",
            self.auth_server_port
        )
    }
}

/// Resolves the user's home directory matching `packages/desktop`'s `os.homedir()`
/// (`$HOME` on Linux/macOS, `%USERPROFILE%` on Windows) so existing accounts and settings
/// in `~/.twirchat/db.sqlite` survive cross-platform OTA updates.
pub fn resolve_user_home_dir() -> PathBuf {
    resolve_user_home_dir_from(|key| std::env::var_os(key), dirs::home_dir)
}

fn resolve_user_home_dir_from<F, G>(env_var_os: F, fallback_home: G) -> PathBuf
where
    F: Fn(&str) -> Option<OsString>,
    G: FnOnce() -> Option<PathBuf>,
{
    #[cfg(windows)]
    if let Some(profile) = env_var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        return PathBuf::from(profile);
    }
    #[cfg(unix)]
    if let Some(home) = env_var_os("HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home);
    }
    if let Some(dir) = fallback_home() {
        return dir;
    }
    #[cfg(not(unix))]
    if let Some(home) = env_var_os("HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home);
    }
    PathBuf::from(".")
}

pub fn derive_backend_ws_url(backend_url: &str) -> String {
    match Url::parse(backend_url) {
        Ok(mut url) => {
            let ws_scheme = match url.scheme() {
                "https" => "wss",
                "http" => "ws",
                _ => {
                    return format!(
                        "{}{DESKTOP_WEBSOCKET_PATH}",
                        backend_url.trim_end_matches('/')
                    );
                }
            };
            let _ = url.set_scheme(ws_scheme);
            let path = format!(
                "{}{DESKTOP_WEBSOCKET_PATH}",
                url.path().trim_end_matches('/')
            );
            url.set_path(&path);
            url.set_query(None);
            url.set_fragment(None);
            url.to_string()
        }
        Err(_) => format!(
            "{}{DESKTOP_WEBSOCKET_PATH}",
            backend_url.trim_end_matches('/')
        ),
    }
}

/// Parses simple `.env` `KEY=VALUE` lines (ignoring blank lines and `#` comments,
/// stripping optional `export ` prefixes and matching surrounding quotes).
pub fn parse_dotenv(contents: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map_or(line, str::trim_start);
        let Some((raw_key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        if key.is_empty() {
            continue;
        }
        let val = raw_val.trim();
        let unquoted = if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            &val[1..val.len() - 1]
        } else {
            val
        };
        map.insert(key.to_string(), unquoted.to_string());
    }
    map
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use super::*;

    #[test]
    fn resolves_release_and_dev_defaults() {
        let home = Path::new("/home/tester");
        let rel = AppConfig::from_lookup(|_| None, home);
        assert!(!rel.is_dev);
        assert_eq!(rel.profile_dir, PathBuf::from("/home/tester/.twirchat"));
        assert_eq!(
            rel.db_path,
            PathBuf::from("/home/tester/.twirchat/db.sqlite")
        );
        assert_eq!(
            rel.chat_logs_dir,
            PathBuf::from("/home/tester/.twirchat/chat-logs")
        );
        assert_eq!(
            rel.image_cache_dir,
            PathBuf::from("/home/tester/.twirchat/cache/images")
        );
        assert_eq!(
            rel.plugins_dir,
            PathBuf::from("/home/tester/.twirchat/plugins")
        );
        assert_eq!(rel.auth_server_port, 45_821);
        assert_eq!(rel.overlay_server_port, 45_823);
        let expected_prod_backend = option_env!("TWIRCHAT_BACKEND_URL")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_PROD_BACKEND_URL);
        assert_eq!(rel.endpoints.backend_url, expected_prod_backend);
        assert_eq!(
            rel.endpoints.backend_ws_url,
            derive_backend_ws_url(expected_prod_backend)
        );

        let mut dev_env = HashMap::new();
        dev_env.insert("TWIRCHAT_DEV", "1");
        let dev = AppConfig::from_lookup(|k| dev_env.get(k).map(|v| (*v).to_string()), home);
        assert!(dev.is_dev);
        assert_eq!(dev.profile_dir, PathBuf::from("/home/tester/.twirchat-dev"));
        assert_eq!(dev.auth_server_port, 55_821);
        assert_eq!(dev.overlay_server_port, 55_823);
        assert_eq!(dev.endpoints.backend_url, "http://127.0.0.1:3000");
        assert_eq!(dev.endpoints.backend_ws_url, "ws://127.0.0.1:3000/ws");
    }

    #[test]
    fn honors_db_path_and_upstream_overrides() {
        let home = Path::new("/home/tester");
        let mut env = HashMap::new();
        env.insert("DB_PATH", "/tmp/isolated-qa/custom.sqlite");
        env.insert("CHATRIX_BACKEND_URL", "https://api.twirchat.app/");
        env.insert("TWIRCHAT_TWITCH_IRC_WS_URL", "ws://127.0.0.1:19001");
        env.insert("TWIRCHAT_TWITCH_CLIENT_ID", "cid-123");
        env.insert("TWIRCHAT_DONATIONALERTS_CLIENT_ID", "00123");

        let cfg = AppConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string()), home);
        assert_eq!(cfg.db_path, PathBuf::from("/tmp/isolated-qa/custom.sqlite"));
        assert_eq!(cfg.profile_dir, PathBuf::from("/tmp/isolated-qa"));
        assert_eq!(cfg.endpoints.backend_ws_url, "wss://api.twirchat.app/ws");
        assert_eq!(cfg.endpoints.twitch_irc_ws_url, "ws://127.0.0.1:19001");
        assert_eq!(
            cfg.oauth_clients.twitch_client_id.as_deref(),
            Some("cid-123")
        );
        assert_eq!(cfg.oauth_clients.donationalerts_client_id, None);
    }

    #[test]
    fn resolve_user_home_dir_prefers_platform_env_var_over_fallback() {
        #[cfg(windows)]
        let primary_key = "USERPROFILE";
        #[cfg(unix)]
        let primary_key = "HOME";

        let overridden = resolve_user_home_dir_from(
            |k| (k == primary_key).then(|| OsString::from("/custom/profile")),
            || Some(PathBuf::from("/fallback/home")),
        );
        assert_eq!(overridden, PathBuf::from("/custom/profile"));

        let empty_falls_back = resolve_user_home_dir_from(
            |k| (k == primary_key).then(OsString::new),
            || Some(PathBuf::from("/fallback/home")),
        );
        assert_eq!(empty_falls_back, PathBuf::from("/fallback/home"));

        let missing_all = resolve_user_home_dir_from(|_| None, || None);
        assert_eq!(missing_all, PathBuf::from("."));
    }

    #[test]
    fn parse_dotenv_handles_comments_exports_and_quotes() {
        let parsed = parse_dotenv(
            r#"
            # comment line
            NODE_ENV=development
            export TWIRCHAT_TWITCH_CLIENT_ID="abc123"
            CHATRIX_BACKEND_URL='http://127.0.0.1:3000'
            EMPTY=
            INVALID_LINE
            "#,
        );
        assert_eq!(
            parsed.get("NODE_ENV").map(String::as_str),
            Some("development")
        );
        assert_eq!(
            parsed.get("TWIRCHAT_TWITCH_CLIENT_ID").map(String::as_str),
            Some("abc123")
        );
        assert_eq!(
            parsed.get("CHATRIX_BACKEND_URL").map(String::as_str),
            Some("http://127.0.0.1:3000")
        );
        assert_eq!(parsed.get("EMPTY").map(String::as_str), Some(""));
        assert!(!parsed.contains_key("INVALID_LINE"));
    }
}
