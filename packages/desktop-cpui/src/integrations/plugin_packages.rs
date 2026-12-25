use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use sha2::{Digest, Sha256};
use url::Url;
use uuid::Uuid;

use super::plugins::{
    MAX_PLUGINS, PLUGIN_API_VERSION, PluginError, PluginManifest, is_valid_plugin_id,
};

pub const MANIFEST_FILENAME: &str = "manifest.json";
pub const REMOTE_POINTER_FILENAME: &str = "remote.json";
pub const ENABLED_MARKER_FILENAME: &str = "enabled";
pub const MAX_MANIFEST_BYTES: usize = 32 * 1024;
pub const MAX_PACKAGE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_PACKAGE_ENTRIES: usize = 512;
pub const MAX_PACKAGE_DEPTH: usize = 12;
pub const MAX_REMOTE_MANIFEST_URL_LENGTH: usize = 2048;
pub const MAX_GITHUB_REF_PROBES: usize = 16;
pub const REMOTE_REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
pub const REMOTE_UPDATE_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

const RAW_GITHUB_ORIGIN: &str = "https://raw.githubusercontent.com";
const GITHUB_API_BASE: &str = "https://api.github.com";

const RESERVED_SEGMENT_STEMS: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePluginPointer {
    pub source_url: String,
    pub release: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemotePluginManifest {
    pub source_url: String,
    pub manifest: PluginManifest,
    pub manifest_hash: String,
}

#[derive(Debug, Clone)]
pub struct RemotePluginDownload {
    pub source_url: String,
    pub manifest: PluginManifest,
    pub manifest_hash: String,
    pub files: BTreeMap<String, Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScannedPlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub package_dir: PathBuf,
    pub entry_path: Option<PathBuf>,
    pub enabled: bool,
    pub status: String,
    pub error: Option<String>,
    pub source_url: Option<String>,
    pub release: Option<String>,
}

pub struct StagedRemoteUpdate {
    plugin_dir: PathBuf,
    old_release: String,
    new_pointer: RemotePluginPointer,
    pub scanned: ScannedPlugin,
    committed: bool,
    discarded: bool,
}

impl StagedRemoteUpdate {
    pub fn commit(mut self) -> Result<ScannedPlugin, PluginError> {
        if self.committed {
            return Ok(self.scanned);
        }
        if self.discarded {
            return Err(PluginError::InvalidManifest(
                "plugin update was already discarded".to_string(),
            ));
        }
        let current = read_remote_pointer(&self.plugin_dir)?;
        let Some(current) = current else {
            return Err(PluginError::InvalidManifest(
                "remote plugin pointer missing during update".to_string(),
            ));
        };
        if current.release != self.old_release || current.source_url != self.new_pointer.source_url
        {
            return Err(PluginError::InvalidManifest(
                "remote plugin changed during update".to_string(),
            ));
        }
        write_remote_pointer(&self.plugin_dir, &self.new_pointer)?;
        self.committed = true;
        let _ = std::fs::remove_dir_all(self.plugin_dir.join(&self.old_release));
        Ok(self.scanned)
    }

    pub fn discard(mut self) {
        if !self.committed && !self.discarded {
            self.discarded = true;
            let _ = std::fs::remove_dir_all(self.plugin_dir.join(&self.new_pointer.release));
        }
    }
}

/// Strips surrounding whitespace and optional matching single/double quotes from user input.
pub fn normalize_plugin_source_input(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].trim()
    } else {
        trimmed
    }
}

/// Classifies `input` as either a remote HTTPS manifest URL (`Ok(Some(url))`) or a local
/// filesystem path (`Ok(None)`). Rewrites GitHub `/blob/` and `/raw/` links to
/// `raw.githubusercontent.com`.
pub fn remote_manifest_url(input: &str) -> Result<Option<String>, PluginError> {
    let value = normalize_plugin_source_input(input);
    if value.is_empty() {
        return Ok(None);
    }

    // Windows drive letter like `C:\...` or `C:/...` is a local path, not a URL scheme.
    let bytes = value.as_bytes();
    if bytes.len() >= 2
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && !value[2..].starts_with("//")
    {
        return Ok(None);
    }

    if !has_url_scheme(value) {
        return Ok(None);
    }

    if !value
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case("https://"))
    {
        return Err(PluginError::InvalidManifest(
            "Remote plugin manifests require HTTPS.".to_string(),
        ));
    }

    let after_scheme = &value[8..];
    let authority_end = after_scheme
        .find(['/', '?', '#', '\\'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    if authority.is_empty()
        || authority.contains('@')
        || value.len() > MAX_REMOTE_MANIFEST_URL_LENGTH
    {
        return Err(PluginError::InvalidManifest(
            "Invalid remote plugin manifest URL.".to_string(),
        ));
    }

    let mut url = Url::parse(value).map_err(|_| {
        PluginError::InvalidManifest("Invalid remote plugin manifest URL.".to_string())
    })?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err(PluginError::InvalidManifest(
            "Remote plugin URLs cannot include credentials.".to_string(),
        ));
    }
    url.set_fragment(None);

    if url.scheme() == "https" && url.host_str() == Some("github.com") && url.port().is_none() {
        let segments: Vec<&str> = url
            .path()
            .strip_prefix('/')
            .unwrap_or(url.path())
            .split('/')
            .collect();
        if segments.len() >= 4
            && !segments[0].is_empty()
            && !segments[1].is_empty()
            && (segments[2] == "blob" || segments[2] == "raw")
        {
            let rest = &segments[3..];
            if rest.len() < 2 || rest.iter().any(|s| s.is_empty()) {
                return Err(PluginError::InvalidManifest(
                    "Invalid GitHub plugin manifest URL.".to_string(),
                ));
            }
            let mut raw = format!(
                "{RAW_GITHUB_ORIGIN}/{}/{}/{}",
                segments[0],
                segments[1],
                rest.join("/")
            );
            if let Some(query) = url.query() {
                raw.push('?');
                raw.push_str(query);
            }
            url = Url::parse(&raw).map_err(|_| {
                PluginError::InvalidManifest("Invalid GitHub plugin manifest URL.".to_string())
            })?;
        }
    }

    let href = url.to_string();
    if href.len() > MAX_REMOTE_MANIFEST_URL_LENGTH {
        return Err(PluginError::InvalidManifest(
            "Invalid remote plugin manifest URL.".to_string(),
        ));
    }
    Ok(Some(href))
}

fn has_url_scheme(value: &str) -> bool {
    let Some(colon) = value.find(':') else {
        return false;
    };
    if colon == 0 {
        return false;
    }
    let scheme = &value.as_bytes()[..colon];
    scheme[0].is_ascii_alphabetic()
        && scheme[1..]
            .iter()
            .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
}

fn is_valid_segment(segment: &str) -> bool {
    if segment.is_empty() || segment.len() > 160 || segment.ends_with('.') {
        return false;
    }
    let bytes = segment.as_bytes();
    if !(bytes[0].is_ascii_alphanumeric() || bytes[0] == b'_') {
        return false;
    }
    if !bytes
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
    {
        return false;
    }
    let lower = segment.to_ascii_lowercase();
    if lower == "node_modules" {
        return false;
    }
    let stem = lower.split('.').next().unwrap_or("");
    !RESERVED_SEGMENT_STEMS.contains(&stem)
}

fn is_valid_release_name(name: &str) -> bool {
    let Some(rest) = name.strip_prefix("package-") else {
        return false;
    };
    Uuid::parse_str(rest).is_ok()
        && rest
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn is_github_sha(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_valid_github_ident(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// Validates and collects all relative file paths to download for a remote plugin manifest.
pub fn validate_remote_package_paths(
    manifest: &PluginManifest,
) -> Result<Vec<String>, PluginError> {
    let mut entries: HashMap<String, (String, bool)> = HashMap::new();
    entries.insert(
        MANIFEST_FILENAME.to_string(),
        (MANIFEST_FILENAME.to_string(), false),
    );

    let mut ordered_paths = Vec::with_capacity(1 + manifest.files.len());
    let mut seen_paths = HashSet::new();
    ordered_paths.push(manifest.entry.clone());
    seen_paths.insert(manifest.entry.clone());

    let mut declared = HashSet::new();
    for file in &manifest.files {
        if !declared.insert(file.as_str()) {
            return Err(PluginError::InvalidManifest(
                "Duplicate remote plugin file.".to_string(),
            ));
        }
        if seen_paths.insert(file.clone()) {
            ordered_paths.push(file.clone());
        }
    }

    for rel_path in &ordered_paths {
        let segments: Vec<&str> = rel_path.split('/').collect();
        if segments.len() > MAX_PACKAGE_DEPTH + 1 {
            return Err(PluginError::InvalidManifest(
                "Plugin package is nested too deeply.".to_string(),
            ));
        }
        let mut prefix = String::new();
        for (idx, segment) in segments.iter().enumerate() {
            if !is_valid_segment(segment) {
                return Err(PluginError::InvalidManifest(format!(
                    "Invalid remote plugin file path: {rel_path}"
                )));
            }
            if idx > 0 {
                prefix.push('/');
            }
            prefix.push_str(segment);
            let key = prefix.to_ascii_lowercase();
            let is_dir = idx + 1 < segments.len();
            if let Some((prev_path, prev_dir)) = entries.get(&key) {
                if prev_path != &prefix || !*prev_dir || !is_dir {
                    return Err(PluginError::InvalidManifest(
                        "Conflicting remote plugin file paths.".to_string(),
                    ));
                }
            } else {
                entries.insert(key, (prefix.clone(), is_dir));
            }
            if entries.len() > MAX_PACKAGE_ENTRIES {
                return Err(PluginError::InvalidManifest(
                    "Plugin package contains too many files.".to_string(),
                ));
            }
        }
    }

    Ok(ordered_paths)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn build_plugin_http_client() -> Result<reqwest::Client, PluginError> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(REMOTE_REQUEST_TIMEOUT)
        .user_agent(format!("TwirChat/{}", crate::config::app_version()))
        .build()
        .map_err(|e| PluginError::Protocol(format!("failed to build HTTP client: {e}")))
}

async fn send_no_redirect(
    client: &reqwest::Client,
    url: &Url,
    accept: Option<&str>,
) -> Result<reqwest::Response, PluginError> {
    let mut req = client.get(url.clone());
    if let Some(accept_hdr) = accept {
        req = req.header(reqwest::header::ACCEPT, accept_hdr);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| PluginError::Protocol(format!("failed to fetch {url}: {e}")))?;
    if resp.status().is_redirection() {
        return Err(PluginError::Protocol(
            "Remote plugin downloads do not follow redirects.".to_string(),
        ));
    }
    Ok(resp)
}

async fn read_bounded_bytes(
    mut resp: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, PluginError> {
    if !resp.status().is_success() {
        return Err(PluginError::Protocol(format!(
            "Remote plugin request failed with HTTP {}.",
            resp.status().as_u16()
        )));
    }
    if let Some(cl) = resp.content_length()
        && cl > limit as u64
    {
        return Err(PluginError::InvalidManifest(
            "Remote plugin download exceeds its size limit.".to_string(),
        ));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| PluginError::Protocol(format!("failed reading remote plugin body: {e}")))?
    {
        if buf.len().saturating_add(chunk.len()) > limit {
            return Err(PluginError::InvalidManifest(
                "Remote plugin download exceeds its size limit.".to_string(),
            ));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

fn parse_manifest_bytes(bytes: &[u8]) -> Result<PluginManifest, PluginError> {
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(PluginError::InvalidManifest(
            "Expected a regular plugin manifest of at most 32 KiB.".to_string(),
        ));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| {
        PluginError::InvalidManifest("manifest.json is not valid UTF-8".to_string())
    })?;
    let manifest: PluginManifest = serde_json::from_str(text)
        .map_err(|e| PluginError::InvalidManifest(format!("invalid JSON: {e}")))?;
    Ok(manifest)
}

async fn fetch_remote_manifest_raw(
    client: &reqwest::Client,
    url: &Url,
) -> Result<(PluginManifest, Vec<u8>, String), PluginError> {
    let resp = send_no_redirect(client, url, None).await?;
    let bytes = read_bounded_bytes(resp, MAX_MANIFEST_BYTES).await?;
    let hash = sha256_hex(&bytes);
    let manifest = parse_manifest_bytes(&bytes)?;
    manifest.validate()?;
    Ok((manifest, bytes, hash))
}

pub async fn read_remote_plugin_manifest(
    client: &reqwest::Client,
    input: &str,
) -> Result<RemotePluginManifest, PluginError> {
    let Some(source_url) = remote_manifest_url(input)? else {
        return Err(PluginError::InvalidManifest(
            "Expected a remote plugin manifest URL.".to_string(),
        ));
    };
    let parsed = Url::parse(&source_url).map_err(|_| {
        PluginError::InvalidManifest("Invalid remote plugin manifest URL.".to_string())
    })?;
    let (manifest, _bytes, manifest_hash) = fetch_remote_manifest_raw(client, &parsed).await?;
    validate_remote_package_paths(&manifest)?;
    Ok(RemotePluginManifest {
        source_url,
        manifest,
        manifest_hash,
    })
}

async fn pin_github_manifest_with_endpoints(
    client: &reqwest::Client,
    raw_url: &Url,
    raw_origin: &str,
    github_api_base: &str,
) -> Result<Url, PluginError> {
    let segments: Vec<&str> = raw_url
        .path()
        .strip_prefix('/')
        .unwrap_or(raw_url.path())
        .split('/')
        .collect();
    if segments.len() < 4 || segments.iter().any(|s| s.is_empty()) {
        return Err(PluginError::InvalidManifest(
            "Invalid GitHub plugin manifest URL.".to_string(),
        ));
    }
    let owner = segments[0];
    let repo = segments[1];
    if !is_valid_github_ident(owner) || !is_valid_github_ident(repo) {
        return Err(PluginError::InvalidManifest(
            "Invalid GitHub plugin repository.".to_string(),
        ));
    }
    let path = &segments[2..];
    let explicit_ref =
        path.len() >= 3 && path[0] == "refs" && (path[1] == "heads" || path[1] == "tags");
    let start = if explicit_ref { 2 } else { 0 };
    if !explicit_ref && is_github_sha(path[0]) {
        return Ok(raw_url.clone());
    }
    if path.len().saturating_sub(1).saturating_sub(start) > MAX_GITHUB_REF_PROBES {
        return Err(PluginError::InvalidManifest(
            "The GitHub plugin URL is too deeply nested. Use a commit URL.".to_string(),
        ));
    }

    for split in (start + 1..path.len()).rev() {
        let joined = path[..split].join("/");
        let decoded_ref = urlencoding::decode(&joined).map_or(joined.clone(), |c| c.into_owned());
        let api_str = format!(
            "{}/repos/{}/{}/commits/{}",
            github_api_base.trim_end_matches('/'),
            owner,
            repo,
            urlencoding::encode(&decoded_ref)
        );
        let api_url = Url::parse(&api_str).map_err(|_| {
            PluginError::InvalidManifest("Invalid GitHub API commit URL.".to_string())
        })?;
        let resp = send_no_redirect(client, &api_url, Some("application/vnd.github.sha")).await?;
        let status = resp.status().as_u16();
        if status == 404 || status == 422 {
            continue;
        }
        let bytes = read_bounded_bytes(resp, 128).await?;
        let sha = std::str::from_utf8(&bytes).unwrap_or("").trim();
        if !is_github_sha(sha) {
            return Err(PluginError::Protocol(
                "GitHub did not return a valid plugin commit.".to_string(),
            ));
        }
        let pinned_str = format!(
            "{}/{}/{}/{}/{}",
            raw_origin.trim_end_matches('/'),
            owner,
            repo,
            sha,
            path[split..].join("/")
        );
        return Url::parse(&pinned_str).map_err(|_| {
            PluginError::InvalidManifest("Invalid pinned GitHub manifest URL.".to_string())
        });
    }

    Err(PluginError::Protocol(
        "Could not resolve the GitHub plugin ref.".to_string(),
    ))
}

pub async fn download_remote_plugin(
    client: &reqwest::Client,
    checked: &RemotePluginManifest,
) -> Result<RemotePluginDownload, PluginError> {
    download_remote_plugin_with_endpoints(client, checked, RAW_GITHUB_ORIGIN, GITHUB_API_BASE).await
}

pub async fn download_remote_plugin_with_endpoints(
    client: &reqwest::Client,
    checked: &RemotePluginManifest,
    raw_github_origin: &str,
    github_api_base: &str,
) -> Result<RemotePluginDownload, PluginError> {
    let source = Url::parse(&checked.source_url).map_err(|_| {
        PluginError::InvalidManifest("Invalid remote plugin manifest URL.".to_string())
    })?;
    let raw_origin_url = Url::parse(raw_github_origin).ok();
    let is_github = raw_origin_url
        .as_ref()
        .is_some_and(|origin| source.origin() == origin.origin());

    let (base_manifest_url, pinned_manifest_bytes) = if is_github {
        let pinned =
            pin_github_manifest_with_endpoints(client, &source, raw_github_origin, github_api_base)
                .await?;
        let (_m, bytes, hash) = fetch_remote_manifest_raw(client, &pinned).await?;
        if hash != checked.manifest_hash {
            return Err(PluginError::Protocol(
                "The remote plugin manifest changed during download. Try again.".to_string(),
            ));
        }
        (pinned, Some(bytes))
    } else {
        (source.clone(), None)
    };

    let mut files = BTreeMap::new();
    let mut remaining =
        MAX_PACKAGE_BYTES.saturating_sub(pinned_manifest_bytes.as_ref().map_or(0, Vec::len));
    let directory = base_manifest_url.join(".").map_err(|_| {
        PluginError::InvalidManifest("Invalid remote plugin base directory URL.".to_string())
    })?;

    for rel_path in validate_remote_package_paths(&checked.manifest)? {
        let file_url = directory.join(&rel_path).map_err(|_| {
            PluginError::InvalidManifest(format!("Invalid remote plugin file URL: {rel_path}"))
        })?;
        let resp = send_no_redirect(client, &file_url, None).await?;
        let bytes = read_bounded_bytes(resp, remaining).await?;
        remaining = remaining.saturating_sub(bytes.len());
        files.insert(rel_path, bytes);
    }

    let final_manifest_bytes = match pinned_manifest_bytes {
        Some(bytes) => bytes,
        None => {
            let (_m, bytes, hash) = fetch_remote_manifest_raw(client, &source).await?;
            if hash != checked.manifest_hash {
                return Err(PluginError::Protocol(
                    "The remote plugin manifest changed during download. Try again.".to_string(),
                ));
            }
            if bytes.len() > remaining {
                return Err(PluginError::InvalidManifest(
                    "Remote plugin download exceeds its size limit.".to_string(),
                ));
            }
            bytes
        }
    };
    files.insert(MANIFEST_FILENAME.to_string(), final_manifest_bytes);

    Ok(RemotePluginDownload {
        source_url: checked.source_url.clone(),
        manifest: checked.manifest.clone(),
        manifest_hash: checked.manifest_hash.clone(),
        files,
    })
}

fn expand_home_path(raw: &str) -> PathBuf {
    if raw == "~" {
        return dirs::home_dir().unwrap_or_else(|| PathBuf::from(raw));
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\"))
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

fn resolve_local_source_dir(raw_input: &str) -> Result<PathBuf, PluginError> {
    let cleaned = normalize_plugin_source_input(raw_input);
    if cleaned.is_empty() {
        return Err(PluginError::InvalidManifest(
            "Enter a local plugin path or HTTPS manifest URL.".to_string(),
        ));
    }
    let path = expand_home_path(cleaned);
    let file_name = path.file_name().and_then(|s| s.to_str());
    let meta = std::fs::metadata(&path);

    match meta {
        Ok(m) if m.is_dir() => {
            let manifest_path = path.join(MANIFEST_FILENAME);
            let manifest_meta = std::fs::symlink_metadata(&manifest_path).map_err(|e| {
                PluginError::InvalidManifest(format!(
                    "cannot read {}: {e}",
                    manifest_path.display()
                ))
            })?;
            if !manifest_meta.is_file() {
                return Err(PluginError::InvalidManifest(
                    "Expected a regular plugin manifest.json file.".to_string(),
                ));
            }
            Ok(path)
        }
        Ok(m) if m.is_file() => {
            if file_name != Some(MANIFEST_FILENAME) {
                return Err(PluginError::InvalidManifest(
                    "Select the plugin manifest.json file or its directory.".to_string(),
                ));
            }
            path.parent().map(Path::to_path_buf).ok_or_else(|| {
                PluginError::InvalidManifest(format!(
                    "cannot determine plugin directory for {}",
                    path.display()
                ))
            })
        }
        Ok(_) => Err(PluginError::InvalidManifest(format!(
            "Expected a plugin directory or manifest.json at {}",
            path.display()
        ))),
        Err(e) => Err(PluginError::InvalidManifest(format!(
            "cannot read {}: {e}",
            path.display()
        ))),
    }
}

fn verify_entry_regular_file(package_dir: &Path, entry: &str) -> Result<PathBuf, PluginError> {
    let mut cur = package_dir.to_path_buf();
    let parts: Vec<&str> = entry.split('/').collect();
    if parts.is_empty() {
        return Err(PluginError::InvalidManifest(
            "empty plugin entry path".to_string(),
        ));
    }
    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() || *part == "." || *part == ".." {
            return Err(PluginError::InvalidManifest(format!(
                "invalid entry path: {entry}"
            )));
        }
        cur.push(part);
        let meta = std::fs::symlink_metadata(&cur).map_err(|e| {
            PluginError::InvalidManifest(format!("cannot access plugin entry `{entry}`: {e}"))
        })?;
        let is_last = idx + 1 == parts.len();
        if is_last {
            if !meta.is_file() {
                return Err(PluginError::InvalidManifest(format!(
                    "plugin entry `{entry}` must be a regular file"
                )));
            }
        } else if !meta.is_dir() {
            return Err(PluginError::InvalidManifest(format!(
                "plugin entry directory `{part}` must be a directory"
            )));
        }
    }
    Ok(cur)
}

fn copy_local_package(source: &Path, destination: &Path) -> Result<(), PluginError> {
    let mut count = 0usize;
    let mut total_bytes = 0usize;

    fn copy_dir(
        from: &Path,
        to: &Path,
        depth: usize,
        count: &mut usize,
        total_bytes: &mut usize,
    ) -> Result<(), PluginError> {
        if depth > MAX_PACKAGE_DEPTH {
            return Err(PluginError::InvalidManifest(
                "Plugin package is nested too deeply.".to_string(),
            ));
        }
        std::fs::create_dir_all(to).map_err(|e| {
            PluginError::InvalidManifest(format!("failed creating plugin directory: {e}"))
        })?;
        for entry in std::fs::read_dir(from).map_err(|e| {
            PluginError::InvalidManifest(format!("failed reading plugin directory: {e}"))
        })? {
            let entry = entry.map_err(|e| {
                PluginError::InvalidManifest(format!("failed reading plugin entry: {e}"))
            })?;
            *count += 1;
            if *count > MAX_PACKAGE_ENTRIES {
                return Err(PluginError::InvalidManifest(
                    "Plugin package contains too many files.".to_string(),
                ));
            }
            let file_name = entry.file_name();
            let Some(name_str) = file_name.to_str() else {
                continue;
            };
            if name_str.starts_with('.') || name_str == "node_modules" {
                continue;
            }
            let input = entry.path();
            let output = to.join(name_str);
            let meta = std::fs::symlink_metadata(&input).map_err(|e| {
                PluginError::InvalidManifest(format!("failed inspecting plugin entry: {e}"))
            })?;
            if meta.is_dir() {
                copy_dir(&input, &output, depth + 1, count, total_bytes)?;
            } else if meta.is_file() {
                *total_bytes = total_bytes.saturating_add(meta.len() as usize);
                if *total_bytes > MAX_PACKAGE_BYTES {
                    return Err(PluginError::InvalidManifest(
                        "Plugin package exceeds the 16 MiB size limit.".to_string(),
                    ));
                }
                std::fs::copy(&input, &output).map_err(|e| {
                    PluginError::InvalidManifest(format!("failed copying plugin file: {e}"))
                })?;
            } else {
                return Err(PluginError::InvalidManifest(
                    "Plugin packages may only contain regular files and directories.".to_string(),
                ));
            }
        }
        Ok(())
    }

    copy_dir(source, destination, 0, &mut count, &mut total_bytes)
}

fn write_release_files(
    release_dir: &Path,
    files: &BTreeMap<String, Vec<u8>>,
) -> Result<(), PluginError> {
    std::fs::create_dir_all(release_dir).map_err(|e| {
        PluginError::InvalidManifest(format!("failed creating plugin release directory: {e}"))
    })?;
    for (rel_path, bytes) in files {
        let mut target = release_dir.to_path_buf();
        for seg in rel_path.split('/') {
            if seg.is_empty() || seg == "." || seg == ".." {
                return Err(PluginError::InvalidManifest(format!(
                    "unsafe plugin file path: {rel_path}"
                )));
            }
            target.push(seg);
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| {
                PluginError::InvalidManifest(format!("failed creating plugin subdirectory: {e}"))
            })?;
        }
        std::fs::write(&target, bytes).map_err(|e| {
            PluginError::InvalidManifest(format!("failed writing plugin file `{rel_path}`: {e}"))
        })?;
    }
    Ok(())
}

fn read_remote_pointer(plugin_dir: &Path) -> Result<Option<RemotePluginPointer>, PluginError> {
    let path = plugin_dir.join(REMOTE_POINTER_FILENAME);
    let meta = match std::fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(PluginError::InvalidManifest(format!(
                "cannot read remote.json: {e}"
            )));
        }
    };
    if !meta.is_file() || meta.len() as usize > MAX_MANIFEST_BYTES {
        return Err(PluginError::InvalidManifest(
            "Invalid remote plugin pointer.".to_string(),
        ));
    }
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| PluginError::InvalidManifest(format!("cannot read remote.json: {e}")))?;
    let pointer: RemotePluginPointer = serde_json::from_str(&raw)
        .map_err(|_| PluginError::InvalidManifest("Invalid remote plugin pointer.".to_string()))?;
    if !is_valid_release_name(&pointer.release) {
        return Err(PluginError::InvalidManifest(
            "Invalid remote plugin release name.".to_string(),
        ));
    }
    let Some(normalized_url) = remote_manifest_url(&pointer.source_url)? else {
        return Err(PluginError::InvalidManifest(
            "Invalid remote plugin source URL.".to_string(),
        ));
    };
    Ok(Some(RemotePluginPointer {
        source_url: normalized_url,
        release: pointer.release,
    }))
}

fn write_remote_pointer(
    plugin_dir: &Path,
    pointer: &RemotePluginPointer,
) -> Result<(), PluginError> {
    let tmp = plugin_dir.join(format!(".remote-{}.tmp", Uuid::new_v4()));
    let json = serde_json::to_string_pretty(pointer)
        .map_err(|e| PluginError::InvalidManifest(format!("cannot serialize remote.json: {e}")))?;
    if let Err(e) = std::fs::write(&tmp, json) {
        let _ = std::fs::remove_file(&tmp);
        return Err(PluginError::InvalidManifest(format!(
            "cannot write remote.json: {e}"
        )));
    }
    if let Err(e) = std::fs::rename(&tmp, plugin_dir.join(REMOTE_POINTER_FILENAME)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(PluginError::InvalidManifest(format!(
            "cannot commit remote.json: {e}"
        )));
    }
    Ok(())
}

fn load_manifest_unchecked_api(package_dir: &Path) -> Result<PluginManifest, PluginError> {
    let path = package_dir.join(MANIFEST_FILENAME);
    let meta = std::fs::symlink_metadata(&path).map_err(|e| {
        PluginError::InvalidManifest(format!("cannot read {}: {e}", path.display()))
    })?;
    if !meta.is_file() || meta.len() as usize > MAX_MANIFEST_BYTES {
        return Err(PluginError::InvalidManifest(
            "Expected a regular plugin manifest of at most 32 KiB.".to_string(),
        ));
    }
    let bytes = std::fs::read(&path).map_err(|e| {
        PluginError::InvalidManifest(format!("cannot read {}: {e}", path.display()))
    })?;
    parse_manifest_bytes(&bytes)
}

fn read_installed_plugin_dir(plugin_dir: &Path, id: &str) -> ScannedPlugin {
    let enabled = plugin_dir.join(ENABLED_MARKER_FILENAME).is_file();
    let pointer = match read_remote_pointer(plugin_dir) {
        Ok(p) => p,
        Err(err) => {
            return ScannedPlugin {
                id: id.to_string(),
                name: id.to_string(),
                version: String::new(),
                package_dir: plugin_dir.to_path_buf(),
                entry_path: None,
                enabled,
                status: "error".to_string(),
                error: Some(err.to_string()),
                source_url: None,
                release: None,
            };
        }
    };

    let package_dir = if let Some(ref ptr) = pointer {
        plugin_dir.join(&ptr.release)
    } else if plugin_dir.join("package").is_dir() {
        plugin_dir.join("package")
    } else {
        plugin_dir.to_path_buf()
    };

    let source_url = pointer.as_ref().map(|p| p.source_url.clone());
    let release = pointer.as_ref().map(|p| p.release.clone());

    let manifest = match load_manifest_unchecked_api(&package_dir) {
        Ok(m) => m,
        Err(err) => {
            return ScannedPlugin {
                id: id.to_string(),
                name: id.to_string(),
                version: String::new(),
                package_dir,
                entry_path: None,
                enabled,
                status: "error".to_string(),
                error: Some(err.to_string()),
                source_url,
                release,
            };
        }
    };

    if manifest.id != id {
        return ScannedPlugin {
            id: id.to_string(),
            name: manifest.name,
            version: manifest.version,
            package_dir,
            entry_path: None,
            enabled,
            status: "error".to_string(),
            error: Some(format!(
                "manifest id `{}` does not match directory `{id}`",
                manifest.id
            )),
            source_url,
            release,
        };
    }

    if manifest.api_version != PLUGIN_API_VERSION {
        return ScannedPlugin {
            id: id.to_string(),
            name: manifest.name,
            version: manifest.version,
            package_dir,
            entry_path: None,
            enabled,
            status: "incompatible".to_string(),
            error: Some(format!(
                "Unsupported plugin API version {} (expected {PLUGIN_API_VERSION}).",
                manifest.api_version
            )),
            source_url,
            release,
        };
    }

    if let Err(err) = manifest.validate() {
        return ScannedPlugin {
            id: id.to_string(),
            name: manifest.name,
            version: manifest.version,
            package_dir,
            entry_path: None,
            enabled,
            status: "error".to_string(),
            error: Some(err.to_string()),
            source_url,
            release,
        };
    }

    match verify_entry_regular_file(&package_dir, &manifest.entry) {
        Ok(entry_path) => ScannedPlugin {
            id: manifest.id,
            name: manifest.name,
            version: manifest.version,
            package_dir,
            entry_path: Some(entry_path),
            enabled,
            status: "disabled".to_string(),
            error: None,
            source_url,
            release,
        },
        Err(err) => ScannedPlugin {
            id: manifest.id,
            name: manifest.name,
            version: manifest.version,
            package_dir,
            entry_path: None,
            enabled,
            status: "error".to_string(),
            error: Some(err.to_string()),
            source_url,
            release,
        },
    }
}

/// Scans `<profile_dir>/plugins/` for all installed plugins (compatible with legacy TwirChat
/// `package/`, `remote.json` + `package-<uuid>/`, and `enabled` marker layout).
pub fn scan_installed_plugins(plugins_dir: &Path) -> Vec<ScannedPlugin> {
    let Ok(entries) = std::fs::read_dir(plugins_dir) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        if !is_valid_plugin_id(&name) {
            continue;
        }
        ids.push(name);
    }
    ids.sort();
    ids.truncate(MAX_PLUGINS);
    ids.into_iter()
        .map(|id| read_installed_plugin_dir(&plugins_dir.join(&id), &id))
        .collect()
}

/// Copies a local plugin directory (or parent of a local `manifest.json`) into
/// `<plugins_dir>/<id>/package/` atomically.
pub fn install_local_plugin_package(
    plugins_dir: &Path,
    source_input: &str,
    existing_ids: &HashSet<String>,
) -> Result<ScannedPlugin, PluginError> {
    if existing_ids.len() >= MAX_PLUGINS {
        return Err(PluginError::TooManyPlugins);
    }
    let source_dir = resolve_local_source_dir(source_input)?;
    let canonical_source = std::fs::canonicalize(&source_dir).map_err(|e| {
        PluginError::InvalidManifest(format!("cannot access {}: {e}", source_dir.display()))
    })?;
    std::fs::create_dir_all(plugins_dir).map_err(|e| {
        PluginError::InvalidManifest(format!("cannot create plugins directory: {e}"))
    })?;
    let canonical_root = std::fs::canonicalize(plugins_dir).map_err(|e| {
        PluginError::InvalidManifest(format!("cannot access plugins directory: {e}"))
    })?;

    if canonical_root.starts_with(&canonical_source) {
        return Err(PluginError::InvalidManifest(
            "Plugin source directory cannot contain the TwirChat plugins install directory."
                .to_string(),
        ));
    }

    let manifest = load_manifest_unchecked_api(&canonical_source)?;
    manifest.validate()?;
    verify_entry_regular_file(&canonical_source, &manifest.entry)?;

    if existing_ids.contains(&manifest.id) || plugins_dir.join(&manifest.id).exists() {
        return Err(PluginError::InvalidManifest(format!(
            "Plugin `{}` is already installed. Remove it first to reinstall.",
            manifest.id
        )));
    }

    let staging = plugins_dir.join(format!(".install-{}", Uuid::new_v4()));
    let candidate = staging.join(&manifest.id);
    let result = (|| -> Result<ScannedPlugin, PluginError> {
        std::fs::create_dir_all(&candidate).map_err(|e| {
            PluginError::InvalidManifest(format!("failed creating staging directory: {e}"))
        })?;
        copy_local_package(&canonical_source, &candidate.join("package"))?;
        let validated = read_installed_plugin_dir(&candidate, &manifest.id);
        if validated.status == "error" || validated.status == "incompatible" {
            return Err(PluginError::InvalidManifest(
                validated
                    .error
                    .unwrap_or_else(|| "invalid plugin package".to_string()),
            ));
        }
        let target = plugins_dir.join(&manifest.id);
        std::fs::rename(&candidate, &target).map_err(|e| {
            PluginError::InvalidManifest(format!("failed installing plugin package: {e}"))
        })?;
        Ok(read_installed_plugin_dir(&target, &manifest.id))
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

/// Installs a downloaded remote plugin atomically into `<plugins_dir>/<id>/package-<uuid>/`
/// with a `remote.json` pointer.
pub fn install_remote_plugin_package(
    plugins_dir: &Path,
    download: &RemotePluginDownload,
    existing_ids: &HashSet<String>,
) -> Result<ScannedPlugin, PluginError> {
    if existing_ids.len() >= MAX_PLUGINS {
        return Err(PluginError::TooManyPlugins);
    }
    let id = &download.manifest.id;
    if existing_ids.contains(id) || plugins_dir.join(id).exists() {
        return Err(PluginError::InvalidManifest(format!(
            "Plugin `{id}` is already installed. Remove it first to reinstall."
        )));
    }
    std::fs::create_dir_all(plugins_dir).map_err(|e| {
        PluginError::InvalidManifest(format!("cannot create plugins directory: {e}"))
    })?;

    let pointer = RemotePluginPointer {
        source_url: download.source_url.clone(),
        release: format!("package-{}", Uuid::new_v4()),
    };
    let staging = plugins_dir.join(format!(".install-{}", Uuid::new_v4()));
    let candidate = staging.join(id);
    let result = (|| -> Result<ScannedPlugin, PluginError> {
        std::fs::create_dir_all(&candidate).map_err(|e| {
            PluginError::InvalidManifest(format!("failed creating staging directory: {e}"))
        })?;
        write_release_files(&candidate.join(&pointer.release), &download.files)?;
        write_remote_pointer(&candidate, &pointer)?;
        let validated = read_installed_plugin_dir(&candidate, id);
        if validated.status == "error" || validated.status == "incompatible" {
            return Err(PluginError::InvalidManifest(
                validated
                    .error
                    .unwrap_or_else(|| "invalid remote plugin package".to_string()),
            ));
        }
        let target = plugins_dir.join(id);
        std::fs::rename(&candidate, &target).map_err(|e| {
            PluginError::InvalidManifest(format!("failed installing remote plugin: {e}"))
        })?;
        Ok(read_installed_plugin_dir(&target, id))
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

/// Stages a new release for an already-installed remote plugin so it can be verified/restarted
/// before switching `remote.json` atomically.
pub fn stage_remote_plugin_update(
    plugins_dir: &Path,
    plugin_id: &str,
    expected_source_url: &str,
    download: &RemotePluginDownload,
) -> Result<StagedRemoteUpdate, PluginError> {
    if download.manifest.id != plugin_id || download.source_url != expected_source_url {
        return Err(PluginError::InvalidManifest(
            "Remote plugin update does not match the installed plugin.".to_string(),
        ));
    }
    let plugin_dir = plugins_dir.join(plugin_id);
    if !plugin_dir.is_dir() {
        return Err(PluginError::NotFound(plugin_id.to_string()));
    }
    let Some(old_pointer) = read_remote_pointer(&plugin_dir)? else {
        return Err(PluginError::InvalidManifest(
            "Installed plugin has no remote update source.".to_string(),
        ));
    };
    if old_pointer.source_url != expected_source_url {
        return Err(PluginError::InvalidManifest(
            "Remote plugin source URL mismatch.".to_string(),
        ));
    }

    let new_release = format!("package-{}", Uuid::new_v4());
    let release_dir = plugin_dir.join(&new_release);
    if let Err(err) = write_release_files(&release_dir, &download.files) {
        let _ = std::fs::remove_dir_all(&release_dir);
        return Err(err);
    }

    let manifest = match load_manifest_unchecked_api(&release_dir) {
        Ok(m) => m,
        Err(err) => {
            let _ = std::fs::remove_dir_all(&release_dir);
            return Err(err);
        }
    };
    if let Err(err) = manifest
        .validate()
        .and_then(|()| verify_entry_regular_file(&release_dir, &manifest.entry).map(|_| ()))
    {
        let _ = std::fs::remove_dir_all(&release_dir);
        return Err(err);
    }

    let enabled = plugin_dir.join(ENABLED_MARKER_FILENAME).is_file();
    let entry_path = verify_entry_regular_file(&release_dir, &manifest.entry).ok();
    let scanned = ScannedPlugin {
        id: manifest.id,
        name: manifest.name,
        version: manifest.version,
        package_dir: release_dir,
        entry_path,
        enabled,
        status: if enabled { "starting" } else { "disabled" }.to_string(),
        error: None,
        source_url: Some(download.source_url.clone()),
        release: Some(new_release.clone()),
    };

    Ok(StagedRemoteUpdate {
        plugin_dir,
        old_release: old_pointer.release,
        new_pointer: RemotePluginPointer {
            source_url: download.source_url.clone(),
            release: new_release,
        },
        scanned,
        committed: false,
        discarded: false,
    })
}

pub fn write_plugin_enabled_marker(
    plugins_dir: &Path,
    plugin_id: &str,
    enabled: bool,
) -> Result<(), PluginError> {
    let plugin_dir = plugins_dir.join(plugin_id);
    if !plugin_dir.is_dir() {
        return Ok(());
    }
    let marker = plugin_dir.join(ENABLED_MARKER_FILENAME);
    if enabled {
        std::fs::write(&marker, "1").map_err(|e| {
            PluginError::InvalidManifest(format!("failed writing plugin enabled state: {e}"))
        })?;
    } else {
        match std::fs::remove_file(&marker) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(PluginError::InvalidManifest(format!(
                    "failed clearing plugin enabled state: {e}"
                )));
            }
        }
    }
    Ok(())
}

pub fn remove_plugin_package(plugins_dir: &Path, plugin_id: &str) -> Result<(), PluginError> {
    if !is_valid_plugin_id(plugin_id) {
        return Ok(());
    }
    let target = plugins_dir.join(plugin_id);
    if !target.exists() {
        return Ok(());
    }
    let staging = plugins_dir.join(format!(".remove-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&staging).map_err(|e| {
        PluginError::InvalidManifest(format!("failed preparing plugin removal: {e}"))
    })?;
    let moved = staging.join(plugin_id);
    let rename_res = std::fs::rename(&target, &moved);
    let _ = std::fs::remove_dir_all(&staging);
    rename_res
        .map_err(|e| PluginError::InvalidManifest(format!("failed removing plugin directory: {e}")))
}

/// Compares two SemVer version strings (`major.minor.patch[-prerelease]`).
pub fn compare_semver(a: &str, b: &str) -> Ordering {
    let parse = |s: &str| -> Option<(u64, u64, u64, Vec<String>)> {
        let no_build = s.trim().split('+').next()?;
        let (core, pre) = match no_build.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(str::to_string).collect()),
            None => (no_build, Vec::new()),
        };
        let mut nums = core.split('.');
        let major = nums.next()?.parse::<u64>().ok()?;
        let minor = nums.next()?.parse::<u64>().ok()?;
        let patch = nums.next()?.parse::<u64>().ok()?;
        if nums.next().is_some() {
            return None;
        }
        Some((major, minor, patch, pre))
    };

    let (Some(pa), Some(pb)) = (parse(a), parse(b)) else {
        return a.cmp(b);
    };
    let core_ord = (pa.0, pa.1, pa.2).cmp(&(pb.0, pb.1, pb.2));
    if core_ord != Ordering::Equal {
        return core_ord;
    }
    match (pa.3.is_empty(), pb.3.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => {
            for (ia, ib) in pa.3.iter().zip(pb.3.iter()) {
                let ord = match (ia.parse::<u64>(), ib.parse::<u64>()) {
                    (Ok(na), Ok(nb)) => na.cmp(&nb),
                    (Ok(_), Err(_)) => Ordering::Less,
                    (Err(_), Ok(_)) => Ordering::Greater,
                    (Err(_), Err(_)) => ia.cmp(ib),
                };
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            pa.3.len().cmp(&pb.3.len())
        }
    }
}

/// Returns true if `path` stays strictly inside `root` (no `..` escape).
pub fn is_path_inside(root: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else {
        return false;
    };
    !rel.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}
