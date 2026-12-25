//! Tests of installed family listing, lookup and name table reading.

use super::*;
#[cfg(target_os = "macos")]
use crate::text::font_path::FontSpec;

#[test]
fn families_are_sorted_and_deduplicated_ignoring_how_names_are_written() {
    let family = |name: &str| FontFamily {
        name: name.to_owned(),
        aliases: Vec::new(),
        monospaced: false,
        file: FontFile::first("a.ttf"),
    };
    let names: Vec<String> = sorted(vec![
        family("Zed"),
        family("apple"),
        family("Maple Mono"),
        family("MapleMono"),
    ])
    .into_iter()
    .map(|family| family.name)
    .collect();
    assert_eq!(names, ["apple", "Maple Mono", "Zed"]);
}

#[test]
fn an_unknown_or_blank_name_finds_no_family() {
    for name in ["", " - _", "cpui 不存在的字体 42"] {
        assert_eq!(find_family(name), None, "{name:?}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn installed_families_tell_monospace_from_proportional() {
    let fonts = installed_fonts();
    let of = |name: &str| fonts.iter().find(|family| family.name == name).unwrap();
    assert!(of("Menlo").monospaced);
    assert!(!of("Helvetica").monospaced);
    assert!(of("SF Mono").monospaced);
    assert!(fonts.iter().all(|family| !family.name.starts_with('.')));
}

#[cfg(target_os = "macos")]
#[test]
fn a_family_name_written_without_spaces_still_resolves() {
    for name in ["CourierNew", "couriernew", "courier-new"] {
        let found = FontSpec::Name(name.into()).resolve();
        assert_eq!(
            found,
            FontSpec::Name("Courier New".into()).resolve(),
            "{name}"
        );
        assert!(FontSpec::Name(name.into()).check().is_ok(), "{name}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn scanning_font_files_reads_families_and_prefers_the_regular_face() {
    let paths = ["/System/Library/Fonts/Menlo.ttc", "/etc/hosts"].map(std::path::PathBuf::from);
    let families = scan(paths.iter());
    assert_eq!(families.len(), 1);
    assert_eq!(families[0].name, "Menlo");
    assert!(families[0].monospaced);
    assert_eq!(
        families[0].file.postscript.as_deref(),
        Some("Menlo-Regular")
    );
    assert!(
        families[0].aliases.iter().any(|alias| alias == "Menlo-Regular"),
        "{:?}",
        families[0].aliases
    );
}

/// On Linux the list comes from fontconfig, so it includes fonts outside the usual directories.
#[cfg(target_os = "linux")]
#[test]
fn installed_families_include_fontconfig_directories() {
    use crate::text::fontconfig::test_fonts::{self, Isolated};

    let Some(_isolated) = Isolated::new() else {
        return;
    };
    let families = list();
    for name in [test_fonts::DEFAULT, test_fonts::TARGET, test_fonts::STYLE] {
        assert!(families.iter().any(|family| family.name == name), "{name}");
    }
}

#[test]
fn a_family_found_by_its_name_uses_its_regular_face() {
    use crate::text::test_font::{Names, named};
    let dir = std::env::temp_dir().join(format!("cpui-scan-split-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let face = |file: &str, legacy: &str, style: &str, weight: u16| {
        let names = Names {
            family: legacy,
            subfamily: "Regular",
            typographic_family: Some("Cpui Scan"),
            typographic_subfamily: Some(style),
        };
        let path = dir.join(file);
        std::fs::write(&path, named(&names, weight, false)).unwrap();
        path
    };
    // The Medium is nearer 400, and calls itself Regular in its own legacy family.
    let paths = [
        face("a.ttf", "Cpui Scan Medium", "Medium", 380),
        face("b.ttf", "Cpui Scan", "Regular", 330),
    ];
    let families = scan(paths.iter());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(families.len(), 1);
    assert_eq!(families[0].name, "Cpui Scan");
    assert_eq!(families[0].file.path, paths[1]);
}

#[test]
fn a_family_is_found_by_a_localized_name_or_its_postscript_name() {
    let family = FontFamily {
        name: "Microsoft YaHei".into(),
        aliases: vec!["微软雅黑".into(), "MicrosoftYaHei".into()],
        monospaced: false,
        file: FontFile::first("a.ttf"),
    };
    for name in [
        "Microsoft YaHei",
        "microsoft yahei",
        "微软雅黑",
        "Microsoft-YaHei",
    ] {
        assert!(family.matches(&normalize(name)), "{name}");
    }
    assert!(!family.matches(&normalize("微软雅黑 UI")));
}

#[cfg(target_os = "macos")]
#[test]
fn refreshing_reads_the_same_families_again() {
    let before = installed_fonts();
    let after = refresh_installed_fonts();
    assert_eq!(before, after);
    assert!(
        std::ptr::eq(installed_fonts().as_ptr(), after.as_ptr()),
        "the cache takes the refreshed list"
    );
}
