//! Tests of font selection, weights, and file loading and sharing.

use super::*;
#[cfg(target_os = "macos")]
use crate::FontSpec;
use crate::text::font::tests::{bare_font, shared};
#[cfg(target_os = "macos")]
use crate::text::system_outline::GlyphPath;

#[cfg(target_os = "linux")]
#[test]
fn a_collection_can_be_selected_by_index() {
    use crate::text::{fontconfig::test_fonts, test_font};
    let data = test_font::collection(&[
        (test_fonts::COLLECTION, "Regular", 400, false),
        (test_fonts::COLLECTION, "Bold", 700, false),
    ]);
    let data = shared(data);
    let regular = select(&data, None, Some(0)).unwrap();
    assert_eq!(
        postscript_name(&regular.font).as_deref(),
        Some("CpuiCollection-Regular")
    );
    let bold = select(&data, None, Some(1)).unwrap();
    assert_eq!(
        postscript_name(&bold.font).as_deref(),
        Some("CpuiCollection-Bold")
    );
}

#[test]
fn only_fonts_with_drawable_glyphs_are_selected() {
    // Any table drawn here qualifies; `hvgl` alone only on Apple platforms.
    let system = |tags: &[&[u8; 4]]| select(&shared(bare_font(tags)), None, None).map(|s| s.system);
    for tag in GLYPH_TABLES {
        assert_eq!(system(&[b"cmap", tag]), Some(false), "{tag:?}");
    }
    let hvgl = system(&[b"cmap", b"hmtx", b"hvgl"]);
    assert_eq!(hvgl, cfg!(target_vendor = "apple").then_some(true));
    assert_eq!(system(&[b"cmap", b"hmtx"]), None);
}

#[cfg(target_os = "macos")]
pub(crate) fn postscript(face: &Face) -> String {
    postscript_name(face.font()).expect("every system font has a PostScript name")
}

#[cfg(target_os = "macos")]
#[test]
fn named_instances_of_variable_fonts_are_selected_by_postscript_name() {
    // Since macOS 15 `PingFangSC-Regular` is only a named instance of `PingFangSC-Medium`.
    let file = FontSpec::Name("苹方-简".into()).resolve().expect("PingFang ships with macOS");
    let face = Face::open(&file).expect("PingFang opens");
    let font = face.font();
    if font.named_instances().is_empty() {
        return; // Older PingFang is static, one font per weight.
    }
    let named = |instance: &skrifa::font::variation::NamedInstance<'_>| {
        instance.postscript_name().and_then(|id| name(font, id))
    };
    let names: Vec<_> = font.named_instances().iter().filter_map(|i| named(&i)).collect();
    assert!(
        names.iter().any(|n| n == "PingFangSC-Semibold"),
        "{names:?}"
    );
    let regular = (font.named_instances().iter())
        .find(|i| named(i).as_deref() == Some("PingFangSC-Regular"))
        .expect("named instances include regular");
    assert_eq!(
        face.coords,
        Instance::new(font, regular.index()).unwrap().coords
    );
}

#[cfg(target_os = "macos")]
#[test]
fn hvgl_only_fonts_get_outlines_from_the_system() {
    let file = FontSpec::Name("苹方-简".into()).resolve().unwrap();
    let face = Face::open(&file).expect("PingFang opens");
    let font = face.font();
    let Some(system) = &face.system else {
        // PingFang with more than `hvgl` is read here (`glyf` before macOS 15, `CFF ` on 27).
        let data = load(&file.path).unwrap();
        let drawable = GLYPH_TABLES.map(|tag| (0..4).any(|index| has_table(&data, index, tag)));
        assert!(drawable.contains(&true));
        return;
    };
    // CoreText adds the same `trak` tracking to every glyph, so the difference from the font's
    // own advances must be constant; a wrong instance differs between Latin and Han.
    let gaps: Vec<f32> = ['中', 'a', '0', '。']
        .into_iter()
        .map(|c| {
            let glyph = face.glyph(c);
            assert_ne!(glyph, 0, "{c}");
            let ours = font.glyph_metrics().h_advance(glyph.into()) * 1000.0 / face.units_per_em();
            system.advance(glyph, 1000.0) - ours
        })
        .collect();
    assert!(gaps.iter().all(|g| (g - gaps[0]).abs() < 0.5), "{gaps:?}");
    assert!(gaps[0].abs() < 10.0, "{gaps:?}");
    let mut path = GlyphPath::default();
    system.outline(face.glyph('中'), 16.0, &mut path);
    assert!(path.verbs.len() > 10, "{path:?}");
    let mut space = GlyphPath::default();
    system.outline(face.glyph(' '), 16.0, &mut space);
    assert!(space.verbs.is_empty(), "a space has no outline");
}

#[cfg(target_os = "macos")]
#[test]
fn a_collection_opens_the_face_named_by_its_postscript_name() {
    let path = "/System/Library/Fonts/Menlo.ttc";
    let bold = FontFile {
        path: path.into(),
        postscript: Some("Menlo-Bold".into()),
        index: None,
    };
    let face = Face::open(&bold).expect("Menlo ships with macOS");
    assert_eq!(postscript(&face), "Menlo-Bold");

    // Without a PostScript name, or with an unknown one, the first font is used.
    let first = Face::open(&FontFile::first(path)).unwrap();
    assert_eq!(postscript(&first), "Menlo-Regular");
    let unknown = FontFile {
        path: path.into(),
        postscript: Some("Menlo-Nothing".into()),
        index: None,
    };
    assert_eq!(postscript(&Face::open(&unknown).unwrap()), "Menlo-Regular");
}

#[cfg(target_os = "macos")]
#[test]
fn weight_follows_the_axis_and_the_rest_is_emboldened() {
    use crate::text::BOLD_RATIO;

    // With a weight axis only the coordinates change.
    let sf = FontFile::first("/System/Library/Fonts/SFNSMono.ttf");
    let regular = Face::open(&sf).expect("SF Mono ships with macOS");
    let (_, max) = weight_range(regular.font()).expect("SF Mono has a weight axis");
    let bold = Face::open_at(&sf, 300).unwrap();
    assert_ne!(bold.coords, regular.coords);
    assert_eq!((regular.embolden, bold.embolden), (0.0, 0.0));
    assert_eq!(Face::open_at(&sf, 0).unwrap().coords, regular.coords);
    // Past the axis, the rest is widened.
    let past = Face::open_at(&sf, (max - REGULAR) as i16 + 150).unwrap();
    assert!((past.embolden - BOLD_RATIO / 2.0).abs() < 1e-6);

    // Menlo has no axis and a bold (700) in the same file: +300 takes the bold; +200 keeps the
    // regular and +450 the bold, widening the difference.
    let menlo = FontFile::first("/System/Library/Fonts/Menlo.ttc");
    let bold = Face::open_at(&menlo, 300).unwrap();
    assert_eq!(
        (postscript(&bold).as_str(), bold.embolden),
        ("Menlo-Bold", 0.0)
    );
    let medium = Face::open_at(&menlo, 200).unwrap();
    assert_eq!(postscript(&medium), "Menlo-Regular");
    assert!((medium.embolden - BOLD_RATIO * 2.0 / 3.0).abs() < 1e-6);
    let black = Face::open_at(&menlo, 450).unwrap();
    assert_eq!(postscript(&black), "Menlo-Bold");
    assert!((black.embolden - BOLD_RATIO / 2.0).abs() < 1e-6);
    // Italics look among italics only.
    let italic = FontFile {
        postscript: Some("Menlo-Italic".to_owned()),
        ..menlo.clone()
    };
    assert_eq!(
        postscript(&Face::open_at(&italic, 300).unwrap()),
        "Menlo-BoldItalic"
    );
    // Lighter weights take a lighter sibling.
    let heavy = FontFile {
        postscript: Some("Menlo-Bold".to_owned()),
        ..menlo
    };
    assert_eq!(
        postscript(&Face::open_at(&heavy, -300).unwrap()),
        "Menlo-Regular"
    );

    // Monaco has no siblings: heavier is widened, lighter is left alone.
    let monaco = FontFile::first("/System/Library/Fonts/Monaco.ttf");
    assert_eq!(Face::open_at(&monaco, 300).unwrap().embolden, BOLD_RATIO);
    assert_eq!(Face::open_at(&monaco, -100).unwrap().embolden, 0.0);
}

/// Linux takes the bold file next to the regular one; skipped if the fonts are missing.
#[cfg(target_os = "linux")]
#[test]
fn bold_files_next_to_the_regular_one_are_used() {
    for (regular, bold) in [
        (
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ),
        (
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
        ),
    ] {
        if !Path::new(bold).is_file() || Face::open(&FontFile::first(regular)).is_none() {
            continue;
        }
        let found = weight::sibling(
            &FontFile::first(regular),
            Face::open(&FontFile::first(regular)).unwrap().font(),
            BOLD_STEP,
        );
        let (file, gained) = found.unwrap_or_else(|| panic!("{regular} has a bold face"));
        assert_eq!(file.path, Path::new(bold));
        assert_eq!(gained, BOLD_STEP);
        let heavy = Face::open_at(&FontFile::first(regular), BOLD_STEP as i16).unwrap();
        assert_eq!((heavy.gained, heavy.embolden), (BOLD_STEP, 0.0));
    }
}

/// Fonts the current user can modify are read into memory; root's are mapped.
#[cfg(unix)]
#[test]
fn only_files_users_cannot_change_are_mapped() {
    let path = std::env::temp_dir().join(format!("cpui-font-{}.ttf", std::process::id()));
    std::fs::write(&path, b"not really a font").unwrap();
    let data = load(&path).unwrap();
    assert_eq!(&data[..], b"not really a font");
    // As root (e.g. in a container) the test file is mapped too, and truncating it is unsafe.
    let root = std::os::unix::fs::MetadataExt::uid(&std::fs::metadata(&path).unwrap()) == 0;
    assert_eq!(matches!(*data, FontData::Owned(_)), !root);
    if !root {
        // Truncation leaves the loaded contents intact.
        std::fs::write(&path, b"").unwrap();
        assert_eq!(&data[..], b"not really a font");
    }
    drop(data);
    std::fs::remove_file(&path).unwrap();
    // Files of root are still mapped.
    let system = load(Path::new("/etc/hosts")).unwrap();
    assert!(matches!(*system, FontData::Mapped(_)));
}

/// Read-only files of other accounts, such as system services, count as unmodifiable.
#[cfg(unix)]
#[test]
fn files_of_other_accounts_are_not_modifiable() {
    let (user, service) = (501, 242);
    // The current user's file.
    assert!(is_modifiable(user, 0o644, user));
    // Files of root and of another account.
    assert!(!is_modifiable(0, 0o644, user));
    assert!(!is_modifiable(service, 0o644, user));
    // Group or other write access makes any file modifiable.
    assert!(is_modifiable(service, 0o664, user));
    assert!(is_modifiable(0, 0o646, user));
    // As root, root's files are mapped but other accounts' files may change.
    assert!(!is_modifiable(0, 0o644, 0));
    assert!(is_modifiable(user, 0o644, 0));
}

/// One file is loaded once, reread after replacement and freed when unused.
///
/// Unix only: Windows cannot rewrite a mapped file.
#[cfg(unix)]
#[test]
fn faces_of_one_file_share_its_content() {
    let path = std::env::temp_dir().join(format!("cpui-shared-{}.ttf", std::process::id()));
    std::fs::write(&path, b"first").unwrap();
    let first = load(&path).unwrap();
    assert!(Arc::ptr_eq(&first, &load(&path).unwrap()));
    // New contents load anew; the loaded copy is unchanged.
    std::fs::write(&path, b"second, longer").unwrap();
    let second = load(&path).unwrap();
    assert_eq!(&second[..], b"second, longer");
    assert!(!Arc::ptr_eq(&first, &second));
    let in_use = || {
        let loaded = LOADED.lock().unwrap();
        let live = |(source, data): &(Source, Weak<FontData>)| {
            source.path == path && data.strong_count() > 0
        };
        loaded.iter().filter(|entry| live(entry)).count()
    };
    drop(first);
    assert_eq!(in_use(), 1);
    drop(second);
    assert_eq!(in_use(), 0);
    std::fs::remove_file(&path).unwrap();
}
