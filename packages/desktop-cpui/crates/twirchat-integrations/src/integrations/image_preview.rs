use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};

use cpui::{Bitmap, Waker};
use image::imageops::FilterType;
use regex::Regex;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{ACCEPT, CONTENT_TYPE, LOCATION};
use reqwest::redirect::Policy;
use tokio::sync::{Semaphore, mpsc};
use url::Url;

pub const MAX_PREVIEW_LINKS_PER_MESSAGE: usize = 2;
pub const MAX_TELEGRAM_CAPTION_CHARS: usize = 700;

const MAX_URL_LENGTH: usize = 4096;
const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
const MAX_PAGE_BYTES: usize = 512 * 1024;
const MAX_REDIRECTS: usize = 3;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_CACHED_PREVIEWS: usize = 128;
const MAX_ACTIVE_PREVIEW_FETCHES: usize = 4;
const MAX_QUEUED_PREVIEW_FETCHES: usize = 64;

pub const PREVIEW_THUMB_MAX_W: u32 = 480;
pub const PREVIEW_THUMB_MAX_H: u32 = 320;
pub const PREVIEW_FULL_MAX_DIM: u32 = 1600;

const IMAGE_TYPES: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp"];
const IMAGE_METADATA: &[&str] = &[
    "og:image:secure_url",
    "og:image",
    "og:image:url",
    "twitter:image",
    "twitter:image:src",
];
const TITLE_METADATA: &[&str] = &["og:title", "twitter:title"];
const DESCRIPTION_METADATA: &[&str] = &["og:description", "twitter:description"];

const TELEGRAM_HOSTS: &[&str] = &["t.me", "www.t.me", "telegram.me", "www.telegram.me"];
const TELEGRAM_RESERVED: &[&str] = &[
    "c",
    "s",
    "i",
    "iv",
    "joinchat",
    "addstickers",
    "proxy",
    "share",
    "confirmphone",
    "set-language",
    "privacy",
    "faq",
    "blog",
];

/// Dedicated image/GIF hosts whose HTML pages wrap a single image via Open Graph / Twitter
/// metadata. Direct `Content-Type: image/*` responses are accepted from any public host without
/// needing to be listed here.
const IMAGE_PAGE_HOSTS: &[&str] = &[
    "imgur.com",
    "imgur.io",
    "prnt.sc",
    "prntscr.com",
    "gyazo.com",
    "ibb.co",
    "imgbb.com",
    "postimg.cc",
    "postimages.org",
    "imgbox.com",
    "imgchest.com",
    "lensdump.com",
    "freeimage.host",
    "pixhost.to",
    "paste.pics",
    "snipboard.io",
    "tenor.com",
    "giphy.com",
    "img.hishi.icu",
    "kappa.lol",
    "nuuls.com",
    "yapx.ru",
    "fastpic.org",
    "fastpic.ru",
    "radikal.cloud",
    "radikal.host",
    "wampi.ru",
    "joxi.ru",
    "joxi.net",
    "flickr.com",
    "flic.kr",
];

const LOCAL_SUFFIXES: &[&str] = &[
    ".localhost",
    ".local",
    ".internal",
    ".home.arpa",
    ".onion",
    ".invalid",
    ".test",
    ".example",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptionToken {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub href: Option<String>,
}

#[derive(Clone)]
pub struct ResolvedChatPreview {
    pub source_url: String,
    pub thumbnail: Bitmap,
    pub full: Bitmap,
    pub thumb_aspect: f32,
    pub full_aspect: f32,
    pub title: Option<String>,
    pub description: Option<String>,
    pub caption: Vec<CaptionToken>,
    pub avatar: bool,
}

impl ResolvedChatPreview {
    pub fn is_telegram_card(&self) -> bool {
        self.title.is_some()
            || self.description.is_some()
            || !self.caption.is_empty()
            || self.avatar
    }
}

fn matches_host(hostname: &str, domain: &str) -> bool {
    hostname == domain
        || hostname
            .strip_suffix(domain)
            .is_some_and(|prefix| prefix.ends_with('.'))
}

pub fn is_image_page_url(input: &str) -> bool {
    let Ok(url) = Url::parse(input) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let hostname = host.to_ascii_lowercase();
    let hostname = hostname.trim_end_matches('.');
    IMAGE_PAGE_HOSTS
        .iter()
        .any(|domain| matches_host(hostname, domain))
}

fn telegram_path_segments(input: &str) -> Option<Vec<String>> {
    let url = Url::parse(input).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    if !TELEGRAM_HOSTS.contains(&host.as_str()) {
        return None;
    }
    let segments: Vec<String> = url
        .path_segments()?
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    if segments.is_empty() || segments.len() > 2 {
        return None;
    }
    let first = segments[0].to_ascii_lowercase();
    if TELEGRAM_RESERVED.contains(&first.as_str()) {
        return None;
    }
    Some(segments)
}

pub fn is_telegram_host_url(input: &str) -> bool {
    let Ok(url) = Url::parse(input) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    TELEGRAM_HOSTS.contains(&host.to_ascii_lowercase().as_str())
}

/// Public Telegram post links (`t.me/<channel>/<postId>`); plain channel/user links are excluded.
pub fn is_telegram_post_url(input: &str) -> bool {
    let Some(segments) = telegram_path_segments(input) else {
        return false;
    };
    segments.len() == 2
        && !segments[1].is_empty()
        && segments[1].bytes().all(|b| b.is_ascii_digit())
}

/// Extracts up to 2 candidate preview URLs from chat message text (at most 1 Telegram post card;
/// non-post `t.me` links are skipped so plain Telegram channel links do not trigger useless fetches).
pub fn extract_candidate_preview_urls(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut has_telegram = false;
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
        let telegram = is_telegram_post_url(trimmed);
        if !telegram && is_telegram_host_url(trimmed) {
            continue;
        }
        if telegram && has_telegram {
            continue;
        }
        if !out.iter().any(|existing: &String| existing == trimmed) {
            out.push(trimmed.to_string());
            if telegram {
                has_telegram = true;
            }
            if out.len() >= MAX_PREVIEW_LINKS_PER_MESSAGE {
                break;
            }
        }
    }
    out
}

pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_ipv4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_ipv4(mapped);
            }
            if v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
            {
                return false;
            }
            let segs = v6.segments();
            // Reject documentation (2001:db8::/32) and IPv4-compatible (::/96)
            !((segs[0] == 0x2001 && segs[1] == 0x0db8)
                || (segs[0] == 0 && segs[1] == 0 && segs[2] == 0 && segs[3] == 0 && segs[4] == 0))
        }
    }
}

fn is_public_ipv4(v4: Ipv4Addr) -> bool {
    if v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
        || v4.is_multicast()
    {
        return false;
    }
    let [a, b, c, _] = v4.octets();
    // 0.0.0.0/8, CGNAT 100.64.0.0/10, 192.0.0.0/24, 198.18.0.0/15, 240.0.0.0/4
    !(a == 0
        || (a == 100 && (64..=127).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (18..=19).contains(&b))
        || a >= 240)
}

fn validate_public_url(raw: &str) -> Option<Url> {
    if raw.len() > MAX_URL_LENGTH {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    let trimmed = host.trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "localhost" {
        return None;
    }
    if LOCAL_SUFFIXES.iter().any(|s| trimmed.ends_with(s)) {
        return None;
    }
    if let Ok(ip) = trimmed.trim_matches(['[', ']']).parse::<IpAddr>() {
        return is_public_ip(ip).then_some(url);
    }
    if !trimmed.contains('.') {
        return None;
    }
    Some(url)
}

/// DNS resolver for preview HTTP requests that rejects any host resolving to a non-public IP.
struct PublicOnlyDnsResolver;

impl Resolve for PublicOnlyDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?
                .collect();
            if addrs.is_empty() || addrs.iter().any(|a| !is_public_ip(a.ip())) {
                return Err(Box::new(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "blocked non-public IP address",
                ))
                    as Box<dyn std::error::Error + Send + Sync>);
            }
            let iter: Addrs = Box::new(addrs.into_iter());
            Ok(iter)
        })
    }
}

fn preview_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .dns_resolver(Arc::new(PublicOnlyDnsResolver))
            .redirect(Policy::none())
            .timeout(REQUEST_TIMEOUT)
            .user_agent("TwirChat/1.0 (image-preview)")
            .build()
            .expect("preview HTTP client")
    })
}

fn decode_html_entities(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(semi_rel) = raw[i..].find(';')
            && semi_rel <= 12
        {
            let entity = &raw[i + 1..i + semi_rel];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" | "#x27" => Some('\''),
                "nbsp" => Some('\u{00a0}'),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                i += semi_rel + 1;
                continue;
            }
        }
        let ch = raw[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PageMetadata {
    pub image: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
}

/// Extracts Open Graph / Twitter card image, title, and description from HTML `<meta>` tags.
pub fn extract_og_metadata(html: &str, base_url: &Url) -> PageMetadata {
    static META_TAG_RE: OnceLock<Regex> = OnceLock::new();
    static ATTR_RE: OnceLock<Regex> = OnceLock::new();
    let meta_re =
        META_TAG_RE.get_or_init(|| Regex::new(r"(?is)<meta\b([^>]*)/?>").expect("meta re"));
    let attr_re = ATTR_RE.get_or_init(|| {
        Regex::new(r#"(?is)([a-zA-Z0-9_:-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+))"#)
            .expect("attr re")
    });

    let mut values: HashMap<String, String> = HashMap::new();
    for cap in meta_re.captures_iter(html) {
        let attrs = &cap[1];
        let mut key: Option<String> = None;
        let mut content: Option<String> = None;
        for acap in attr_re.captures_iter(attrs) {
            let name = acap[1].to_ascii_lowercase();
            let val = acap
                .get(2)
                .or_else(|| acap.get(3))
                .or_else(|| acap.get(4))
                .map(|m| m.as_str())
                .unwrap_or("");
            if name == "property" || name == "name" {
                key = Some(val.trim().to_ascii_lowercase());
            } else if name == "content" {
                content = Some(decode_html_entities(val).trim().to_string());
            }
        }
        if let (Some(k), Some(v)) = (key, content)
            && !v.is_empty()
        {
            values.entry(k).or_insert(v);
        }
    }

    let image = IMAGE_METADATA.iter().find_map(|k| {
        let raw = values.get(*k)?;
        let resolved = base_url.join(raw).ok()?;
        validate_public_url(resolved.as_str()).map(|u| u.to_string())
    });
    let title = TITLE_METADATA
        .iter()
        .find_map(|k| values.get(*k).cloned())
        .filter(|s| !s.is_empty());
    let description = DESCRIPTION_METADATA
        .iter()
        .find_map(|k| values.get(*k).cloned())
        .filter(|s| !s.is_empty());

    PageMetadata {
        image,
        title,
        description,
    }
}

pub fn trim_caption_tokens(tokens: Vec<CaptionToken>, limit: usize) -> Vec<CaptionToken> {
    if limit == 0 {
        return Vec::new();
    }
    let mut remaining = limit;
    let mut result = Vec::new();
    let mut truncated = false;

    for (idx, token) in tokens.iter().enumerate() {
        let chars: Vec<char> = token.text.chars().collect();
        if chars.len() <= remaining {
            result.push(token.clone());
            remaining -= chars.len();
            if remaining == 0 && idx + 1 < tokens.len() {
                truncated = true;
                break;
            }
            continue;
        }
        let mut cut: String = chars.into_iter().take(remaining).collect();
        cut.push('…');
        result.push(CaptionToken {
            text: cut,
            ..token.clone()
        });
        return result;
    }

    if truncated
        && let Some(last) = result.last_mut()
        && !last.text.ends_with('…')
    {
        last.text.push('…');
    }
    result
}

/// Parses formatted caption tokens from a Telegram instant-view (`t.me/s/...`) HTML page.
pub fn parse_telegram_caption(html: &str, post_key: &str) -> Vec<CaptionToken> {
    static EMOJI_RE: OnceLock<Regex> = OnceLock::new();
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    static HREF_RE: OnceLock<Regex> = OnceLock::new();
    static CLASS_EMOJI_RE: OnceLock<Regex> = OnceLock::new();

    let marker = format!("data-post=\"{post_key}\"");
    let Some(start) = html.find(&marker) else {
        return Vec::new();
    };
    let rest = &html[start + marker.len()..];
    let end = rest
        .find("data-post=\"")
        .unwrap_or_else(|| rest.len().min(128 * 1024));
    let section = &rest[..end];
    const MSG_TEXT_MARKER: &str = "<div class=\"tgme_widget_message_text";
    let Some(text_start) = section.find(MSG_TEXT_MARKER) else {
        return Vec::new();
    };
    let after_marker = &section[text_start + MSG_TEXT_MARKER.len()..];
    let Some(gt) = after_marker.find('>') else {
        return Vec::new();
    };
    let content_tail = &after_marker[gt + 1..];
    let Some(div_end) = content_tail.find("</div>") else {
        return Vec::new();
    };
    let inner = &content_tail[..div_end];

    let emoji_re = EMOJI_RE.get_or_init(|| {
        Regex::new(r"(?is)<tg-emoji\b[^>]*>.*?<b>(.*?)</b>.*?</tg-emoji>").expect("emoji re")
    });
    let cleaned = emoji_re.replace_all(inner, "$1");

    let tag_re =
        TAG_RE.get_or_init(|| Regex::new(r"(?is)</?([a-z0-9-]+)\b([^>]*)>").expect("tag re"));
    let href_re = HREF_RE.get_or_init(|| Regex::new(r#"(?is)\bhref="([^"]*)""#).expect("href re"));
    let class_emoji_re = CLASS_EMOJI_RE
        .get_or_init(|| Regex::new(r#"(?is)\bclass="[^"]*\bemoji\b[^"]*""#).expect("class re"));

    let mut tokens: Vec<CaptionToken> = Vec::new();
    let mut bold: usize = 0;
    let mut italic: usize = 0;
    let mut underline: usize = 0;
    let mut strikethrough: usize = 0;
    let mut hrefs: Vec<String> = Vec::new();
    let mut cursor = 0usize;

    let push_text = |raw: &str,
                     tokens: &mut Vec<CaptionToken>,
                     bold: usize,
                     italic: usize,
                     underline: usize,
                     strikethrough: usize,
                     hrefs: &[String]| {
        let text = decode_html_entities(raw);
        if text.is_empty() {
            return;
        }
        let href = hrefs.last().filter(|h| !h.is_empty()).cloned();
        if let Some(last) = tokens.last_mut()
            && last.bold == (bold > 0)
            && last.italic == (italic > 0)
            && last.underline == (underline > 0)
            && last.strikethrough == (strikethrough > 0)
            && last.href == href
            && !last.text.contains('\n')
            && !text.contains('\n')
        {
            last.text.push_str(&text);
            return;
        }
        tokens.push(CaptionToken {
            text,
            bold: bold > 0,
            italic: italic > 0,
            underline: underline > 0,
            strikethrough: strikethrough > 0,
            href,
        });
    };

    for cap in tag_re.captures_iter(&cleaned) {
        let full = cap.get(0).expect("full");
        push_text(
            &cleaned[cursor..full.start()],
            &mut tokens,
            bold,
            italic,
            underline,
            strikethrough,
            &hrefs,
        );
        let name = cap[1].to_ascii_lowercase();
        let attrs = &cap[2];
        let closing = full.as_str().starts_with("</");
        let is_emoji = class_emoji_re.is_match(attrs);
        match name.as_str() {
            "br" => tokens.push(CaptionToken {
                text: "\n".to_string(),
                bold: false,
                italic: false,
                underline: false,
                strikethrough: false,
                href: None,
            }),
            "b" | "strong" if !is_emoji => {
                bold = if closing {
                    bold.saturating_sub(1)
                } else {
                    bold + 1
                };
            }
            "i" | "em" if !is_emoji => {
                italic = if closing {
                    italic.saturating_sub(1)
                } else {
                    italic + 1
                };
            }
            "u" | "ins" => {
                underline = if closing {
                    underline.saturating_sub(1)
                } else {
                    underline + 1
                };
            }
            "s" | "strike" | "del" => {
                strikethrough = if closing {
                    strikethrough.saturating_sub(1)
                } else {
                    strikethrough + 1
                };
            }
            "a" => {
                if closing {
                    hrefs.pop();
                } else {
                    let href = href_re
                        .captures(attrs)
                        .and_then(|c| c.get(1))
                        .map(|m| decode_html_entities(m.as_str()))
                        .unwrap_or_default();
                    hrefs.push(href);
                }
            }
            _ => {}
        }
        cursor = full.end();
    }
    push_text(
        &cleaned[cursor..],
        &mut tokens,
        bold,
        italic,
        underline,
        strikethrough,
        &hrefs,
    );

    trim_caption_tokens(tokens, MAX_TELEGRAM_CAPTION_CHARS)
}

async fn read_bounded_body(mut resp: reqwest::Response, max_bytes: usize) -> Option<Vec<u8>> {
    if let Some(len) = resp.content_length()
        && len as usize > max_bytes
    {
        return None;
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await.ok()? {
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return None;
        }
        out.extend_from_slice(&chunk);
    }
    Some(out)
}

fn content_type_mime(resp: &reqwest::Response) -> Option<String> {
    let raw = resp.headers().get(CONTENT_TYPE)?.to_str().ok()?;
    Some(raw.split(';').next()?.trim().to_ascii_lowercase())
}

async fn fetch_with_redirects(
    client: &reqwest::Client,
    start_url: Url,
    accept: &str,
) -> Option<(Url, reqwest::Response)> {
    let mut current = start_url;
    for _ in 0..=MAX_REDIRECTS {
        let resp = client
            .get(current.clone())
            .header(ACCEPT, accept)
            .send()
            .await
            .ok()?;
        let status = resp.status();
        if matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
            let loc = resp.headers().get(LOCATION)?.to_str().ok()?;
            let next = current.join(loc).ok()?;
            current = validate_public_url(next.as_str())?;
            continue;
        }
        if !status.is_success() {
            return None;
        }
        return Some((current, resp));
    }
    None
}

fn is_generic_telegram_logo(url: &str) -> bool {
    let low = url.to_ascii_lowercase();
    low.contains("telegram.org/img/t_logo") || low.contains("t_logo_2x")
}

struct RawFetchedPreview {
    bytes: Vec<u8>,
    title: Option<String>,
    description: Option<String>,
    caption: Vec<CaptionToken>,
    avatar: bool,
}

async fn fetch_raw_preview(source_url: &str) -> Option<RawFetchedPreview> {
    let initial_url = validate_public_url(source_url)?;
    let client = preview_http_client();

    let is_tg = is_telegram_post_url(source_url);
    let allow_page = is_tg || is_image_page_url(source_url);
    let image_accept = IMAGE_TYPES.join(", ");
    let page_accept = format!("{image_accept}, text/html;q=0.9");

    let (final_url, resp) = fetch_with_redirects(
        client,
        initial_url.clone(),
        if allow_page {
            &page_accept
        } else {
            &image_accept
        },
    )
    .await?;

    let mime = content_type_mime(&resp)?;
    if IMAGE_TYPES.contains(&mime.as_str()) {
        let bytes = read_bounded_body(resp, MAX_IMAGE_BYTES).await?;
        return Some(RawFetchedPreview {
            bytes,
            title: None,
            description: None,
            caption: Vec::new(),
            avatar: false,
        });
    }

    if !allow_page || mime != "text/html" {
        return None;
    }

    let page_bytes = read_bounded_body(resp, MAX_PAGE_BYTES).await?;
    let html = String::from_utf8_lossy(&page_bytes);
    let meta = extract_og_metadata(&html, &final_url);

    let mut caption = Vec::new();
    let mut avatar = false;
    let mut image_url = meta.image.clone();

    if is_tg && let Some(segments) = telegram_path_segments(source_url) {
        let channel = &segments[0];
        let post_id = &segments[1];
        let post_key = format!("{channel}/{post_id}");
        if let Some(iv_url) = validate_public_url(&format!(
            "https://t.me/s/{}/{}",
            urlencoding::encode(channel),
            urlencoding::encode(post_id)
        )) && let Some((_, iv_resp)) = fetch_with_redirects(client, iv_url, "text/html").await
            && content_type_mime(&iv_resp).as_deref() == Some("text/html")
            && let Some(iv_bytes) = read_bounded_body(iv_resp, MAX_PAGE_BYTES).await
        {
            let iv_html = String::from_utf8_lossy(&iv_bytes);
            caption = parse_telegram_caption(&iv_html, &post_key);
        }

        let needs_avatar_fallback = image_url.as_deref().is_none_or(is_generic_telegram_logo);
        if needs_avatar_fallback
            && let Some(ch_url) =
                validate_public_url(&format!("https://t.me/{}", urlencoding::encode(channel)))
            && let Some((ch_final, ch_resp)) =
                fetch_with_redirects(client, ch_url, "text/html").await
            && content_type_mime(&ch_resp).as_deref() == Some("text/html")
            && let Some(ch_bytes) = read_bounded_body(ch_resp, MAX_PAGE_BYTES).await
        {
            let ch_html = String::from_utf8_lossy(&ch_bytes);
            let ch_meta = extract_og_metadata(&ch_html, &ch_final);
            if let Some(ch_img) = ch_meta.image
                && !is_generic_telegram_logo(&ch_img)
            {
                image_url = Some(ch_img);
                avatar = true;
            }
        }
    }

    let target_img_str = image_url?;
    let target_img_url = validate_public_url(&target_img_str)?;
    let (_, img_resp) = fetch_with_redirects(client, target_img_url, &image_accept).await?;
    let img_mime = content_type_mime(&img_resp)?;
    if !IMAGE_TYPES.contains(&img_mime.as_str()) {
        return None;
    }
    let bytes = read_bounded_body(img_resp, MAX_IMAGE_BYTES).await?;

    Some(RawFetchedPreview {
        bytes,
        title: if is_tg { meta.title } else { None },
        description: if is_tg { meta.description } else { None },
        caption,
        avatar,
    })
}

fn decode_preview_bitmaps(bytes: &[u8]) -> Option<(Bitmap, f32, Bitmap, f32)> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let img = reader.decode().ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 || (w as u64).saturating_mul(h as u64) > 25_000_000 {
        return None;
    }

    let full_img = if w > PREVIEW_FULL_MAX_DIM || h > PREVIEW_FULL_MAX_DIM {
        img.resize(
            PREVIEW_FULL_MAX_DIM,
            PREVIEW_FULL_MAX_DIM,
            FilterType::Lanczos3,
        )
    } else {
        img.clone()
    };
    let full_rgba = full_img.to_rgba8();
    let (fw, fh) = full_rgba.dimensions();
    let full_aspect = fw as f32 / fh.max(1) as f32;
    let full = Bitmap::from_rgba(fw, fh, full_rgba.into_raw())?;

    let thumb_img = if fw > PREVIEW_THUMB_MAX_W || fh > PREVIEW_THUMB_MAX_H {
        full_img.resize(
            PREVIEW_THUMB_MAX_W,
            PREVIEW_THUMB_MAX_H,
            FilterType::Triangle,
        )
    } else {
        full_img
    };
    let thumb_rgba = thumb_img.to_rgba8();
    let (tw, th) = thumb_rgba.dimensions();
    let thumb_aspect = tw as f32 / th.max(1) as f32;
    let thumbnail = Bitmap::from_rgba(tw, th, thumb_rgba.into_raw())?;

    Some((thumbnail, thumb_aspect, full, full_aspect))
}

pub async fn fetch_and_decode_chat_preview(source_url: String) -> Option<ResolvedChatPreview> {
    let raw = fetch_raw_preview(&source_url).await?;
    let bytes = raw.bytes;
    let (thumbnail, thumb_aspect, full, full_aspect) =
        tokio::task::spawn_blocking(move || decode_preview_bitmaps(&bytes))
            .await
            .ok()??;
    Some(ResolvedChatPreview {
        source_url,
        thumbnail,
        full,
        thumb_aspect,
        full_aspect,
        title: raw.title,
        description: raw.description,
        caption: raw.caption,
        avatar: raw.avatar,
    })
}

struct CachedPreviewEntry {
    preview: Option<Arc<ResolvedChatPreview>>,
    expires_at: Instant,
}

/// Bounded, non-blocking async cache for rich chat link & Telegram post previews.
pub struct ChatImagePreviewCache {
    entries: HashMap<String, CachedPreviewEntry>,
    order: VecDeque<String>,
    in_flight: HashSet<String>,
    semaphore: Arc<Semaphore>,
}

impl Default for ChatImagePreviewCache {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatImagePreviewCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            in_flight: HashSet::new(),
            semaphore: Arc::new(Semaphore::new(MAX_ACTIVE_PREVIEW_FETCHES)),
        }
    }

    pub fn get_cached(&self, url: &str) -> Option<Arc<ResolvedChatPreview>> {
        let entry = self.entries.get(url)?;
        if Instant::now() >= entry.expires_at {
            return None;
        }
        entry.preview.clone()
    }

    pub fn insert_result(&mut self, url: String, preview: Option<ResolvedChatPreview>) {
        self.in_flight.remove(&url);
        let arc = preview.map(Arc::new);
        if self.entries.contains_key(&url) {
            self.order.retain(|k| k != &url);
        }
        self.order.push_back(url.clone());
        self.entries.insert(
            url,
            CachedPreviewEntry {
                preview: arc,
                expires_at: Instant::now() + CACHE_TTL,
            },
        );
        while self.entries.len() > MAX_CACHED_PREVIEWS {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
    }

    pub fn get_or_request<F>(
        &mut self,
        url: &str,
        rt: &tokio::runtime::Handle,
        on_done: F,
    ) -> Option<Arc<ResolvedChatPreview>>
    where
        F: FnOnce(String, Option<ResolvedChatPreview>) + Send + 'static,
    {
        if let Some(entry) = self.entries.get(url)
            && Instant::now() < entry.expires_at
        {
            return entry.preview.clone();
        }
        if self.in_flight.contains(url) || self.in_flight.len() >= MAX_QUEUED_PREVIEW_FETCHES {
            return None;
        }
        let owned_url = url.to_string();
        self.in_flight.insert(owned_url.clone());
        let sem = Arc::clone(&self.semaphore);
        rt.spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };
            let resolved = fetch_and_decode_chat_preview(owned_url.clone()).await;
            on_done(owned_url, resolved);
        });
        None
    }

    /// Helper wired to a channel + CPUI waker to avoid boilerplate at call sites.
    pub fn get_or_request_signal<S>(
        &mut self,
        url: &str,
        rt: &tokio::runtime::Handle,
        tx: &mpsc::UnboundedSender<S>,
        waker: &Arc<StdMutex<Option<Waker>>>,
        wrap: impl FnOnce(String, Option<ResolvedChatPreview>) -> S + Send + 'static,
    ) -> Option<Arc<ResolvedChatPreview>>
    where
        S: Send + 'static,
    {
        let tx = tx.clone();
        let waker = Arc::clone(waker);
        self.get_or_request(url, rt, move |u, res| {
            let _ = tx.send(wrap(u, res));
            if let Ok(guard) = waker.lock()
                && let Some(w) = guard.as_ref()
            {
                w.wake();
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv6Addr;

    use super::*;

    #[test]
    fn extracts_candidate_links_with_telegram_dedup_and_non_post_skip() {
        let urls = extract_candidate_preview_urls(
            "join https://t.me/mychannel and see https://t.me/mychannel/42 and https://t.me/other/99 and https://imgur.com/abc",
        );
        assert_eq!(
            urls,
            vec![
                "https://t.me/mychannel/42".to_string(),
                "https://imgur.com/abc".to_string(),
            ]
        );
    }

    #[test]
    fn detects_image_page_hosts_and_subdomains() {
        assert!(is_image_page_url("https://imgur.com/a/xyz"));
        assert!(is_image_page_url("https://i.imgur.com/abc"));
        assert!(is_image_page_url("https://prnt.sc/12345"));
        assert!(is_image_page_url("https://kappa.lol/abc"));
        assert!(!is_image_page_url("https://evilimgur.com/abc"));
        assert!(!is_image_page_url("https://example.com/page"));
    }

    #[test]
    fn blocks_private_and_loopback_ips() {
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1))));
        assert!(!is_public_ip(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1))));
        assert!(!is_public_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(is_public_ip(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))));
        assert!(validate_public_url("http://localhost/test.png").is_none());
        assert!(validate_public_url("http://127.0.0.1/test.png").is_none());
        assert!(validate_public_url("https://cdn.example.org/img").is_some());
    }

    #[test]
    fn parses_og_metadata_and_relative_urls() {
        let html = r#"<html><head>
            <meta property="og:title" content="Cat &amp; Dog">
            <meta property="og:image" content="/media/pic.jpg">
            <meta name="twitter:description" content="Cute &quot;pets&quot;">
        </head></html>"#;
        let base = Url::parse("https://imgur.com/abc").unwrap();
        let meta = extract_og_metadata(html, &base);
        assert_eq!(meta.title.as_deref(), Some("Cat & Dog"));
        assert_eq!(
            meta.image.as_deref(),
            Some("https://imgur.com/media/pic.jpg")
        );
        assert_eq!(meta.description.as_deref(), Some("Cute \"pets\""));
    }

    #[test]
    fn parses_telegram_caption_formatting() {
        let html = r#"<div data-post="chan/42"><div class="tgme_widget_message_text js-message_text">Hello <b>world</b><br><a href="https://twir.app">link</a> <tg-emoji><b>🔥</b></tg-emoji></div></div>"#;
        let tokens = parse_telegram_caption(html, "chan/42");
        assert_eq!(tokens.len(), 5);
        assert_eq!(tokens[0].text, "Hello ");
        assert_eq!(tokens[1].text, "world");
        assert!(tokens[1].bold);
        assert_eq!(tokens[2].text, "\n");
        assert_eq!(tokens[3].text, "link");
        assert_eq!(tokens[3].href.as_deref(), Some("https://twir.app"));
        assert_eq!(tokens[4].text, " 🔥");
    }
}
