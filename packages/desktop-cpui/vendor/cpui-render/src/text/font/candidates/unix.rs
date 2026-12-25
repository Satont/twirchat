//! Linux and other Unix systems: fontconfig, which honors the user's configuration, and fixed
//! paths only without it. Android and browsers share the generic names.

use super::{Candidates, Choices, Generics, Han, cjk_language, noto_cjk};
use crate::text::font_path::FontFile;
use crate::text::fontconfig;

/// Returns the fonts fontconfig picks; `configured` says whether the app lists monospaced and
/// interface fonts, whose chains are then not asked for. `language` picks the glyph forms of
/// Han characters; `None` follows the system.
pub(super) fn defaults(configured: (bool, bool), language: Option<&str>) -> Candidates {
    let (mut mono, mut ui_paths): (Vec<FontFile>, Vec<FontFile>) = (Vec::new(), Vec::new());
    let paths =
        |list: &[&str]| -> Vec<FontFile> { list.iter().copied().map(FontFile::first).collect() };
    // Ask fontconfig, which honors user preferences, for both primaries and their chains
    // in parallel, since startup needs them; in the app's CJK language when set.
    let tagged = language.map_or_else(String::new, |lang| format!(":lang={lang}"));
    let pattern = |generic: &str| format!("{generic}{tagged}");
    let best = |generic: &str| fontconfig::best(&pattern(generic)).map(|found| found.file);
    let chain = |generic: &str, configured: bool| match configured {
        true => Vec::new(),
        false => fontconfig::chain(&pattern(generic)),
    };
    let (asked_mono, asked_ui, mono_chain, ui_chain) = std::thread::scope(|scope| {
        let ui = scope.spawn(|| best("sans-serif"));
        let mono_chain = scope.spawn(|| chain("monospace", configured.0));
        let ui_chain = scope.spawn(|| chain("sans-serif", configured.1));
        let asked_mono = best("monospace");
        (
            asked_mono,
            ui.join().ok().flatten(),
            mono_chain.join().unwrap_or_default(),
            ui_chain.join().unwrap_or_default(),
        )
    });
    // The primary is still the best match: equally ranked fonts may sort in any order.
    let rest = |chain: Vec<FontFile>, first: &Option<FontFile>| -> Vec<FontFile> {
        chain.into_iter().filter(|file| Some(file) != first.as_ref()).collect()
    };
    let (mono_rest, ui_rest) = (rest(mono_chain, &asked_mono), rest(ui_chain, &asked_ui));
    mono.extend(asked_mono);
    ui_paths.extend(asked_ui);
    // Fixed paths only without fontconfig: they would bring back fonts its configuration
    // excludes.
    let common = !fontconfig::available();
    let fixed = |list: &[&str]| if common { paths(list) } else { Vec::new() };
    mono.extend(fixed(&[
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
        "/usr/share/fonts/liberation/LiberationMono-Regular.ttf",
    ]));
    ui_paths.extend(fixed(&[
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    ]));
    let mut math: Vec<FontFile> = ["STIX Two Math", "Latin Modern Math"]
        .iter()
        .filter_map(|family| fontconfig::lookup(family, false, false))
        .map(|found| found.file)
        .collect();
    math.extend(fixed(&[
        "/usr/share/fonts/opentype/stix/STIXTwoMath-Regular.otf",
        "/usr/share/fonts/opentype/lmodern/latinmodern-math.otf",
        "/usr/share/fonts/texlive-lm-math/latinmodern-math.otf",
    ]));

    let language = cjk_language(language);
    let han = Han::of(&language).unwrap_or(Han::Simplified);
    let cjk: Vec<FontFile> = match common {
        true => [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        ]
        .map(|path| noto_cjk(path, han))
        .into_iter()
        .chain(paths(&["/usr/share/fonts/truetype/wqy/wqy-microhei.ttc"]))
        .collect(),
        false => Vec::new(),
    };

    Candidates {
        mono,
        ui: ui_paths,
        math,
        mono_rest,
        ui_rest,
        fallbacks: vec![
            Choices {
                query: Some(format!("sans-serif:lang={language}")),
                files: cjk,
                probe: Some('中'),
            },
            Choices {
                query: Some("sans-serif:lang=ar".to_owned()),
                files: fixed(&[
                    "/usr/share/fonts/truetype/noto/NotoSansArabic-Regular.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                    "/usr/share/fonts/TTF/DejaVuSans.ttf",
                ]),
                probe: Some('ب'),
            },
            Choices {
                query: Some("sans-serif:lang=he".to_owned()),
                files: fixed(&[
                    "/usr/share/fonts/truetype/noto/NotoSansHebrew-Regular.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                    "/usr/share/fonts/TTF/DejaVuSans.ttf",
                ]),
                probe: Some('א'),
            },
            Choices {
                query: Some("emoji".to_owned()),
                files: fixed(&["/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf"]),
                probe: Some('😀'),
            },
        ],
        emoji: 3,
    }
}

/// The fonts of each generic family, by priority. The generic name comes first: fontconfig
/// resolves it as the user configured.
pub(super) const GENERIC: Generics = Generics {
    serif: &["serif", "DejaVu Serif", "Noto Serif", "Noto Serif CJK SC"],
    sans_serif: &["sans-serif", "DejaVu Sans", "Noto Sans", "Noto Sans CJK SC"],
    monospace: &["monospace", "DejaVu Sans Mono", "Noto Sans Mono"],
    cursive: &["cursive", "DejaVu Sans"],
    fantasy: &["fantasy", "DejaVu Sans"],
    system_ui: &[
        "system-ui",
        "sans-serif",
        "Roboto",
        "DejaVu Sans",
        "Noto Sans",
    ],
};

/// Returns the font fontconfig sorts first for `c`.
pub(super) fn font_for_char(c: char) -> Option<FontFile> {
    fontconfig::for_char("sans-serif", c)
}
