use chrono::{Local, TimeZone, Utc};
use url::Url;

use crate::model::{ChatAuthor, TimestampFormat, UsernameDisplayMode};

/// Formats a viewer count identically to GPUIX (`14.3K`, `1.2M`, or raw integer).
pub fn format_viewer_count(count: u64) -> String {
    if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 1_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

/// Formats a Unix millisecond timestamp according to `TimestampFormat`.
pub fn format_timestamp(timestamp_ms: i64, fmt: TimestampFormat) -> String {
    let Some(utc) = Utc.timestamp_millis_opt(timestamp_ms).single() else {
        return String::new();
    };
    let local = utc.with_timezone(&Local);
    match fmt {
        TimestampFormat::HhMmSs24 => local.format("%H:%M:%S").to_string(),
        TimestampFormat::HhMm24 => local.format("%H:%M").to_string(),
        TimestampFormat::HhMmSsMillis24 => local.format("%H:%M:%S%.3f").to_string(),
        TimestampFormat::HhMm12 => local.format("%I:%M %p").to_string(),
        TimestampFormat::HhMmSs12 => local.format("%I:%M:%S %p").to_string(),
    }
}

/// Formats author display name according to `UsernameDisplayMode` + optional user alias.
pub fn format_author_name(
    author: &ChatAuthor,
    mode: UsernameDisplayMode,
    alias: Option<&str>,
) -> String {
    if let Some(a) = alias.filter(|s| !s.is_empty()) {
        return a.to_string();
    }
    let display = author.display_name.trim();
    let login = author.username.as_deref().map(str::trim).unwrap_or("");
    if login.is_empty() || display.eq_ignore_ascii_case(login) {
        return if display.is_empty() {
            login.to_string()
        } else {
            display.to_string()
        };
    }
    match mode {
        UsernameDisplayMode::LocalizedAndUsername => format!("{display} ({login})"),
        UsernameDisplayMode::Localized => display.to_string(),
        UsernameDisplayMode::Username => login.to_string(),
    }
}

/// Extracts up to 2 direct image URLs from a message's text (ending in `.png`, `.jpg`, `.jpeg`,
/// `.gif`, `.webp`, `.avif`, `.bmp`).
pub fn extract_image_preview_urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in text.split_whitespace() {
        let trimmed = word.trim_matches(|c: char| {
            matches!(
                c,
                '(' | ')' | '<' | '>' | '[' | ']' | '"' | '\'' | ',' | ';'
            )
        });
        let Ok(url) = Url::parse(trimmed) else {
            continue;
        };
        if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
            continue;
        }
        let path_low = url.path().to_ascii_lowercase();
        let is_img = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".avif", ".bmp"]
            .iter()
            .any(|ext| path_low.ends_with(ext));
        if is_img && !out.iter().any(|existing: &String| existing == trimmed) {
            out.push(trimmed.to_string());
            if out.len() >= 2 {
                break;
            }
        }
    }
    out
}
