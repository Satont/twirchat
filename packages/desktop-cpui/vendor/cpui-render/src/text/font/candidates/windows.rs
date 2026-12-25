//! Windows: the fonts it ships, by file name in its font directory.

use super::{Candidates, Choices, Generics, Han};
use crate::text::font_path::{FontFile, windows_fonts};

/// Returns the fonts of Windows.
pub(super) fn defaults(han: Han) -> Candidates {
    let (mut mono, mut ui_paths): (Vec<FontFile>, Vec<FontFile>) = (Vec::new(), Vec::new());
    let fonts = windows_fonts();
    let system = |list: &[&str]| -> Vec<FontFile> {
        list.iter().map(|name| FontFile::first(fonts.join(name))).collect()
    };
    mono.extend(system(&["CascadiaMono.ttf", "consola.ttf"]));
    ui_paths.extend(system(&["segoeui.ttf"]));

    let mut found = Candidates {
        mono,
        ui: ui_paths,
        math: vec![FontFile {
            path: fonts.join("cambria.ttc"),
            postscript: Some("CambriaMath".to_owned()),
            index: None,
        }],
        mono_rest: Vec::new(),
        ui_rest: Vec::new(),
        fallbacks: vec![
            system(&["msyh.ttc", "simsun.ttc"]),
            // Arabic and Hebrew still use Segoe UI when the interface font is replaced.
            system(&["segoeui.ttf", "arial.ttf"]),
            system(&["seguisym.ttf"]),
            system(&["seguiemj.ttf"]),
        ]
        .into_iter()
        .map(Choices::files)
        .collect(),
        emoji: 3,
    };
    // Microsoft YaHei, above, draws simplified forms and what these lack.
    found.prefer(system(match han {
        Han::Simplified => &[],
        Han::Traditional | Han::HongKong => &["msjh.ttc", "mingliu.ttc"],
        // The medium weight: the regular one of Yu Gothic is too thin at interface sizes.
        Han::Japanese => &["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"],
        Han::Korean => &["malgun.ttf"],
    }));
    found
}

/// The fonts of each generic family, by priority.
pub(super) const GENERIC: Generics = Generics {
    serif: &["Times New Roman", "SimSun"],
    sans_serif: &["Arial", "Microsoft YaHei"],
    monospace: &["Courier New", "Consolas"],
    cursive: &["Comic Sans MS"],
    fantasy: &["Impact"],
    system_ui: &["Segoe UI", "Microsoft YaHei"],
};

/// Returns the font Windows ships for the script of `c`, among the scripts its interface font
/// and the fallback fonts lack; `None` for other characters or a missing file.
pub(super) fn font_for_char(c: char) -> Option<FontFile> {
    // By Unicode block; the first file present is taken.
    let files: &[&str] = match c as u32 {
        // Syriac.
        0x0700..0x0750 => &["estre.ttf"],
        // Thaana.
        0x0780..0x07C0 => &["mvboli.ttf"],
        // Devanagari to Sinhala, and their extensions.
        0x0900..0x0E00 | 0x1CD0..0x1D00 | 0xA830..0xA840 | 0xA8E0..0xA900 => {
            &["Nirmala.ttc", "Nirmala.ttf"]
        }
        // Thai and Lao.
        0x0E00..0x0F00 => &["leelawui.ttf", "tahoma.ttf"],
        // Tibetan.
        0x0F00..0x1000 => &["himalaya.ttf"],
        // Myanmar.
        0x1000..0x10A0 | 0xA9E0..0xAA00 | 0xAA60..0xAA80 => &["mmrtext.ttf"],
        // Hangul: jamo, compatibility jamo, parenthesized and circled, the jamo extensions and
        // syllables. Microsoft YaHei has the half-width forms.
        0x1100..0x1200
        | 0x3130..0x3190
        | 0x3200..0x3220
        | 0x3260..0x3280
        | 0xA960..0xA980
        | 0xAC00..0xD800 => &["malgun.ttf"],
        // Ethiopic.
        0x1200..0x13A0 | 0x2D80..0x2DE0 | 0xAB00..0xAB30 => &["ebrima.ttf"],
        // Cherokee and Canadian syllabics.
        0x13A0..0x1680 | 0xAB70..0xABC0 => &["gadugi.ttf"],
        // Khmer.
        0x1780..0x1800 | 0x19E0..0x1A00 => &["leelawui.ttf"],
        // Mongolian.
        0x1800..0x18B0 => &["monbaiti.ttf"],
        _ => return None,
    };
    let fonts = windows_fonts();
    files
        .iter()
        .map(|name| fonts.join(name))
        .find(|path| path.is_file())
        .map(FontFile::first)
}
