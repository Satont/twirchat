//! What each platform knows about fonts: the candidates per slot (configured fonts first, then
//! the platform's defaults and fallbacks), the fonts of generic families, a font for a character
//! nothing listed has, and the language that picks CJK glyph forms. One module per platform.

use super::Choices;
use crate::GenericFamily;
use crate::text::font_path::FontFile;

mod android;
mod apple;
mod unix;
mod web;
mod windows;

pub(super) struct Candidates {
    pub(super) mono: Vec<FontFile>,
    pub(super) ui: Vec<FontFile>,
    pub(super) math: Vec<FontFile>,
    /// Without configured monospaced fonts, the rest of the system's chain for the family
    /// (fontconfig on Linux, see [`fontconfig::chain`]), tried when the primary lacks a
    /// character; empty otherwise.
    pub(super) mono_rest: Vec<FontFile>,
    /// The same for the interface font.
    pub(super) ui_rest: Vec<FontFile>,
    /// One entry per fallback slot.
    pub(super) fallbacks: Vec<Choices>,
    /// Index of the color emoji font in `fallbacks`.
    pub(super) emoji: usize,
}

impl Candidates {
    /// Returns candidates per slot, with configured fonts before platform defaults. `language`
    /// picks the glyph forms of Han characters; `None` follows the user's languages.
    pub(super) fn for_platform(
        mono: &[FontFile],
        ui: &[FontFile],
        language: Option<&str>,
    ) -> Candidates {
        // Linux asks fontconfig by language instead.
        let han = || Han::preferred(language, user_languages());
        let mut found = match Platform::CURRENT {
            Platform::Web => web::defaults(),
            Platform::Apple => apple::defaults(han()),
            Platform::Windows => windows::defaults(han()),
            Platform::Android => android::defaults(han()),
            Platform::Unix => unix::defaults((!mono.is_empty(), !ui.is_empty()), language),
        };
        found.mono.splice(0..0, mono.iter().cloned());
        found.ui.splice(0..0, ui.iter().cloned());
        found
    }

    /// Puts the first of `files` there is ahead of every fallback: the font with a language's
    /// own glyph forms, before the ones that cover what it lacks.
    fn prefer(&mut self, files: Vec<FontFile>) {
        if !files.is_empty() {
            self.fallbacks.insert(0, Choices::files(files));
            self.emoji += 1;
        }
    }
}

/// Whose glyph forms Han characters take: many are written a little differently where different
/// languages are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Han {
    Simplified,
    Traditional,
    HongKong,
    Japanese,
    Korean,
}

impl Han {
    /// The forms read in the language `tag`, such as `zh-Hant-HK` or `ja_JP.UTF-8`; `None` for
    /// a language written without Han characters.
    fn of(tag: &str) -> Option<Han> {
        let tag = tag.split(['.', '@']).next()?.to_ascii_lowercase().replace('_', "-");
        let mut subtags = tag.split('-');
        let language = subtags.next()?;
        let has = |wanted: &str| subtags.clone().any(|subtag| subtag == wanted);
        match language {
            "ja" => Some(Han::Japanese),
            "ko" => Some(Han::Korean),
            // The script tells more than the region.
            "zh" | "yue" if has("hans") => Some(Han::Simplified),
            "zh" | "yue" if has("hk") || has("mo") => Some(Han::HongKong),
            "zh" if has("hant") || has("tw") => Some(Han::Traditional),
            "yue" => Some(Han::Traditional),
            "zh" => Some(Han::Simplified),
            _ => None,
        }
    }

    /// The forms of the app's language, else of the first of the user's that is written with Han
    /// characters; simplified where neither is.
    fn preferred(app: Option<&str>, user: impl IntoIterator<Item = String>) -> Han {
        app.and_then(Han::of)
            .or_else(|| user.into_iter().find_map(|tag| Han::of(&tag)))
            .unwrap_or(Han::Simplified)
    }
}

/// The user's languages, best first.
#[cfg(any(windows, target_vendor = "apple", target_os = "android"))]
fn user_languages() -> impl Iterator<Item = String> {
    sys_locale::get_locales()
}

/// Not asked for where fontconfig knows them, or there are no system fonts.
#[cfg(not(any(windows, target_vendor = "apple", target_os = "android")))]
fn user_languages() -> impl Iterator<Item = String> {
    std::iter::empty()
}

/// The face of the Noto Sans CJK collection at `path` with `han`'s forms; unnamed, it would give
/// its first, the Japanese one.
fn noto_cjk(path: &str, han: Han) -> FontFile {
    let region = match han {
        Han::Simplified => "sc",
        Han::Traditional => "tc",
        Han::HongKong => "hk",
        Han::Japanese => "jp",
        Han::Korean => "kr",
    };
    FontFile {
        path: path.into(),
        postscript: Some(format!("NotoSansCJK{region}-Regular")),
        index: None,
    }
}

/// The platform whose fonts are used. Every platform's module compiles everywhere, so a mistake
/// in one shows on any machine.
#[derive(Clone, Copy)]
enum Platform {
    Web,
    Apple,
    Windows,
    Android,
    Unix,
}

impl Platform {
    const CURRENT: Platform = if cfg!(target_arch = "wasm32") {
        Platform::Web
    } else if cfg!(target_vendor = "apple") {
        Platform::Apple
    } else if cfg!(target_os = "windows") {
        Platform::Windows
    } else if cfg!(target_os = "android") {
        Platform::Android
    } else {
        Platform::Unix
    };
}

/// A platform's fonts for each generic family, by priority; later ones cover the characters
/// earlier ones lack.
struct Generics {
    serif: &'static [&'static str],
    sans_serif: &'static [&'static str],
    monospace: &'static [&'static str],
    cursive: &'static [&'static str],
    fantasy: &'static [&'static str],
    system_ui: &'static [&'static str],
}

/// Returns this platform's fonts for a generic family.
pub(crate) fn generic_fonts(family: GenericFamily) -> &'static [&'static str] {
    let fonts = match Platform::CURRENT {
        Platform::Apple => apple::GENERIC,
        Platform::Windows => windows::GENERIC,
        Platform::Web | Platform::Android | Platform::Unix => unix::GENERIC,
    };
    match family {
        GenericFamily::Serif => fonts.serif,
        GenericFamily::SansSerif => fonts.sans_serif,
        GenericFamily::Monospace => fonts.monospace,
        GenericFamily::Cursive => fonts.cursive,
        GenericFamily::Fantasy => fonts.fantasy,
        GenericFamily::SystemUi => fonts.system_ui,
    }
}

/// Asks the system for a font that shows `c`, for characters no listed or fallback font has.
///
/// CoreText on Apple platforms and fontconfig on Linux pick among every installed font. Android
/// has no such query, so the fallback list it reads is read. Windows has none without
/// DirectWrite, so its fonts for scripts are named by Unicode range.
/// The font may still lack `c`: callers check.
pub(crate) fn font_for_char(c: char) -> Option<FontFile> {
    match Platform::CURRENT {
        Platform::Apple => apple::font_for_char(c),
        Platform::Windows => windows::font_for_char(c),
        Platform::Android => android::font_for_char(c),
        Platform::Web | Platform::Unix => unix::font_for_char(c),
    }
}

/// Returns the fonts for characters a requested font lacks, when no [`Fonts`](super::Fonts) is
/// at hand: the platform's interface fonts, then every fallback, best first and without repeats.
pub(crate) fn fallback_files() -> Vec<FontFile> {
    let found = Candidates::for_platform(&[], &[], None);
    let mut files = found.ui;
    files.extend(found.ui_rest);
    files.extend(found.fallbacks.iter().flat_map(Choices::all));
    let mut unique: Vec<FontFile> = Vec::with_capacity(files.len());
    for file in files {
        if !unique.contains(&file) {
            unique.push(file);
        }
    }
    unique
}

/// Returns the language for choosing a CJK font: the app's, else from `LC_ALL`, `LC_CTYPE` or
/// `LANG`.
fn cjk_language(app: Option<&str>) -> String {
    if let Some(language) = app {
        return language.to_owned();
    }
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
        .unwrap_or_default();
    cjk_language_of(&locale)
}

/// Japanese, Korean and region-tagged Chinese keep their tag (`zh_TW.UTF-8` to `zh-tw`); others
/// get `zh-cn`.
fn cjk_language_of(locale: &str) -> String {
    let tag = locale
        .split(['.', '@'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .replace('_', "-");
    let language = tag.split('-').next().unwrap_or_default();
    if matches!(language, "ja" | "ko") || (language == "zh" && tag != "zh") {
        tag
    } else {
        "zh-cn".to_owned()
    }
}

#[cfg(test)]
mod tests;
