//! Tests of the fallback list: the regular font of each family, in the system's order.

use super::*;

/// As in `/system/etc/fonts.xml`: named families, aliases, families by language, variable
/// fonts with an axis element, and collections with an index.
const LIST: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<familyset version="23">
    <family name="sans-serif">
        <font weight="100" style="normal">Roboto-Thin.ttf</font>
        <font weight="400" style="normal">Roboto-Regular.ttf</font>
        <font weight="400" style="italic">Roboto-Italic.ttf</font>
        <font weight="700" style="normal">Roboto-Bold.ttf</font>
    </family>
    <alias name="arial" to="sans-serif" />
    <family lang="und-Thai" variant="elegant">
        <font weight="400" style="normal" postScriptName="NotoSansThai">NotoSansThai-Regular.ttf
        </font>
        <font weight="400" style="normal" fallbackFor="serif">NotoSerifThai-Regular.ttf</font>
    </family>
    <family lang="und-Deva" variant="elegant">
        <font weight="400" style="normal" postScriptName="NotoSansDevanagari-Regular">
            NotoSansDevanagari-VF.ttf
            <axis tag="wght" stylevalue="400"/>
        </font>
        <font weight="700" style="normal">NotoSansDevanagari-VF.ttf
            <axis tag="wght" stylevalue="700"/>
        </font>
    </family>
    <family lang="zh-Hans">
        <font weight="400" style="normal" index="2" postScriptName="NotoSansCJKjp-Regular">
            NotoSansCJK-Regular.ttc
        </font>
    </family>
    <family>
        <font weight="400" style="normal">../outside.ttf</font>
        <font weight="400" style="normal">NotoSansSymbols-Regular-Subsetted.ttf</font>
    </family>
</familyset>"#;

#[test]
fn the_list_gives_each_familys_regular_font_in_order() {
    let files = fallback_fonts(LIST, "/system/fonts");
    let names: Vec<&str> = (files.iter())
        .map(|file| file.path.file_name().and_then(|name| name.to_str()).unwrap_or_default())
        .collect();
    assert_eq!(
        names,
        [
            "Roboto-Regular.ttf",
            "NotoSansThai-Regular.ttf",
            "NotoSansDevanagari-VF.ttf",
            "NotoSansCJK-Regular.ttc",
            "NotoSansSymbols-Regular-Subsetted.ttf",
        ]
    );
    assert!(files.iter().all(|file| file.path.starts_with("/system/fonts")));
    // A variable font is opened at its regular instance, a collection at its index.
    assert_eq!(
        files[2].postscript.as_deref(),
        Some("NotoSansDevanagari-Regular")
    );
    assert_eq!(
        (files[3].index, files[3].postscript.as_deref()),
        (Some(2), Some("NotoSansCJKjp-Regular"))
    );
}

#[test]
fn a_broken_list_gives_what_it_can() {
    assert!(fallback_fonts("", "/system/fonts").is_empty());
    assert!(fallback_fonts("<font weight=\"400\"", "/system/fonts").is_empty());
    let cut = "<font weight=\"400\" style=\"normal\">A.ttf</font><font weight=\"400\">B.ttf";
    assert_eq!(fallback_fonts(cut, "/fonts").len(), 2);
}
