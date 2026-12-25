use std::env;
use std::path::Path;

const WATCHED_ENV_VARS: &[&str] = &[
    "RELEASE_VERSION",
    "TWIRCHAT_BACKEND_URL",
    "CHATRIX_BACKEND_URL",
    "TWIRCHAT_TWITCH_CLIENT_ID",
    "TWIRCHAT_KICK_CLIENT_ID",
    "TWIRCHAT_VK_CLIENT_ID",
    "TWIRCHAT_VKPLAY_CLIENT_ID",
    "TWIRCHAT_YOUTUBE_CLIENT_ID",
    "TWIRCHAT_YOUTUBE_CLIENT_SECRET",
    "TWIRCHAT_DONATIONALERTS_CLIENT_ID",
    "TWIRCHAT_DONATEX_CLIENT_ID",
    "APPIMAGE",
];

const WINDOWS_ICON_PATH: &str = "../desktop/assets/icon.ico";

fn main() {
    for var in WATCHED_ENV_VARS {
        println!("cargo:rerun-if-env-changed={var}");
    }
    println!("cargo:rerun-if-changed={WINDOWS_ICON_PATH}");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_windows_resources();
    }
}

fn resolved_version() -> String {
    if let Ok(raw) = env::var("RELEASE_VERSION") {
        let trimmed = raw.trim();
        let stripped = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed)
            .trim();
        if !stripped.is_empty() {
            return stripped.to_string();
        }
    }
    env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string())
}

fn pack_windows_version(version: &str) -> u64 {
    let core = version.split(['-', '+']).next().unwrap_or(version);
    let mut parts = core.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    let major = parts.next().unwrap_or(0) & 0xFFFF;
    let minor = parts.next().unwrap_or(0) & 0xFFFF;
    let patch = parts.next().unwrap_or(0) & 0xFFFF;
    let build = parts.next().unwrap_or(0) & 0xFFFF;
    (major << 48) | (minor << 32) | (patch << 16) | build
}

fn embed_windows_resources() {
    let version = resolved_version();
    let packed = pack_windows_version(&version);

    let mut res = winresource::WindowsResource::new();
    if Path::new(WINDOWS_ICON_PATH).exists() {
        res.set_icon(WINDOWS_ICON_PATH);
    } else {
        println!(
            "cargo:warning=Windows icon not found at {WINDOWS_ICON_PATH}; building without embedded icon"
        );
    }

    res.set("FileDescription", "TwirChat")
        .set("ProductName", "TwirChat")
        .set("OriginalFilename", "twirchat.exe")
        .set("InternalName", "TwirChat")
        .set("CompanyName", "TwirChat")
        .set("FileVersion", &version)
        .set("ProductVersion", &version)
        .set_version_info(winresource::VersionInfo::FILEVERSION, packed)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed);

    if let Err(err) = res.compile() {
        panic!("failed to compile Windows resources: {err}");
    }
}
