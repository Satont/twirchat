//! Android: the fonts in `/system/fonts`. It has no fontconfig.

use super::{Candidates, Choices, Han, noto_cjk};
use crate::text::font::has_char;
use crate::text::font_path::FontFile;

/// Returns the fonts of Android.
pub(super) fn defaults(han: Han) -> Candidates {
    let (mut mono, mut ui_paths): (Vec<FontFile>, Vec<FontFile>) = (Vec::new(), Vec::new());
    let paths =
        |list: &[&str]| -> Vec<FontFile> { list.iter().copied().map(FontFile::first).collect() };
    // Android has no fontconfig.
    mono.extend(paths(&[
        "/system/fonts/DroidSansMono.ttf",
        "/system/fonts/CutiveMono.ttf",
    ]));
    ui_paths.extend(paths(&[
        "/system/fonts/Roboto-Regular.ttf",
        "/system/fonts/RobotoStatic-Regular.ttf",
        "/system/fonts/DroidSans.ttf",
    ]));

    Candidates {
        mono,
        ui: ui_paths,
        math: Vec::new(),
        mono_rest: Vec::new(),
        ui_rest: Vec::new(),
        fallbacks: vec![
            std::iter::once(noto_cjk("/system/fonts/NotoSansCJK-Regular.ttc", han))
                .chain(paths(&[
                    "/system/fonts/NotoSansSC-Regular.otf",
                    "/system/fonts/DroidSansFallback.ttf",
                ]))
                .collect(),
            paths(&[
                "/system/fonts/NotoNaskhArabicUI-Regular.ttf",
                "/system/fonts/NotoNaskhArabic-Regular.ttf",
                "/system/fonts/NotoSansArabic-Regular.ttf",
            ]),
            paths(&["/system/fonts/NotoSansHebrew-Regular.ttf"]),
            paths(&["/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf"]),
            paths(&["/system/fonts/NotoColorEmoji.ttf"]),
        ]
        .into_iter()
        .map(Choices::files)
        .collect(),
        emoji: 4,
    }
}

/// Where Android lists the fonts it falls back to, newest format first.
const FALLBACK_LISTS: [&str; 2] = ["/system/etc/font_fallback.xml", "/system/etc/fonts.xml"];

/// Returns the first font of the system's fallback order that has `c`, as Android itself picks
/// one. It has no query for this, so the list it reads is read here.
pub(super) fn font_for_char(c: char) -> Option<FontFile> {
    static LISTED: std::sync::OnceLock<Vec<FontFile>> = std::sync::OnceLock::new();
    let listed = LISTED.get_or_init(|| {
        let list = FALLBACK_LISTS.iter().find_map(|path| std::fs::read_to_string(path).ok());
        list.map_or_else(Vec::new, |list| fallback_fonts(&list, "/system/fonts"))
    });
    listed.iter().find(|file| has_char(file, c)).cloned()
}

/// Returns the regular upright font of each family in a fallback list, in its order, as files
/// in `directory`.
///
/// The list is XML: `<family>` elements holding `<font weight style index postScriptName>`
/// elements whose text is a file name. Fonts that stand in for another family (`fallbackFor`)
/// are skipped, as are other weights and italics.
fn fallback_fonts(list: &str, directory: &str) -> Vec<FontFile> {
    let mut files: Vec<FontFile> = Vec::new();
    for element in list.split("<font ").skip(1) {
        let Some((attributes, rest)) = element.split_once('>') else {
            continue;
        };
        let attribute = |name: &str| {
            let (_, after) = attributes.split_once(&format!("{name}=\""))?;
            after.split_once('"').map(|(value, _)| value)
        };
        let regular = attribute("weight").is_none_or(|weight| weight == "400")
            && attribute("style").is_none_or(|style| style == "normal")
            && attribute("fallbackFor").is_none();
        // The file name ends at the next element: an axis of a variable font, or the end tag.
        let name = rest.split('<').next().unwrap_or_default().trim();
        if !regular || name.is_empty() || name.contains(['/', '\\']) {
            continue;
        }
        let file = FontFile {
            path: std::path::Path::new(directory).join(name),
            postscript: attribute("postScriptName").map(str::to_owned),
            index: attribute("index").and_then(|index| index.parse().ok()),
        };
        if !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

#[cfg(test)]
mod tests;
