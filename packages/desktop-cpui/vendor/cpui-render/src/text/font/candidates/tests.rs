//! Tests of the CJK language: the user's languages pick glyph forms, the app's takes precedence.

use super::*;

#[test]
fn chinese_japanese_and_korean_locales_pick_their_own_glyph_forms() {
    for (locale, language) in [
        ("zh_TW.UTF-8", "zh-tw"),
        ("zh_HK.UTF-8", "zh-hk"),
        ("zh_CN.UTF-8", "zh-cn"),
        ("ja_JP.UTF-8", "ja-jp"),
        ("ko_KR.UTF-8", "ko-kr"),
        ("zh", "zh-cn"),
        ("en_US.UTF-8", "zh-cn"),
        ("C", "zh-cn"),
        ("", "zh-cn"),
    ] {
        assert_eq!(cjk_language_of(locale), language, "{locale}");
    }
}

#[test]
fn the_app_language_overrides_the_system_language_for_cjk_glyphs() {
    assert_eq!(cjk_language(Some("zh-tw")), "zh-tw");
}

#[test]
fn han_forms_follow_the_apps_language_then_the_users() {
    for (tag, han) in [
        ("ja_JP.UTF-8", Some(Han::Japanese)),
        ("ko", Some(Han::Korean)),
        ("zh-CN", Some(Han::Simplified)),
        ("zh-Hans-HK", Some(Han::Simplified)),
        ("zh-TW", Some(Han::Traditional)),
        ("zh-Hant-CN", Some(Han::Traditional)),
        ("zh-Hant-HK", Some(Han::HongKong)),
        ("yue-MO", Some(Han::HongKong)),
        ("en-US", None),
    ] {
        assert_eq!(Han::of(tag), han, "{tag}");
    }
    let user = || ["en-US", "ja-JP", "zh-CN"].map(String::from);
    assert_eq!(Han::preferred(None, user()), Han::Japanese);
    assert_eq!(Han::preferred(Some("zh-TW"), user()), Han::Traditional);
    // An app in a language without Han characters leaves them to the user's.
    assert_eq!(Han::preferred(Some("fr"), user()), Han::Japanese);
    assert_eq!(Han::preferred(Some("fr"), []), Han::Simplified);
}

#[test]
fn every_platform_puts_the_japanese_font_ahead_and_keeps_emoji_in_place() {
    let first = |found: &Candidates| found.fallbacks[0].all().remove(0);
    for (plain, japanese, name) in [
        (
            windows::defaults(Han::Simplified),
            windows::defaults(Han::Japanese),
            "YuGothM.ttc",
        ),
        (
            apple::defaults(Han::Simplified),
            apple::defaults(Han::Japanese),
            "W4.ttc",
        ),
    ] {
        assert!(first(&japanese).path.to_string_lossy().ends_with(name));
        let emoji = |found: &Candidates| found.fallbacks[found.emoji].all();
        assert_eq!(emoji(&japanese), emoji(&plain), "{name}");
    }
    let android = first(&android::defaults(Han::Japanese));
    assert_eq!(android.postscript.as_deref(), Some("NotoSansCJKjp-Regular"));
}
