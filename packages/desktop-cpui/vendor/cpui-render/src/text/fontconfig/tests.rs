//! Tests of fontconfig queries against a private configuration.

use super::test_fonts::{self, EmptyConfig, Isolated};
use super::*;

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// With no fonts, every query is empty.
#[test]
fn an_empty_configuration_has_no_fonts() {
    let Some(_empty) = EmptyConfig::new() else {
        return;
    };
    assert!(available());
    assert_eq!(files(), Some(Vec::new()));
    assert!(best("sans-serif").is_none());
    assert!(sorted("sans-serif").is_empty());
    assert!(for_char("sans-serif", 'a').is_none());
    assert!(chain("sans-serif").is_empty());
    assert!(lookup(test_fonts::DEFAULT, false, false).is_none());
}

#[test]
fn family_names_ignore_case_and_spaces_but_not_hyphens() {
    // `DejaVuSans` equals `DejaVu Sans` but not `DejaVu-Sans`.
    assert!(names_family(&names(&["DejaVu Sans"]), "dejavusans"));
    assert!(names_family(
        &names(&["DejaVu Sans", "Nordwand Mono"]),
        "NordwandMono"
    ));
    assert!(!names_family(&names(&["DejaVu Sans"]), "DejaVu-Sans"));
    assert!(!names_family(&names(&["DejaVu_Sans"]), "DejaVu Sans"));
}

#[test]
fn an_unknown_name_is_not_substituted() {
    let Some(_isolated) = Isolated::new() else {
        return;
    };
    // fontconfig returns some font for any name; that must count as not found.
    for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
        assert!(
            lookup("Cpui Missing 7f3a", bold, italic).is_none(),
            "{bold} {italic}"
        );
    }
}

#[test]
fn an_alias_configured_in_fontconfig_is_found() {
    let Some(isolated) = Isolated::new() else {
        return;
    };
    assert_ne!(isolated.other_alias(), isolated.alias());
    assert_ne!(
        isolated.regular(isolated.other_alias()).as_path(),
        isolated.fallback()
    );
    let found = lookup(test_fonts::OTHER_ALIAS, false, false).expect("the config has the alias");
    assert_eq!(found.file.path, isolated.regular(isolated.other_alias()));
}

/// An alias resolves even when its target is also the fallback for unknown names.
#[test]
fn an_alias_to_the_fallback_face_is_found() {
    let Some(isolated) = Isolated::new() else {
        return;
    };
    assert_eq!(
        isolated.regular(isolated.alias()).as_path(),
        isolated.fallback()
    );
    // The result's families omit the alias, so it looks like an unknown name.
    let direct = best(test_fonts::ALIAS).expect("fontconfig returns a font");
    assert!(!names_family(&direct.families, test_fonts::ALIAS));
    let found =
        lookup(test_fonts::ALIAS, false, false).expect("the alias points at the fallback font");
    assert_eq!(found.file.path, isolated.fallback());
    // Family comparison ignores case.
    assert!(lookup(&test_fonts::ALIAS.to_lowercase(), false, false).is_some());
    // Styled requests resolve aliases even without a matching style.
    assert!(lookup(test_fonts::ALIAS, true, true).is_some());
}

#[test]
fn a_collection_face_keeps_its_index() {
    let Some(isolated) = Isolated::new() else {
        return;
    };
    let found =
        lookup(test_fonts::COLLECTION, true, false).expect("the collection has a bold face");
    assert_eq!(found.file.path, isolated.regular(test_fonts::COLLECTION));
    assert_eq!(
        found.file.index,
        Some(1),
        "bold is the second face in the collection"
    );
    let face = crate::text::font::Face::open(&found.file).expect("the collection font opens");
    assert_eq!(
        crate::text::font::postscript_name(face.font()).as_deref(),
        Some("CpuiCollection-Bold")
    );
}

#[test]
fn an_unknown_alias_target_is_not_a_font() {
    let Some(_isolated) = Isolated::new() else {
        return;
    };
    // A fallback does not satisfy an alias of an uninstalled family.
    assert!(lookup(test_fonts::MISSING_ALIAS, false, false).is_none());
}

#[test]
fn a_font_excluded_by_the_config_is_not_listed_or_found() {
    let Some(isolated) = Isolated::new() else {
        return;
    };
    let excluded = isolated.excluded();
    assert!(excluded.is_file());
    let files = files().expect("fontconfig is available");
    assert!(!files.contains(&excluded));
    assert!(lookup(test_fonts::EXCLUDED, false, false).is_none());
    assert!(
        !crate::text::font_list::list()
            .iter()
            .any(|family| family.name == test_fonts::EXCLUDED)
    );
    // A failed lookup must not scan directories and revive excluded fonts.
    assert!(crate::FontSpec::Name(test_fonts::EXCLUDED.into()).resolve().is_none());
}

/// Without a loadable libfontconfig the process starts and uses the usual font directories.
#[test]
fn a_missing_library_starts_and_uses_common_paths() {
    let dir = std::env::temp_dir().join(format!("cpui-no-fontconfig-{}", std::process::id()));
    let fonts = dir.join("fonts");
    let lib = dir.join("lib");
    std::fs::create_dir_all(&fonts).unwrap();
    std::fs::create_dir_all(&lib).unwrap();
    let expected = fonts.join("CPUI_Default-Regular.ttf");
    test_fonts::write_font(&expected, test_fonts::DEFAULT);
    // An unloadable file of the right name simulates a missing library.
    std::fs::write(lib.join("libfontconfig.so.1"), b"not a shared library").unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "text::fontconfig::tests::a_common_path_child",
            "--nocapture",
        ])
        .env("XDG_DATA_HOME", &dir)
        .env("LD_LIBRARY_PATH", &lib)
        .env("CPUI_TEST_COMMON_FONT", &expected)
        .status()
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(status.success());
}

/// Child side of the test without fontconfig; skipped in normal runs.
#[test]
fn a_common_path_child() {
    let Some(expected) = std::env::var_os("CPUI_TEST_COMMON_FONT") else {
        return;
    };
    assert!(!available());
    assert!(best("sans-serif").is_none());
    assert!(sorted("sans-serif").is_empty());
    assert!(for_char("sans-serif", 'a').is_none());
    assert!(chain("sans-serif").is_empty());
    assert!(files().is_none());
    assert!(lookup(test_fonts::DEFAULT, false, false).is_none());
    let found = crate::FontSpec::Name(test_fonts::DEFAULT.into())
        .resolve()
        .expect("a font in the usual font directories");
    assert_eq!(found.path, std::path::PathBuf::from(expected));
    assert!(
        crate::text::font_list::list()
            .iter()
            .any(|family| family.name == test_fonts::DEFAULT)
    );
}

#[test]
fn generic_family_names_are_found() {
    let Some(_isolated) = Isolated::new() else {
        return;
    };
    // Generic names count as found.
    for family in ["serif", "sans-serif", "monospace", "system-ui", "sans"] {
        assert!(lookup(family, false, false).is_some(), "{family}");
    }
}

#[test]
fn sorted_fonts_are_usable_font_files() {
    let Some(_isolated) = Isolated::new() else {
        return;
    };
    assert!(!sorted("sans-serif").is_empty());
}

/// The `monospace` chain follows the configured order, keeping fonts that add characters.
#[test]
fn the_monospace_chain_keeps_the_fonts_that_add_characters() {
    let Some(isolated) = Isolated::new() else {
        return;
    };
    let chain: Vec<_> = chain("monospace").into_iter().map(|f| f.path).collect();
    let expected = [test_fonts::CHAIN_FIRST, test_fonts::CHAIN_NEXT].map(|f| isolated.regular(f));
    assert_eq!(chain, expected);
}

/// Takes the first font in configured order that has the character, else `None`.
#[test]
fn a_character_is_served_by_the_first_font_that_has_it() {
    let Some(isolated) = Isolated::new() else {
        return;
    };
    // Only the last of the three `monospace` fonts has this private-use symbol.
    let found =
        for_char("monospace", test_fonts::CHAIN_SYMBOL).expect("some font has this character");
    assert_eq!(found.path, isolated.regular(test_fonts::CHAIN_NEXT));
    // The first font wins when several have the character.
    let found = for_char("monospace", 'a').expect("some font has this character");
    assert_eq!(found.path, isolated.regular(test_fonts::CHAIN_FIRST));
    // No font has it.
    assert!(for_char("monospace", '\u{10fffd}').is_none());
    assert!(for_char("sans-serif", '\u{10fffd}').is_none());
}

#[test]
fn the_font_list_contains_the_custom_directory() {
    let Some(isolated) = Isolated::new() else {
        return;
    };
    let files = files().expect("fontconfig is available");
    for family in [test_fonts::DEFAULT, test_fonts::TARGET, test_fonts::STYLE] {
        assert!(files.contains(&isolated.regular(family)), "{family}");
    }
}

#[test]
fn the_desktop_and_rules_choose_how_each_font_is_drawn_at_each_size() {
    let Some(isolated) = Isolated::new() else {
        return;
    };
    let rendering_at = |family: &str, size: f32, desktop| {
        let data = std::fs::read(isolated.regular(family)).unwrap();
        rendering(&skrifa::Font::new(data, 0).unwrap(), size, desktop).unwrap()
    };
    let none = DesktopTextSettings::default();
    // The distribution's default is appended, and so applies to fonts without rules.
    assert_eq!(
        rendering_at(test_fonts::DEFAULT, 16.0, none),
        Rendering::DEFAULT
    );
    let target = rendering_at(test_fonts::TARGET, 16.0, none);
    assert_eq!(
        (target.subpixel, target.filter),
        (Some(SubpixelOrder::Bgr), LcdFilter::Light)
    );
    assert!(!rendering_at(test_fonts::TARGET, 8.0, none).antialias);
    assert!(!rendering_at(test_fonts::STYLE, 16.0, none).hinting);

    // The desktop's settings come before the default, and rules still override them.
    let desktop = DesktopTextSettings {
        antialias: Some(DesktopAntialias::Subpixel(SubpixelOrder::Rgb)),
        hinting: Some(false),
    };
    let default = rendering_at(test_fonts::DEFAULT, 16.0, desktop);
    assert_eq!(
        (default.subpixel, default.hinting),
        (Some(SubpixelOrder::Rgb), false)
    );
    let target = rendering_at(test_fonts::TARGET, 16.0, desktop).subpixel;
    assert_eq!(target, Some(SubpixelOrder::Bgr));
    let aliased = DesktopTextSettings {
        antialias: Some(DesktopAntialias::None),
        hinting: None,
    };
    assert!(!rendering_at(test_fonts::DEFAULT, 16.0, aliased).antialias);
}
