use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex, Semaphore};
use url::Url;

use crate::domain::{BotCommandSource, sanitize_display_text};
use crate::model::{Platform, TranslationProvider, TranslationSettings};

const DEFAULT_LIBRE_ENDPOINT: &str = "https://libretranslate.com";
const DEFAULT_AZURE_ENDPOINT: &str = "https://api.cognitive.microsofttranslator.com";
const TRANSLATION_CACHE_CAPACITY: usize = 500;
const TRANSLATION_CACHE_TTL: Duration = Duration::from_secs(30 * 60);
const BOT_COMMANDS_CACHE_TTL: Duration = Duration::from_secs(5 * 60);
const TWIR_CHANNEL_ID_TTL: Duration = Duration::from_secs(5 * 60);
const TWIR_NOW_PLAYING_TTL: Duration = Duration::from_secs(15);
const TWIR_RATE_LIMIT_RETRY: Duration = Duration::from_secs(60);
const TWIR_CACHE_CAPACITY: usize = 128;
const MAX_TRANSLATION_CONCURRENT: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum TranslationError {
    #[error("text is empty or exceeds 5000 characters")]
    InvalidLength,
    #[error("invalid language code: {0}")]
    InvalidLanguage(String),
    #[error("API key is required for {0:?}")]
    ApiKeyRequired(TranslationProvider),
    #[error("invalid Morse input")]
    InvalidMorse,
    #[error("translation endpoint error: {0}")]
    Endpoint(String),
    #[error("provider HTTP error ({status}): {detail}")]
    HttpStatus { status: u16, detail: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("invalid provider response: {0}")]
    InvalidResponse(String),
    #[error("protected token was altered by translation provider")]
    ProtectedTokenModified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationRequest {
    pub text: String,
    pub source_language: Option<String>,
    pub target_language: Option<String>,
    pub provider: Option<TranslationProvider>,
    #[serde(default)]
    pub protected_terms: Vec<String>,
    pub decode_morse: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationResult {
    pub text: String,
    pub original_text: String,
    pub source_language: Option<String>,
    pub target_language: String,
    pub provider: TranslationProvider,
    pub decoded_morse: bool,
}

// ============================================================
// Morse Code Detector / Decoder / Encoder
// ============================================================

const MORSE_TABLE: &[(&str, &str)] = &[
    ("A", ".-"),
    ("B", "-..."),
    ("C", "-.-."),
    ("D", "-.."),
    ("E", "."),
    ("F", "..-."),
    ("G", "--."),
    ("H", "...."),
    ("I", ".."),
    ("J", ".---"),
    ("K", "-.-"),
    ("L", ".-.."),
    ("M", "--"),
    ("N", "-."),
    ("O", "---"),
    ("P", ".--."),
    ("Q", "--.-"),
    ("R", ".-."),
    ("S", "..."),
    ("T", "-"),
    ("U", "..-"),
    ("V", "...-"),
    ("W", ".--"),
    ("X", "-..-"),
    ("Y", "-.--"),
    ("Z", "--.."),
    ("0", "-----"),
    ("1", ".----"),
    ("2", "..---"),
    ("3", "...--"),
    ("4", "....-"),
    ("5", "....."),
    ("6", "-...."),
    ("7", "--..."),
    ("8", "---.."),
    ("9", "----."),
    (".", ".-.-.-"),
    (",", "--..--"),
    ("?", "..--.."),
    ("'", ".----."),
    ("!", "-.-.--"),
    ("/", "-..-."),
    ("(", "-.--."),
    (")", "-.--.-"),
    ("&", ".-..."),
    (":", "---..."),
    (";", "-.-.-."),
    ("=", "-...-"),
    ("+", ".-.-."),
    ("-", "-....-"),
    ("_", "..--.-"),
    ("\"", ".-..-."),
    ("$", "...-..-"),
    ("@", ".--.-."),
];

fn is_keep_token(token: &str) -> bool {
    let Some(rest) = token.strip_prefix("TWIRKEEP") else {
        return false;
    };
    let rest = rest.trim_start_matches('Q');
    let Some(digits) = rest.strip_suffix("TOKEN") else {
        return false;
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Automatically detects and decodes International Morse code (supporting `·`/`•`/`⋅` dots,
/// `−`/`–`/`—`/`_` dashes, `/` or `|` or double-space word breaks, `...---...` SOS, and
/// `TWIRKEEP*TOKEN` protected placeholders).
pub fn decode_morse_text(text: &str, explicit: bool) -> Option<String> {
    let trimmed = text.trim();
    let without_prefix = if let Some((prefix, rest)) = trimmed.split_at_checked(6)
        && prefix.eq_ignore_ascii_case("morse:")
    {
        rest.trim()
    } else {
        trimmed
    };
    let normalized: String = without_prefix
        .chars()
        .map(|c| match c {
            '·' | '•' | '⋅' => '.',
            '−' | '–' | '—' | '_' => '-',
            other => other,
        })
        .collect();

    let token_re = Regex::new(r"TWIRKEEPQ*\d+TOKEN").expect("keep token re");
    let stripped = token_re.replace_all(&normalized, "");
    if !stripped
        .chars()
        .all(|c| matches!(c, '.' | '-' | '/' | '|') || c.is_whitespace())
    {
        return None;
    }

    let morse_tokens: Vec<&str> = normalized
        .split(|c: char| c == '/' || c == '|' || c.is_whitespace())
        .filter(|t| !t.is_empty() && !is_keep_token(t))
        .collect();

    let min_tokens = if explicit { 1 } else { 2 };
    if morse_tokens.len() < min_tokens {
        return if normalized == "...---..." {
            Some("SOS".to_string())
        } else {
            None
        };
    }

    let word_split = Regex::new(r"\s*[/|]\s*|\s{2,}").expect("word split re");
    let mut decoded_words = Vec::new();
    for word in word_split.split(&normalized) {
        let mut current = String::new();
        for tok in word.split_whitespace() {
            if is_keep_token(tok) {
                if !current.is_empty() {
                    decoded_words.push(std::mem::take(&mut current));
                }
                decoded_words.push(tok.to_string());
                continue;
            }
            let letter = if tok == "...---..." {
                Some("SOS")
            } else {
                MORSE_TABLE
                    .iter()
                    .find(|&&(_, code)| code == tok)
                    .map(|&(ch, _)| ch)
            }?;
            current.push_str(letter);
        }
        if !current.is_empty() {
            decoded_words.push(current);
        }
    }

    let output = decoded_words.join(" ");
    let has_word_sep =
        normalized.contains('/') || normalized.contains('|') || normalized.contains("  ");
    if !explicit && !has_word_sep {
        let distinct: HashSet<&str> = morse_tokens.into_iter().collect();
        let has_vowel = output
            .bytes()
            .any(|b| matches!(b, b'A' | b'E' | b'I' | b'O' | b'U'));
        if distinct.len() < 2 || !has_vowel {
            return None;
        }
    }

    if output.is_empty() {
        None
    } else {
        Some(output)
    }
}

pub fn encode_morse_text(text: &str) -> String {
    let mut out_words = Vec::new();
    for word in text.split_whitespace() {
        if is_keep_token(word) {
            out_words.push(word.to_string());
            continue;
        }
        let encoded_letters: Vec<String> = word
            .to_uppercase()
            .chars()
            .map(|ch| {
                let s = ch.to_string();
                MORSE_TABLE
                    .iter()
                    .find(|&&(k, _)| k == s)
                    .map(|&(_, code)| code.to_string())
                    .unwrap_or(s)
            })
            .collect();
        out_words.push(encoded_letters.join(" "));
    }
    out_words.join(" / ")
}

// ============================================================
// Protected Token Replacement (URLs, @mentions, Emotes)
// ============================================================

pub struct ProtectedText {
    pub text: String,
    placeholders: Vec<(String, String)>,
}

impl ProtectedText {
    pub fn restore(&self, translated: &str) -> Result<String, TranslationError> {
        let mut output = translated.to_string();
        for (marker, original) in &self.placeholders {
            let pattern = Regex::new(&format!("(?i){}", regex::escape(marker)))
                .expect("marker regex compiles");
            if !pattern.is_match(&output) {
                return Err(TranslationError::ProtectedTokenModified);
            }
            output = pattern
                .replace_all(&output, |_: &regex::Captures<'_>| original.clone())
                .into_owned();
        }
        Ok(output)
    }
}

/// Replaces URLs, `@mentions`, and exact emote tokens with opaque placeholders before sending
/// text to an external translation API so emotes and mentions survive untouched.
pub fn protect_translation_text(text: &str, terms: &[String]) -> ProtectedText {
    let mut prefix = "TWIRKEEP".to_string();
    while text.contains(&prefix) {
        prefix.push('Q');
    }

    let mut term_set: HashSet<&str> = HashSet::new();
    let mut clean_terms: Vec<&str> = Vec::new();
    for t in terms {
        if !t.is_empty() && t.len() <= 200 && term_set.insert(t.as_str()) {
            clean_terms.push(t.as_str());
        }
    }
    clean_terms.sort_by_key(|b| std::cmp::Reverse(b.len()));
    clean_terms.truncate(2_000);

    let url_mention_re =
        Regex::new(r"(?:https?://|www\.)\S+|@[\p{L}\p{N}_]+").expect("url/mention re");
    let mut placeholders: Vec<(String, String)> = Vec::new();

    // Pass 1: protect URLs and @mentions.
    let step1 = url_mention_re
        .replace_all(text, |caps: &regex::Captures<'_>| {
            let marker = format!("{prefix}{}TOKEN", placeholders.len());
            placeholders.push((marker.clone(), caps[0].to_string()));
            marker
        })
        .into_owned();

    if clean_terms.is_empty() {
        return ProtectedText {
            text: step1,
            placeholders,
        };
    }

    // Pass 2: protect whitespace-delimited emote tokens without lookaround (linear-time Rust regex).
    let term_lookup: HashSet<&str> = clean_terms.into_iter().collect();
    let mut out = String::with_capacity(step1.len());
    let mut chars = step1.char_indices().peekable();
    while let Some(&(start, ch)) = chars.peek() {
        if ch.is_whitespace() {
            out.push(ch);
            chars.next();
            continue;
        }
        let mut end = start + ch.len_utf8();
        chars.next();
        while let Some(&(idx, next_ch)) = chars.peek() {
            if next_ch.is_whitespace() {
                break;
            }
            end = idx + next_ch.len_utf8();
            chars.next();
        }
        let token = &step1[start..end];
        if term_lookup.contains(token) {
            let marker = format!("{prefix}{}TOKEN", placeholders.len());
            placeholders.push((marker.clone(), token.to_string()));
            out.push_str(&marker);
        } else {
            out.push_str(token);
        }
    }

    ProtectedText {
        text: out,
        placeholders,
    }
}

fn provider_language(provider: TranslationProvider, lang: &str, is_source: bool) -> String {
    let lower = lang.to_ascii_lowercase();
    match provider {
        TranslationProvider::Deepl => match lower.as_str() {
            "en" => if is_source { "EN" } else { "EN-US" }.to_string(),
            "pt" => if is_source { "PT" } else { "PT-PT" }.to_string(),
            "zh-cn" => if is_source { "ZH" } else { "ZH-HANS" }.to_string(),
            "zh-tw" => if is_source { "ZH" } else { "ZH-HANT" }.to_string(),
            "iw" => "HE".to_string(),
            "tl" => "FIL".to_string(),
            _ => lang.to_ascii_uppercase(),
        },
        TranslationProvider::Azure | TranslationProvider::MicrosoftFree => match lower.as_str() {
            "zh-cn" => "zh-Hans".to_string(),
            "zh-tw" => "zh-Hant".to_string(),
            "iw" => "he".to_string(),
            "tl" => "fil".to_string(),
            "ku" => "kmr".to_string(),
            "mn" => "mn-Cyrl".to_string(),
            "no" => "nb".to_string(),
            "sr" => "sr-Cyrl".to_string(),
            _ => lang.to_string(),
        },
        TranslationProvider::GoogleCloud => match lower.as_str() {
            "iw" => "he".to_string(),
            "tl" => "fil".to_string(),
            _ => lang.to_string(),
        },
        _ => {
            if lower == "iw" {
                "he".to_string()
            } else {
                lang.to_string()
            }
        }
    }
}

fn decode_basic_html(input: &str, strip_tags: bool) -> String {
    let s = if strip_tags {
        let br_re = Regex::new(r"(?i)<br\s*/?\s*>").expect("br re");
        let tag_re = Regex::new(r"<[^>]*>").expect("tag re");
        let with_nl = br_re.replace_all(input, "\n");
        tag_re.replace_all(&with_nl, "").into_owned()
    } else {
        input.to_string()
    };
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ")
}

#[derive(Default)]
struct TranslationCache {
    map: HashMap<String, (TranslationResult, Instant)>,
    order: VecDeque<String>,
}

impl TranslationCache {
    fn get(&mut self, key: &str, now: Instant) -> Option<TranslationResult> {
        let (res, exp) = self.map.get(key)?;
        if *exp <= now {
            return None;
        }
        let cloned = res.clone();
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.to_string());
        Some(cloned)
    }

    fn insert(&mut self, key: String, res: TranslationResult) {
        let exp = Instant::now() + TRANSLATION_CACHE_TTL;
        if self.map.contains_key(&key) {
            self.map.insert(key.clone(), (res, exp));
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
            self.order.push_back(key);
            return;
        }
        while self.map.len() >= TRANSLATION_CACHE_CAPACITY {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            self.map.remove(&oldest);
        }
        self.map.insert(key.clone(), (res, exp));
        self.order.push_back(key);
    }
}

/// Complete multi-provider translation client covering all 6 providers + automatic Morse code.
#[derive(Clone)]
pub struct TranslationClient {
    http: reqwest::Client,
    cache: Arc<Mutex<TranslationCache>>,
    semaphore: Arc<Semaphore>,
}

impl Default for TranslationClient {
    fn default() -> Self {
        Self::new()
    }
}

impl TranslationClient {
    pub fn new() -> Self {
        let http = crate::net::http::shared_http_client();
        Self {
            http,
            cache: Arc::new(Mutex::new(TranslationCache::default())),
            semaphore: Arc::new(Semaphore::new(MAX_TRANSLATION_CONCURRENT)),
        }
    }

    pub async fn clear_cache(&self) {
        let mut guard = self.cache.lock().await;
        guard.map.clear();
        guard.order.clear();
    }

    pub async fn translate(
        &self,
        req: &TranslationRequest,
        settings: &TranslationSettings,
        api_key: Option<&str>,
    ) -> Result<TranslationResult, TranslationError> {
        let provider = req.provider.unwrap_or(settings.provider);
        let original = req.text.trim();
        if original.is_empty() || original.chars().count() > 5_000 {
            return Err(TranslationError::InvalidLength);
        }
        let source = req
            .source_language
            .as_deref()
            .unwrap_or(&settings.source_language)
            .trim()
            .to_string();
        let target = req
            .target_language
            .as_deref()
            .unwrap_or(&settings.target_language)
            .trim()
            .to_string();
        if source.is_empty() {
            return Err(TranslationError::InvalidLanguage("source".to_string()));
        }
        if target.is_empty() {
            return Err(TranslationError::InvalidLanguage("target".to_string()));
        }

        let decode_morse = req.decode_morse.unwrap_or(settings.decode_morse);
        let cache_key = serde_json::to_string(&(
            provider,
            &source,
            &target,
            original,
            &req.protected_terms,
            decode_morse,
            &settings.libre_endpoint,
            &settings.azure_endpoint,
            &settings.azure_region,
        ))
        .unwrap_or_else(|_| original.to_string());

        if let Some(hit) = self.cache.lock().await.get(&cache_key, Instant::now()) {
            return Ok(hit);
        }

        let _permit = self
            .semaphore
            .acquire()
            .await
            .map_err(|e| TranslationError::Network(e.to_string()))?;

        let protected = protect_translation_text(original, &req.protected_terms);
        let morse_decoded = if decode_morse || source.eq_ignore_ascii_case("morse") {
            decode_morse_text(&protected.text, source.eq_ignore_ascii_case("morse"))
        } else {
            None
        };
        if source.eq_ignore_ascii_case("morse") && morse_decoded.is_none() {
            return Err(TranslationError::InvalidMorse);
        }

        let (translated_text, detected_source) = if target.eq_ignore_ascii_case("morse") {
            let input_for_morse = morse_decoded.as_deref().unwrap_or(&protected.text);
            (
                encode_morse_text(input_for_morse),
                if morse_decoded.is_some() {
                    Some("morse".to_string())
                } else if source.eq_ignore_ascii_case("auto") {
                    None
                } else {
                    Some(source.clone())
                },
            )
        } else if let Some(ref decoded) = morse_decoded
            && target.eq_ignore_ascii_case("en")
        {
            (decoded.clone(), Some("morse".to_string()))
        } else {
            let src_for_api = if morse_decoded.is_some() {
                "en"
            } else {
                source.as_str()
            };
            let text_for_api = morse_decoded.as_deref().unwrap_or(&protected.text);
            self.call_provider(
                provider,
                text_for_api,
                src_for_api,
                &target,
                settings,
                api_key,
            )
            .await?
        };

        let restored = protected.restore(&translated_text)?;
        let result = TranslationResult {
            text: restored,
            original_text: original.to_string(),
            source_language: if morse_decoded.is_some() {
                Some("morse".to_string())
            } else {
                detected_source.or_else(|| (!source.eq_ignore_ascii_case("auto")).then_some(source))
            },
            target_language: target,
            provider,
            decoded_morse: morse_decoded.is_some(),
        };
        self.cache.lock().await.insert(cache_key, result.clone());
        Ok(result)
    }

    async fn call_provider(
        &self,
        provider: TranslationProvider,
        text: &str,
        source: &str,
        target: &str,
        settings: &TranslationSettings,
        api_key: Option<&str>,
    ) -> Result<(String, Option<String>), TranslationError> {
        let key = api_key.unwrap_or("").trim();
        if matches!(
            provider,
            TranslationProvider::Deepl
                | TranslationProvider::GoogleCloud
                | TranslationProvider::Azure
        ) && key.is_empty()
        {
            return Err(TranslationError::ApiKeyRequired(provider));
        }
        let target_lang = provider_language(provider, target, false);
        let source_lang = if source.eq_ignore_ascii_case("auto") {
            None
        } else {
            Some(provider_language(provider, source, true))
        };

        let resp = match provider {
            TranslationProvider::GoogleFree => {
                let mut url = Url::parse("https://translate.googleapis.com/translate_a/single")
                    .map_err(|e| TranslationError::Endpoint(e.to_string()))?;
                url.query_pairs_mut()
                    .append_pair("client", "gtx")
                    .append_pair("sl", source)
                    .append_pair("tl", &target_lang)
                    .append_pair("dt", "t")
                    .append_pair("q", text);
                self.http.get(url).send().await
            }
            TranslationProvider::MicrosoftFree => {
                let mut url = Url::parse("https://edge.microsoft.com/translate/translatetext")
                    .map_err(|e| TranslationError::Endpoint(e.to_string()))?;
                url.query_pairs_mut()
                    .append_pair("isEnterpriseClient", "false")
                    .append_pair("to", &target_lang);
                if let Some(ref from) = source_lang {
                    url.query_pairs_mut().append_pair("from", from);
                }
                let escaped = text
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
                    .replace('"', "&quot;")
                    .replace('\n', "<br>");
                self.http.post(url).json(&json!([escaped])).send().await
            }
            TranslationProvider::Deepl => {
                let host = if key.to_ascii_lowercase().ends_with(":fx") {
                    "api-free.deepl.com"
                } else {
                    "api.deepl.com"
                };
                let url = format!("https://{host}/v2/translate");
                let mut body = serde_json::Map::new();
                body.insert("text".to_string(), json!([text]));
                body.insert("target_lang".to_string(), json!(target_lang));
                if let Some(ref from) = source_lang {
                    body.insert("source_lang".to_string(), json!(from));
                }
                self.http
                    .post(url)
                    .header("Authorization", format!("DeepL-Auth-Key {key}"))
                    .json(&Value::Object(body))
                    .send()
                    .await
            }
            TranslationProvider::GoogleCloud => {
                let url = "https://translation.googleapis.com/language/translate/v2";
                let mut body = serde_json::Map::new();
                body.insert("q".to_string(), json!(text));
                body.insert("target".to_string(), json!(target_lang));
                body.insert("format".to_string(), json!("text"));
                if let Some(ref from) = source_lang {
                    body.insert("source".to_string(), json!(from));
                }
                self.http
                    .post(url)
                    .header("X-Goog-Api-Key", key)
                    .json(&Value::Object(body))
                    .send()
                    .await
            }
            TranslationProvider::Libretranslate => {
                let base = settings
                    .libre_endpoint
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(DEFAULT_LIBRE_ENDPOINT)
                    .trim_end_matches('/')
                    .trim_end_matches("/translate");
                let url = format!("{base}/translate");
                let mut body = serde_json::Map::new();
                body.insert("q".to_string(), json!(text));
                body.insert("source".to_string(), json!(source));
                body.insert("target".to_string(), json!(target_lang));
                body.insert("format".to_string(), json!("text"));
                if !key.is_empty() {
                    body.insert("api_key".to_string(), json!(key));
                }
                self.http.post(url).json(&Value::Object(body)).send().await
            }
            TranslationProvider::Azure => {
                let mut base = settings
                    .azure_endpoint
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(DEFAULT_AZURE_ENDPOINT)
                    .trim_end_matches('/')
                    .trim_end_matches("/translate")
                    .to_string();
                if let Ok(parsed) = Url::parse(&base)
                    && parsed
                        .host_str()
                        .is_some_and(|h| h.ends_with(".cognitiveservices.azure.com"))
                    && parsed.path() == "/"
                {
                    base.push_str("/translator/text/v3.0");
                }
                let mut url = Url::parse(&format!("{base}/translate"))
                    .map_err(|e| TranslationError::Endpoint(e.to_string()))?;
                url.query_pairs_mut()
                    .append_pair("api-version", "3.0")
                    .append_pair("to", &target_lang);
                if let Some(ref from) = source_lang {
                    url.query_pairs_mut().append_pair("from", from);
                }
                let mut req = self
                    .http
                    .post(url)
                    .header("Ocp-Apim-Subscription-Key", key)
                    .json(&json!([{ "Text": text }]));
                if let Some(region) = settings.azure_region.as_deref().filter(|s| !s.is_empty()) {
                    req = req.header("Ocp-Apim-Subscription-Region", region);
                }
                req.send().await
            }
        }
        .map_err(|e| TranslationError::Network(e.to_string()))?;

        let status = resp.status();
        let val: Value = resp
            .json()
            .await
            .map_err(|e| TranslationError::InvalidResponse(e.to_string()))?;
        if !status.is_success() {
            let mut detail = val
                .get("error")
                .and_then(|e| {
                    e.as_str()
                        .or_else(|| e.get("message").and_then(Value::as_str))
                })
                .or_else(|| val.get("message").and_then(Value::as_str))
                .unwrap_or("")
                .to_string();
            if !key.is_empty() {
                detail = detail.replace(key, "[redacted]");
            }
            let max_len = detail.floor_char_boundary(250);
            detail.truncate(max_len);
            return Err(TranslationError::HttpStatus {
                status: status.as_u16(),
                detail,
            });
        }

        let (output, detected) = match provider {
            TranslationProvider::GoogleFree => {
                let arr = val.as_array().ok_or_else(|| {
                    TranslationError::InvalidResponse("expected array".to_string())
                })?;
                let segments = arr.first().and_then(Value::as_array).ok_or_else(|| {
                    TranslationError::InvalidResponse("missing segments".to_string())
                })?;
                let mut joined = String::new();
                for seg in segments {
                    if let Some(part) = seg
                        .as_array()
                        .and_then(|s| s.first())
                        .and_then(Value::as_str)
                    {
                        joined.push_str(part);
                    }
                }
                let det = arr
                    .get(2)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                (joined, det)
            }
            TranslationProvider::MicrosoftFree | TranslationProvider::Azure => {
                let first = val
                    .as_array()
                    .and_then(|a| a.first())
                    .ok_or_else(|| TranslationError::InvalidResponse("missing item".to_string()))?;
                let raw = first
                    .get("translations")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(|t| t.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let out = if provider == TranslationProvider::MicrosoftFree {
                    decode_basic_html(raw, true)
                } else {
                    raw.to_string()
                };
                let det = first
                    .get("detectedLanguage")
                    .and_then(|d| d.get("language"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                (out, det)
            }
            TranslationProvider::Deepl => {
                let first = val
                    .get("translations")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .ok_or_else(|| {
                        TranslationError::InvalidResponse("missing translations".to_string())
                    })?;
                let out = first
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let det = first
                    .get("detected_source_language")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                (out, det)
            }
            TranslationProvider::GoogleCloud => {
                let first = val
                    .get("data")
                    .and_then(|d| d.get("translations"))
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .ok_or_else(|| {
                        TranslationError::InvalidResponse("missing translations".to_string())
                    })?;
                let out = decode_basic_html(
                    first
                        .get("translatedText")
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    false,
                );
                let det = first
                    .get("detectedSourceLanguage")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                (out, det)
            }
            TranslationProvider::Libretranslate => {
                let out = val
                    .get("translatedText")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let det = val
                    .get("detectedLanguage")
                    .and_then(|d| d.get("language"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                (out, det)
            }
        };

        if output.trim().is_empty() {
            return Err(TranslationError::InvalidResponse(
                "provider returned empty translation".to_string(),
            ));
        }
        Ok((output, detected))
    }
}

// ============================================================
// Bot Command Catalog Fetcher (Twir, Jeetbot, Fossabot, Nightbot, Streamlabs, StreamElements, Potat, Supibot)
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BotProvider {
    Twir,
    Jeetbot,
    Fossabot,
    Nightbot,
    Streamlabs,
    StreamElements,
    Potat,
    Supibot,
}

impl BotProvider {
    pub const fn to_source(self) -> BotCommandSource {
        match self {
            BotProvider::Twir => BotCommandSource::Twir,
            BotProvider::Jeetbot => BotCommandSource::Jeetbot,
            BotProvider::Fossabot => BotCommandSource::Fossabot,
            BotProvider::Nightbot => BotCommandSource::Nightbot,
            BotProvider::Streamlabs => BotCommandSource::Streamlabs,
            BotProvider::StreamElements => BotCommandSource::StreamElements,
            BotProvider::Potat => BotCommandSource::Potat,
            BotProvider::Supibot => BotCommandSource::Supibot,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChannelBotPresence {
    Known(HashSet<BotCommandSource>),
    Unknown,
}

impl ChannelBotPresence {
    pub fn allows(&self, source: BotCommandSource) -> bool {
        if source == BotCommandSource::Twir {
            return true;
        }
        match self {
            ChannelBotPresence::Unknown => true,
            ChannelBotPresence::Known(active) => active.contains(&source),
        }
    }
}

pub fn detect_active_bots_from_logins<'a>(
    logins: impl IntoIterator<Item = &'a str>,
) -> HashSet<BotCommandSource> {
    let mut active = HashSet::new();
    for raw in logins {
        let login = raw.trim().trim_start_matches('@').to_ascii_lowercase();
        match login.as_str() {
            "jeetbot" => {
                active.insert(BotCommandSource::Jeetbot);
            }
            "fossabot" => {
                active.insert(BotCommandSource::Fossabot);
            }
            "nightbot" => {
                active.insert(BotCommandSource::Nightbot);
            }
            "streamlabs" => {
                active.insert(BotCommandSource::Streamlabs);
            }
            "streamelements" => {
                active.insert(BotCommandSource::StreamElements);
            }
            "potatbotat" => {
                active.insert(BotCommandSource::Potat);
            }
            "supibot" => {
                active.insert(BotCommandSource::Supibot);
            }
            _ => {}
        }
    }
    active
}

pub fn parse_twitch_chatters_presence(val: &Value) -> ChannelBotPresence {
    let mut logins: Vec<&str> = Vec::new();
    if let Some(chatters) = val
        .get("data")
        .and_then(|d| d.get("chatters"))
        .and_then(Value::as_array)
    {
        for entry in chatters {
            if let Some(login) = entry.get("login").and_then(Value::as_str) {
                logins.push(login);
            } else if let Some(login) = entry.as_str() {
                logins.push(login);
            }
        }
    } else if let Some(chatters_obj) = val.get("chatters").and_then(Value::as_object) {
        for group in chatters_obj.values() {
            if let Some(arr) = group.as_array() {
                for entry in arr {
                    if let Some(login) = entry.as_str() {
                        logins.push(login);
                    } else if let Some(login) = entry.get("login").and_then(Value::as_str) {
                        logins.push(login);
                    }
                }
            }
        }
    } else if let Some(arr) = val.get("data").and_then(Value::as_array) {
        for entry in arr {
            if let Some(login) = entry
                .get("user_login")
                .or_else(|| entry.get("login"))
                .and_then(Value::as_str)
            {
                logins.push(login);
            }
        }
    }

    if logins.is_empty() {
        ChannelBotPresence::Unknown
    } else {
        ChannelBotPresence::Known(detect_active_bots_from_logins(logins))
    }
}

pub fn parse_streamlabs_user_token(val: &Value, channel_login: &str) -> Option<String> {
    let primary = val.get("primary_account")?;
    let account_type = primary.get("type").and_then(Value::as_str)?;
    if account_type != "twitch_account" {
        return None;
    }
    let username = primary.get("username").and_then(Value::as_str)?.trim();
    if !username.eq_ignore_ascii_case(channel_login.trim()) {
        return None;
    }
    val.get("token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub fn is_streamlabs_cloudbot_enabled(val: &Value) -> bool {
    val.get("enabled").and_then(Value::as_bool) == Some(true)
        && val.get("commands").and_then(Value::as_bool) == Some(true)
}

pub fn parse_streamlabs_commands(val: &Value) -> Vec<BotCommandEntry> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in arr {
        let level = item
            .get("permission")
            .and_then(|p| p.get("level"))
            .and_then(Value::as_u64)
            .or_else(|| {
                item.get("static_permission")
                    .and_then(|p| p.get("level"))
                    .and_then(Value::as_u64)
            })
            .unwrap_or(0);
        if (level & 1) != 1 {
            continue;
        }
        let Some(raw) = item.get("command").and_then(Value::as_str) else {
            continue;
        };
        let Some(name) = raw.trim().strip_prefix('!') else {
            continue;
        };
        if name.is_empty() || name.contains(char::is_whitespace) {
            continue;
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            continue;
        }
        out.push(BotCommandEntry {
            provider: BotProvider::Streamlabs,
            prefix: "!".to_string(),
            name: name.to_string(),
            alias_for: None,
            description: None,
        });
    }
    out
}

pub fn parse_streamelements_channel_id(val: &Value, channel_login: &str) -> Option<String> {
    let provider = val.get("provider").and_then(Value::as_str)?;
    if !provider.eq_ignore_ascii_case("twitch") {
        return None;
    }
    let username = val.get("username").and_then(Value::as_str)?.trim();
    if !username.eq_ignore_ascii_case(channel_login.trim()) {
        return None;
    }
    let id = val.get("_id").and_then(Value::as_str)?.trim();
    if id.len() != 24 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(id.to_string())
}

pub fn parse_streamelements_commands(val: &Value) -> Vec<BotCommandEntry> {
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in arr {
        let enabled = item
            .get("enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let hidden = item.get("hidden").and_then(Value::as_bool).unwrap_or(false);
        let access_level = item
            .get("accessLevel")
            .and_then(Value::as_u64)
            .unwrap_or(100);
        let enabled_online = item
            .get("enabledOnline")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let enabled_offline = item
            .get("enabledOffline")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !enabled || hidden || access_level > 100 || (!enabled_online && !enabled_offline) {
            continue;
        }
        let Some(raw) = item.get("command").and_then(Value::as_str) else {
            continue;
        };
        let primary = raw.trim().trim_start_matches('!');
        if primary.is_empty() || primary.contains(char::is_whitespace) {
            continue;
        }
        if seen.insert(primary.to_ascii_lowercase()) {
            out.push(BotCommandEntry {
                provider: BotProvider::StreamElements,
                prefix: "!".to_string(),
                name: primary.to_string(),
                alias_for: None,
                description: None,
            });
        }
        if let Some(aliases) = item.get("aliases").and_then(Value::as_array) {
            for alias_val in aliases {
                let Some(raw_alias) = alias_val.as_str() else {
                    continue;
                };
                let alias = raw_alias.trim().trim_start_matches('!');
                if alias.is_empty() || alias.contains(char::is_whitespace) {
                    continue;
                }
                if seen.insert(alias.to_ascii_lowercase()) {
                    out.push(BotCommandEntry {
                        provider: BotProvider::StreamElements,
                        prefix: "!".to_string(),
                        name: alias.to_string(),
                        alias_for: Some(primary.to_string()),
                        description: None,
                    });
                }
            }
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BotCommandEntry {
    pub provider: BotProvider,
    pub prefix: String,
    pub name: String,
    pub alias_for: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TwirNowPlayingTrack {
    pub title: String,
    pub artist: String,
    pub image_url: Option<String>,
    pub track_url: Option<String>,
}

impl TwirNowPlayingTrack {
    /// Text copied to the clipboard when clicking the Now Playing copy button
    /// (matches GPUIX `ChatTwirNowPlaying.tsx`: prefers `track_url`, else `title · artist` or `title`).
    pub fn copy_text(&self) -> String {
        if let Some(url) = self.track_url.as_deref().filter(|s| !s.is_empty()) {
            return url.to_string();
        }
        self.display_label()
    }

    /// Combined display string (`"{title} · {artist}"` or `"{title}"`).
    pub fn display_label(&self) -> String {
        if self.artist.is_empty() {
            self.title.clone()
        } else {
            format!("{} · {}", self.title, self.artist)
        }
    }
}

fn validate_twir_https_url(value: Option<&str>) -> Option<String> {
    let raw = value?.trim();
    if raw.is_empty() || raw.len() > 2_048 {
        return None;
    }
    let parsed = Url::parse(raw).ok()?;
    if parsed.scheme() != "https"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
    {
        return None;
    }
    Some(parsed.into())
}

/// Parses Twir's `/v1/channels/{id}/now-playing` JSON response into an optional
/// `TwirNowPlayingTrack` with sanitized text and validated HTTPS URLs.
pub fn parse_twir_now_playing_response(val: &Value) -> Option<TwirNowPlayingTrack> {
    let d = val.get("data")?;
    if d.is_null() {
        return None;
    }
    let raw_title = d.get("title")?.as_str()?;
    let title = sanitize_display_text(raw_title).trim().to_string();
    if title.is_empty() || title.len() > 512 {
        return None;
    }
    let raw_artist = d.get("artist").and_then(Value::as_str).unwrap_or("");
    let artist = sanitize_display_text(raw_artist).trim().to_string();
    let image_url = validate_twir_https_url(d.get("imageUrl").and_then(Value::as_str));
    let track_url = [
        "trackUrl",
        "trackLink",
        "spotifyUrl",
        "spotifyLink",
        "url",
        "link",
        "songUrl",
        "songLink",
    ]
    .iter()
    .find_map(|field| validate_twir_https_url(d.get(*field).and_then(Value::as_str)));
    Some(TwirNowPlayingTrack {
        title,
        artist,
        image_url,
        track_url,
    })
}

type BotCommandsCache = Arc<Mutex<HashMap<String, (Vec<BotCommandEntry>, Instant)>>>;
type BotPresenceCache = Arc<Mutex<HashMap<String, (ChannelBotPresence, Instant)>>>;
type TwirChannelIdCache = Arc<Mutex<HashMap<String, (Option<String>, Instant)>>>;
type NowPlayingCache = Arc<Mutex<HashMap<String, (Option<TwirNowPlayingTrack>, Instant)>>>;

#[derive(Clone)]
pub struct BotIntegrationsClient {
    http: reqwest::Client,
    twir_api_base: String,
    commands_cache: BotCommandsCache,
    bot_presence_cache: BotPresenceCache,
    twir_channel_cache: TwirChannelIdCache,
    now_playing_cache: NowPlayingCache,
    now_playing_retry_at: Arc<Mutex<Option<Instant>>>,
}

impl Default for BotIntegrationsClient {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedChannelTranslation {
    pub auto_incoming: bool,
    pub outgoing_mode: crate::model::OutgoingTranslationMode,
    pub source_language: String,
    pub target_language: String,
}

/// Resolves effective incoming/outgoing translation settings for `(platform, channel_id)`,
/// applying per-channel overrides over global defaults.
pub fn resolve_channel_translation(
    settings: &TranslationSettings,
    platform: Platform,
    channel_id: &str,
) -> ResolvedChannelTranslation {
    let norm = platform.normalize_channel_id(channel_id);
    let ov = settings.channels.iter().find(|c| {
        c.platform == platform
            && platform
                .normalize_channel_id(&c.channel_id)
                .eq_ignore_ascii_case(&norm)
    });
    ResolvedChannelTranslation {
        auto_incoming: ov
            .and_then(|c| c.incoming)
            .unwrap_or(settings.auto_incoming),
        outgoing_mode: ov
            .and_then(|c| c.outgoing_mode)
            .unwrap_or(settings.outgoing_mode),
        source_language: ov
            .and_then(|c| c.source_language.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| settings.source_language.clone()),
        target_language: ov
            .and_then(|c| c.target_language.clone())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| settings.target_language.clone()),
    }
}

impl BotIntegrationsClient {
    pub fn new() -> Self {
        Self::with_twir_api_base("https://twir.app/api".to_string())
    }

    pub fn with_twir_api_base(twir_api_base: String) -> Self {
        let http = crate::net::http::shared_http_client();
        Self {
            http,
            twir_api_base: twir_api_base.trim_end_matches('/').to_string(),
            commands_cache: Arc::new(Mutex::new(HashMap::new())),
            bot_presence_cache: Arc::new(Mutex::new(HashMap::new())),
            twir_channel_cache: Arc::new(Mutex::new(HashMap::new())),
            now_playing_cache: Arc::new(Mutex::new(HashMap::new())),
            now_playing_retry_at: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn clear_commands_cache(&self) {
        self.commands_cache.lock().await.clear();
        self.bot_presence_cache.lock().await.clear();
    }

    /// Resolves which known Twitch bots are currently present in `channel_login`.
    /// Fails open (`ChannelBotPresence::Unknown`) when the channel is offline or the lookup fails.
    pub async fn fetch_twitch_channel_active_bots(
        &self,
        channel_login: &str,
    ) -> ChannelBotPresence {
        let login = channel_login.trim_start_matches('#').to_ascii_lowercase();
        if login.is_empty() {
            return ChannelBotPresence::Unknown;
        }
        {
            let guard = self.bot_presence_cache.lock().await;
            if let Some((presence, exp)) = guard.get(&login)
                && *exp > Instant::now()
            {
                return presence.clone();
            }
        }

        let url = format!(
            "https://api.tackling.cc/twitch/Chatters?login={}&limit=1000",
            urlencoding::encode(&login)
        );
        let presence = match self
            .http
            .get(&url)
            .timeout(Duration::from_secs(6))
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => resp
                .json::<Value>()
                .await
                .map(|val| parse_twitch_chatters_presence(&val))
                .unwrap_or(ChannelBotPresence::Unknown),
            _ => ChannelBotPresence::Unknown,
        };

        let ttl = match presence {
            ChannelBotPresence::Known(_) => BOT_COMMANDS_CACHE_TTL,
            ChannelBotPresence::Unknown => Duration::from_secs(60),
        };
        let mut guard = self.bot_presence_cache.lock().await;
        if guard.len() >= 256
            && let Some(first_key) = guard.keys().next().cloned()
        {
            guard.remove(&first_key);
        }
        guard.insert(login, (presence.clone(), Instant::now() + ttl));
        presence
    }

    /// Fetches and caches (5m TTL) commands from any of the 6 public bot APIs.
    pub async fn fetch_bot_commands(
        &self,
        provider: BotProvider,
        platform: Platform,
        channel_login: &str,
        platform_channel_id: Option<&str>,
        sender_user_id: Option<&str>,
    ) -> Vec<BotCommandEntry> {
        let login = channel_login.trim_start_matches('#').to_ascii_lowercase();
        let cache_key = format!(
            "{provider:?}:{}:{login}:{}:{}",
            platform.as_str(),
            platform_channel_id.unwrap_or(""),
            sender_user_id.unwrap_or("")
        );
        {
            let guard = self.commands_cache.lock().await;
            if let Some((items, exp)) = guard.get(&cache_key)
                && *exp > Instant::now()
            {
                return items.clone();
            }
        }

        let fetched = match provider {
            BotProvider::Twir => {
                self.fetch_twir_commands(platform, platform_channel_id)
                    .await
            }
            BotProvider::Jeetbot => self.fetch_jeetbot_commands(&login, sender_user_id).await,
            BotProvider::Fossabot => {
                self.fetch_fossabot_commands(&login, platform_channel_id)
                    .await
            }
            BotProvider::Nightbot => self.fetch_nightbot_commands(&login).await,
            BotProvider::Streamlabs => self.fetch_streamlabs_commands(&login).await,
            BotProvider::StreamElements => self.fetch_streamelements_commands(&login).await,
            BotProvider::Potat => self.fetch_potat_commands(&login).await,
            BotProvider::Supibot => self.fetch_supibot_commands(&login).await,
        };

        let mut guard = self.commands_cache.lock().await;
        if guard.len() >= 256
            && let Some(first_key) = guard.keys().next().cloned()
        {
            guard.remove(&first_key);
        }
        guard.insert(
            cache_key,
            (fetched.clone(), Instant::now() + BOT_COMMANDS_CACHE_TTL),
        );
        fetched
    }

    async fn resolve_twir_channel_id(
        &self,
        platform: Platform,
        platform_channel_id: &str,
    ) -> Option<String> {
        let plat = match platform {
            Platform::VkPlay => "vk_video_live",
            other => other.as_str(),
        };
        let cache_key = format!("{plat}:{platform_channel_id}");
        {
            let guard = self.twir_channel_cache.lock().await;
            if let Some((cached, exp)) = guard.get(&cache_key)
                && *exp > Instant::now()
            {
                return cached.clone();
            }
        }
        let url = format!(
            "{}/v1/channels/by-platform/{plat}/{}",
            self.twir_api_base,
            urlencoding::encode(platform_channel_id)
        );
        let resp = match self.http.get(&url).send().await {
            Ok(r) => r,
            Err(_) => return None,
        };
        let status = resp.status();
        let resolved = if status.is_success() {
            resp.json::<Value>().await.ok().and_then(|val| {
                val.get("channel_id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
        } else {
            None
        };
        // Cache both hits and 404 misses for 5m; retry transient errors after 30s.
        let ttl = if status.is_success() || status.as_u16() == 404 {
            TWIR_CHANNEL_ID_TTL
        } else {
            Duration::from_secs(30)
        };
        let mut guard = self.twir_channel_cache.lock().await;
        if guard.len() >= TWIR_CACHE_CAPACITY
            && let Some(first_key) = guard.keys().next().cloned()
        {
            guard.remove(&first_key);
        }
        guard.insert(cache_key, (resolved.clone(), Instant::now() + ttl));
        resolved
    }

    async fn fetch_twir_commands(
        &self,
        platform: Platform,
        platform_channel_id: Option<&str>,
    ) -> Vec<BotCommandEntry> {
        let Some(pid) = platform_channel_id.filter(|s| !s.is_empty()) else {
            return Vec::new();
        };
        let Some(twir_id) = self.resolve_twir_channel_id(platform, pid).await else {
            return Vec::new();
        };
        let url = format!("{}/v2/channels/{twir_id}/commands", self.twir_api_base);
        let Ok(resp) = self.http.get(&url).send().await else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(val) = resp.json::<Value>().await else {
            return Vec::new();
        };
        val.as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        let name = item.get("name")?.as_str()?.trim();
                        if name.is_empty() {
                            return None;
                        }
                        Some(BotCommandEntry {
                            provider: BotProvider::Twir,
                            prefix: "!".to_string(),
                            name: name.to_string(),
                            alias_for: None,
                            description: item
                                .get("description")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    async fn fetch_jeetbot_commands(
        &self,
        channel_login: &str,
        user_id: Option<&str>,
    ) -> Vec<BotCommandEntry> {
        let mut url = format!(
            "https://api.jeetbot.app/api/v2/public/extension_helper/?channel_name={}",
            urlencoding::encode(channel_login)
        );
        if let Some(uid) = user_id.filter(|s| !s.is_empty()) {
            url.push_str("&user_id=");
            url.push_str(&urlencoding::encode(uid));
        }
        let Ok(resp) = self.http.get(&url).send().await else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(val) = resp.json::<Value>().await else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(commands) = val.get("commands").and_then(Value::as_array) {
            for cmd in commands {
                let desc = cmd
                    .get("description")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if let Some(aliases) = cmd.get("aliases").and_then(Value::as_array) {
                    let primary = aliases
                        .first()
                        .and_then(Value::as_str)
                        .and_then(|s| s.strip_prefix('!'))
                        .map(str::to_string);
                    for (idx, a) in aliases.iter().enumerate() {
                        if let Some(name) = a.as_str().and_then(|s| s.strip_prefix('!'))
                            && !name.is_empty()
                        {
                            out.push(BotCommandEntry {
                                provider: BotProvider::Jeetbot,
                                prefix: "!".to_string(),
                                name: name.to_string(),
                                alias_for: if idx == 0 { None } else { primary.clone() },
                                description: desc.clone(),
                            });
                        }
                    }
                }
            }
        }
        out
    }

    async fn fetch_fossabot_commands(
        &self,
        channel_login: &str,
        twitch_channel_id: Option<&str>,
    ) -> Vec<BotCommandEntry> {
        let lookup_url = if let Some(tid) = twitch_channel_id.filter(|s| !s.is_empty()) {
            format!(
                "https://fossabot.com/api/v2/cached/channels/by-provider-id/twitch/{}",
                urlencoding::encode(tid)
            )
        } else {
            format!(
                "https://fossabot.com/api/v2/cached/channels/by-slug/{}",
                urlencoding::encode(channel_login)
            )
        };
        let Ok(ch_resp) = self.http.get(&lookup_url).send().await else {
            return Vec::new();
        };
        if !ch_resp.status().is_success() {
            return Vec::new();
        }
        let Ok(ch_val) = ch_resp.json::<Value>().await else {
            return Vec::new();
        };
        let Some(fossa_id) = ch_val
            .get("channel")
            .and_then(|c| c.get("id"))
            .and_then(Value::as_str)
        else {
            return Vec::new();
        };
        let cmds_url = format!("https://fossabot.com/api/v2/cached/channels/{fossa_id}/commands");
        let Ok(resp) = self.http.get(&cmds_url).send().await else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(val) = resp.json::<Value>().await else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Some(cmds) = val.get("commands").and_then(Value::as_array) {
            for c in cmds {
                let role_empty = c
                    .get("role_ids")
                    .and_then(Value::as_array)
                    .is_some_and(Vec::is_empty);
                let enabled = c
                    .get("enabled_online")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || c.get("enabled_offline")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                if !role_empty || !enabled {
                    continue;
                }
                if let Some(name) = c
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    out.push(BotCommandEntry {
                        provider: BotProvider::Fossabot,
                        prefix: "!".to_string(),
                        name: name.to_string(),
                        alias_for: None,
                        description: None,
                    });
                    if let Some(aliases) = c.get("aliases").and_then(Value::as_array) {
                        for a in aliases.iter().filter_map(Value::as_str) {
                            if !a.is_empty() {
                                out.push(BotCommandEntry {
                                    provider: BotProvider::Fossabot,
                                    prefix: "!".to_string(),
                                    name: a.to_string(),
                                    alias_for: Some(name.to_string()),
                                    description: None,
                                });
                            }
                        }
                    }
                }
            }
        }
        out
    }

    async fn fetch_nightbot_commands(&self, channel_login: &str) -> Vec<BotCommandEntry> {
        let ch_url = format!(
            "https://api.nightbot.tv/1/channels/twitch/{}",
            urlencoding::encode(channel_login)
        );
        let Ok(ch_resp) = self.http.get(&ch_url).send().await else {
            return Vec::new();
        };
        if !ch_resp.status().is_success() {
            return Vec::new();
        }
        let Ok(ch_val) = ch_resp.json::<Value>().await else {
            return Vec::new();
        };
        let Some(nb_id) = ch_val
            .get("channel")
            .and_then(|c| c.get("_id"))
            .and_then(Value::as_str)
        else {
            return Vec::new();
        };
        let Ok(resp) = self
            .http
            .get("https://api.nightbot.tv/1/commands")
            .header("Nightbot-Channel", nb_id)
            .send()
            .await
        else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(val) = resp.json::<Value>().await else {
            return Vec::new();
        };
        val.get("commands")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| {
                        if c.get("userLevel").and_then(Value::as_str) != Some("everyone") {
                            return None;
                        }
                        let name = c.get("name")?.as_str()?.strip_prefix('!')?;
                        if name.is_empty() {
                            return None;
                        }
                        Some(BotCommandEntry {
                            provider: BotProvider::Nightbot,
                            prefix: "!".to_string(),
                            name: name.to_string(),
                            alias_for: None,
                            description: None,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    async fn fetch_streamlabs_commands(&self, channel_login: &str) -> Vec<BotCommandEntry> {
        let user_url = format!(
            "https://streamlabs.com/api/v6/user/{}",
            urlencoding::encode(channel_login)
        );
        let Ok(user_resp) = self
            .http
            .get(&user_url)
            .timeout(Duration::from_secs(8))
            .send()
            .await
        else {
            return Vec::new();
        };
        if !user_resp.status().is_success() {
            return Vec::new();
        }
        let Ok(user_val) = user_resp.json::<Value>().await else {
            return Vec::new();
        };
        let Some(token) = parse_streamlabs_user_token(&user_val, channel_login) else {
            return Vec::new();
        };

        let status_url = format!(
            "https://streamlabs.com/api/v6/{}/cloudbot/status",
            urlencoding::encode(&token)
        );
        let Ok(status_resp) = self
            .http
            .get(&status_url)
            .timeout(Duration::from_secs(8))
            .send()
            .await
        else {
            return Vec::new();
        };
        if !status_resp.status().is_success() {
            return Vec::new();
        }
        let Ok(status_val) = status_resp.json::<Value>().await else {
            return Vec::new();
        };
        if !is_streamlabs_cloudbot_enabled(&status_val) {
            return Vec::new();
        }

        let cmds_url = format!(
            "https://streamlabs.com/api/v6/{}/cloudbot/commands",
            urlencoding::encode(&token)
        );
        let Ok(resp) = self
            .http
            .get(&cmds_url)
            .timeout(Duration::from_secs(8))
            .send()
            .await
        else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(val) = resp.json::<Value>().await else {
            return Vec::new();
        };
        parse_streamlabs_commands(&val)
    }

    async fn fetch_streamelements_commands(&self, channel_login: &str) -> Vec<BotCommandEntry> {
        let ch_url = format!(
            "https://api.streamelements.com/kappa/v2/channels/{}",
            urlencoding::encode(channel_login)
        );
        let Ok(ch_resp) = self
            .http
            .get(&ch_url)
            .timeout(Duration::from_secs(8))
            .send()
            .await
        else {
            return Vec::new();
        };
        if !ch_resp.status().is_success() {
            return Vec::new();
        }
        let Ok(ch_val) = ch_resp.json::<Value>().await else {
            return Vec::new();
        };
        let Some(channel_id) = parse_streamelements_channel_id(&ch_val, channel_login) else {
            return Vec::new();
        };

        let cmds_url =
            format!("https://api.streamelements.com/kappa/v2/bot/commands/{channel_id}/public");
        let Ok(resp) = self
            .http
            .get(&cmds_url)
            .timeout(Duration::from_secs(8))
            .send()
            .await
        else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(val) = resp.json::<Value>().await else {
            return Vec::new();
        };
        parse_streamelements_commands(&val)
    }

    async fn fetch_potat_commands(&self, channel_login: &str) -> Vec<BotCommandEntry> {
        let user_url = format!(
            "https://api.potat.app/users/{}",
            urlencoding::encode(channel_login)
        );
        let Ok(resp) = self.http.get(&user_url).send().await else {
            return Vec::new();
        };
        if !resp.status().is_success() {
            return Vec::new();
        }
        let Ok(val) = resp.json::<Value>().await else {
            return Vec::new();
        };
        let channel = val
            .get("data")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(|d| d.get("channel"));
        if channel.and_then(|c| c.get("state")).and_then(Value::as_str) != Some("JOINED") {
            return Vec::new();
        }
        let prefix = channel
            .and_then(|c| c.get("settings"))
            .and_then(|s| s.get("prefix"))
            .and_then(|p| {
                p.as_str()
                    .or_else(|| p.as_array().and_then(|a| a.first()).and_then(Value::as_str))
            })
            .unwrap_or("#")
            .to_string();

        let Ok(help_resp) = self.http.get("https://api.potat.app/help").send().await else {
            return Vec::new();
        };
        let Ok(help_val) = help_resp.json::<Value>().await else {
            return Vec::new();
        };
        help_val
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| {
                        if c.get("isDisabled").and_then(Value::as_bool) == Some(true) {
                            return None;
                        }
                        let name = c.get("name")?.as_str()?.trim();
                        if name.is_empty() {
                            return None;
                        }
                        Some(BotCommandEntry {
                            provider: BotProvider::Potat,
                            prefix: prefix.clone(),
                            name: name.to_string(),
                            alias_for: None,
                            description: c.get("usage").and_then(Value::as_str).map(str::to_string),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    async fn fetch_supibot_commands(&self, channel_login: &str) -> Vec<BotCommandEntry> {
        let Ok(ch_resp) = self
            .http
            .get("https://supinic.com/api/bot/channel/list?platformName=twitch")
            .send()
            .await
        else {
            return Vec::new();
        };
        let Ok(ch_val) = ch_resp.json::<Value>().await else {
            return Vec::new();
        };
        let active_in_channel = ch_val
            .get("data")
            .and_then(Value::as_array)
            .is_some_and(|arr| {
                arr.iter().any(|row| {
                    let name_matches = row
                        .get("name")
                        .and_then(Value::as_str)
                        .is_some_and(|n| n.eq_ignore_ascii_case(channel_login));
                    let mode = row
                        .get("mode")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    name_matches && mode != "read" && mode != "last seen"
                })
            });
        if !active_in_channel {
            return Vec::new();
        }
        let Ok(cmd_resp) = self
            .http
            .get("https://supinic.com/api/bot/command/list/")
            .send()
            .await
        else {
            return Vec::new();
        };
        let Ok(cmd_val) = cmd_resp.json::<Value>().await else {
            return Vec::new();
        };
        cmd_val
            .get("data")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| {
                        let name = c.get("name")?.as_str()?.trim();
                        if name.is_empty() {
                            return None;
                        }
                        Some(BotCommandEntry {
                            provider: BotProvider::Supibot,
                            prefix: "$".to_string(),
                            name: name.to_string(),
                            alias_for: None,
                            description: c
                                .get("description")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Polls Twir's `/v1/channels/{twirChannelId}/now-playing` endpoint (cached 15s, with 5m
    /// channel lookup cache and HTTP 429 rate-limit backoff matching GPUIX `twir-now-playing.ts`).
    pub async fn fetch_twir_now_playing(
        &self,
        platform: Platform,
        platform_channel_id: &str,
    ) -> Option<TwirNowPlayingTrack> {
        if platform_channel_id.trim().is_empty() {
            return None;
        }
        let twir_id = self
            .resolve_twir_channel_id(platform, platform_channel_id)
            .await?;
        self.fetch_twir_now_playing_by_twir_id(&twir_id).await
    }

    /// Resolves the first matching Twir channel from prioritized `(platform, platform_channel_id)`
    /// targets (e.g. Home pane: Twitch first, then Kick/YouTube) and fetches its now-playing track.
    pub async fn fetch_twir_now_playing_targets(
        &self,
        targets: &[(Platform, String)],
    ) -> Option<TwirNowPlayingTrack> {
        for (platform, pid) in targets {
            if pid.trim().is_empty() || *platform == Platform::VkPlay {
                continue;
            }
            if let Some(twir_id) = self.resolve_twir_channel_id(*platform, pid).await {
                return self.fetch_twir_now_playing_by_twir_id(&twir_id).await;
            }
        }
        None
    }

    async fn fetch_twir_now_playing_by_twir_id(
        &self,
        twir_id: &str,
    ) -> Option<TwirNowPlayingTrack> {
        {
            let guard = self.now_playing_cache.lock().await;
            if let Some((track, exp)) = guard.get(twir_id)
                && *exp > Instant::now()
            {
                return track.clone();
            }
        }
        {
            let retry_guard = self.now_playing_retry_at.lock().await;
            if retry_guard.is_some_and(|until| until > Instant::now()) {
                return None;
            }
        }

        let url = format!("{}/v1/channels/{twir_id}/now-playing", self.twir_api_base);
        let resp = match self.http.get(&url).send().await {
            Ok(r) => r,
            Err(_) => return None,
        };
        if resp.status().as_u16() == 429 {
            let retry_secs = resp
                .headers()
                .get("Retry-After")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
                .unwrap_or(0);
            let wait = Duration::from_secs(retry_secs).max(TWIR_RATE_LIMIT_RETRY);
            *self.now_playing_retry_at.lock().await = Some(Instant::now() + wait);
            return None;
        }
        let parsed = if resp.status().is_success() {
            resp.json::<Value>()
                .await
                .ok()
                .and_then(|val| parse_twir_now_playing_response(&val))
        } else {
            None
        };

        let mut guard = self.now_playing_cache.lock().await;
        if guard.len() >= TWIR_CACHE_CAPACITY
            && let Some(first_key) = guard.keys().next().cloned()
        {
            guard.remove(&first_key);
        }
        guard.insert(
            twir_id.to_string(),
            (parsed.clone(), Instant::now() + TWIR_NOW_PLAYING_TTL),
        );
        parsed
    }
}
