//! Apple platforms: the fonts macOS and iOS ship, and CoreText's pick for other characters.

use super::{Candidates, Choices, Generics, Han};
use crate::text::font_path::FontFile;

/// Returns the fonts of iOS. Their paths vary between releases, so CoreText is asked by name.
#[cfg(target_os = "ios")]
pub(super) fn defaults(han: Han) -> Candidates {
    let (mut mono, mut ui_paths): (Vec<FontFile>, Vec<FontFile>) = (Vec::new(), Vec::new());
    let named = |names: &[&str]| -> Vec<FontFile> {
        names
            .iter()
            .filter_map(|name| crate::text::font_path::exact_font(name))
            .collect()
    };
    mono.extend(named(&["Menlo", "Courier"]));
    ui_paths.extend(named(&["Helvetica Neue", "Helvetica"]));
    let fallbacks = vec![
        named(&["PingFang SC", "Heiti SC"]),
        named(&["SF Arabic", "Geeza Pro"]),
        named(&["SF Hebrew", "Arial Hebrew"]),
        named(&["Apple Color Emoji"]),
    ];
    let mut found = Candidates {
        mono,
        ui: ui_paths,
        math: named(&["STIX Two Math"]),
        mono_rest: Vec::new(),
        ui_rest: Vec::new(),
        fallbacks: fallbacks.into_iter().map(Choices::files).collect(),
        emoji: 3,
    };
    found.prefer(named(match han {
        Han::Simplified => &[],
        Han::Traditional => &["PingFang TC"],
        Han::HongKong => &["PingFang HK"],
        Han::Japanese => &["HiraginoSans-W4", "Hiragino Sans"],
        Han::Korean => &["Apple SD Gothic Neo"],
    }));
    found
}

/// File holding `PingFang` (macOS 15 and later).
#[cfg(not(target_os = "ios"))]
const PINGFANG: &str =
    "/System/Library/PrivateFrameworks/FontServices.framework/Resources/Reserved/PingFangUI.ttc";

/// Hiragino Sans in the weight macOS sets Japanese interface text in. Spelled as on disk,
/// decomposed, so that the other weights beside it are found.
#[cfg(not(target_os = "ios"))]
const HIRAGINO: &str = "/System/Library/Fonts/\u{30d2}\u{30e9}\u{30ad}\u{3099}\u{30ce}\u{89d2}\u{30b3}\u{3099}\u{30b7}\u{30c3}\u{30af} W4.ttc";

/// Returns the fonts of macOS, by path.
#[cfg(not(target_os = "ios"))]
pub(super) fn defaults(han: Han) -> Candidates {
    let (mut mono, mut ui_paths): (Vec<FontFile>, Vec<FontFile>) = (Vec::new(), Vec::new());
    let paths =
        |list: &[&str]| -> Vec<FontFile> { list.iter().copied().map(FontFile::first).collect() };
    mono.extend(paths(&[
        "/System/Library/Fonts/SFNSMono.ttf",
        "/System/Library/Fonts/Menlo.ttc",
        "/System/Library/Fonts/Monaco.ttf",
    ]));
    ui_paths.extend(paths(&[
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ]));

    let face = |path: &str, postscript: &str| FontFile {
        path: path.into(),
        postscript: Some(postscript.to_owned()),
        index: None,
    };

    let mut found = Candidates {
        mono,
        ui: ui_paths,
        math: paths(&["/System/Library/Fonts/Supplemental/STIXTwoMath.otf"]),
        mono_rest: Vec::new(),
        ui_rest: Vec::new(),
        fallbacks: vec![
            // Since macOS 15 PingFang glyphs are only in `hvgl`; older systems lack the
            // file and use the next fonts.
            std::iter::once(face(PINGFANG, "PingFangSC-Regular"))
                .chain(paths(&[
                    "/System/Library/Fonts/Hiragino Sans GB.ttc",
                    "/System/Library/Fonts/STHeiti Medium.ttc",
                    "/System/Library/Fonts/STHeiti Light.ttc",
                ]))
                .collect(),
            paths(&[
                "/System/Library/Fonts/SFArabic.ttf",
                "/System/Library/Fonts/GeezaPro.ttc",
            ]),
            paths(&[
                "/System/Library/Fonts/SFHebrew.ttf",
                "/System/Library/Fonts/ArialHB.ttc",
            ]),
            paths(&["/System/Library/Fonts/Menlo.ttc"]),
            paths(&["/System/Library/Fonts/Apple Symbols.ttf"]),
            paths(&["/System/Library/Fonts/Apple Color Emoji.ttc"]),
            // Kana, which PingFang lacks: before the Korean font, which has some too.
            paths(&[HIRAGINO]),
            paths(&["/System/Library/Fonts/AppleSDGothicNeo.ttc"]),
        ]
        .into_iter()
        .map(Choices::files)
        .collect(),
        emoji: 5,
    };
    // PingFang SC, above, draws simplified forms and what these lack.
    found.prefer(match han {
        Han::Simplified => Vec::new(),
        Han::Traditional => vec![face(PINGFANG, "PingFangTC-Regular")],
        Han::HongKong => vec![face(PINGFANG, "PingFangHK-Regular")],
        Han::Japanese => paths(&[HIRAGINO]),
        Han::Korean => vec![face(
            "/System/Library/Fonts/AppleSDGothicNeo.ttc",
            "AppleSDGothicNeo-Regular",
        )],
    });
    found
}

/// The fonts of each generic family, by priority. CoreText does not return the interface font
/// by name; `exact_font` maps `SF Pro` to its file.
pub(super) const GENERIC: Generics = Generics {
    serif: &["Times", "Songti SC"],
    sans_serif: &[
        "Helvetica",
        "PingFang SC",
        "STHeitiSC-Light",
        "HiraginoSansGB-W3",
    ],
    monospace: &["Courier", "Menlo"],
    cursive: &["Apple Chancery"],
    fantasy: &["Papyrus"],
    system_ui: &["SF Pro", "Helvetica Neue", "PingFang SC"],
};

/// Returns the font CoreText substitutes for `c`, among every installed font.
pub(super) fn font_for_char(c: char) -> Option<FontFile> {
    #[cfg(target_vendor = "apple")]
    return crate::text::font_path::apple_font_for_char(c);
    #[cfg(not(target_vendor = "apple"))]
    {
        let _ = c;
        None
    }
}
