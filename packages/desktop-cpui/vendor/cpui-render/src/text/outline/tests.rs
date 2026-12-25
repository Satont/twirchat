//! Tests of outline fonts: generic families map to system fonts; bold, italic, fallback and
//! system-picked fonts all give outlines; built-in fonts work as the others do.

use super::*;
use crate::GenericFamily;

const INTER: &[u8] = include_bytes!("../../../../../assets/fonts/Inter-Regular.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../../../assets/fonts/Inter-SemiBold.ttf");

#[cfg(target_os = "macos")]
#[test]
fn system_fonts_give_outlines_bold_italic_and_fallbacks() {
    let fonts = OutlineFonts::new();
    let sans = [FontSpec::Generic(GenericFamily::SansSerif)];
    let sans = OutlineFont::new(&sans);
    let a = fonts.glyph(sans, 'A').expect("Helvetica has A");
    assert!(a.advance > 0.5 && a.advance < 0.8, "{}", a.advance);
    assert!(!a.outline.is_empty());
    // Bold is never narrower.
    let bold = fonts.glyph(sans.bold(), 'A').unwrap();
    assert!(bold.advance >= a.advance);
    assert!(fonts.glyph(sans.italic(), 'A').is_some());
    // Chinese missing from the font comes from a fallback.
    let helvetica = [FontSpec::Name("Helvetica".into())];
    assert!(fonts.glyph(OutlineFont::new(&helvetica), '中').is_some());
    // Devanagari, which no fallback has, comes from the font the system picks.
    assert!(fonts.glyph(OutlineFont::new(&helvetica), 'क').is_some());
    // An unknown family is covered by the fallbacks.
    let unknown = [FontSpec::Name("绝不存在的字体".into())];
    assert!(fonts.glyph(OutlineFont::new(&unknown), 'x').is_some());
    // The interface font, which the system does not return by name.
    let system = [FontSpec::Generic(GenericFamily::SystemUi)];
    assert!(fonts.glyph(OutlineFont::new(&system).bold(), 'A').is_some());
    let m = fonts.metrics(sans);
    assert!(m.ascent > 0.6 && m.descent > 0.1, "{m:?}");
}

/// A font given as bytes gives outlines; its bold is the heavier font given so, and its italic
/// is slanted, as it has none.
#[test]
fn built_in_fonts_give_outlines_at_their_own_weights() {
    let fonts = OutlineFonts::new();
    let inter = [FontSpec::Bytes(INTER), FontSpec::Bytes(INTER_SEMIBOLD)];
    let inter = OutlineFont::new(&inter);
    let regular = fonts.glyph(inter, 'A').expect("Inter has A");
    let bold = fonts.glyph(inter.bold(), 'A').expect("Inter SemiBold has A");
    assert!(
        bold.advance > regular.advance,
        "{} {}",
        bold.advance,
        regular.advance
    );
    let italic = fonts.glyph(inter.italic(), 'l').expect("Inter has l");
    let upright = fonts.glyph(inter, 'l').unwrap();
    assert_eq!(italic.advance, upright.advance);
    assert_ne!(
        format!("{:?}", italic.outline),
        format!("{:?}", upright.outline)
    );
    let m = fonts.metrics(inter);
    assert!(m.ascent > 0.6 && m.x_height > 0.4, "{m:?}");
}

/// Weights are rounded to a hundred, so nearby ones share a face.
#[test]
fn nearby_weights_share_a_face() {
    let fonts = OutlineFonts::new();
    let inter = [FontSpec::Bytes(INTER)];
    for weight in 380..=420 {
        assert!(fonts.glyph(OutlineFont::new(&inter).weight(FontWeight(weight)), 'a').is_some());
    }
    let inner = fonts.inner.lock().unwrap();
    assert_eq!((inner.lookup.len(), inner.faces.len()), (1, 1));
}

/// Names come from untrusted files: past the limit everything is cleared, and outlines still come.
#[test]
fn lookups_stay_bounded() {
    let fonts = OutlineFonts::new();
    let inter = FontSpec::Bytes(INTER);
    for i in 0..MAX_LOOKUPS * 3 {
        let families = [
            FontSpec::Name(format!("cpui-no-such-family-{i}")),
            inter.clone(),
        ];
        assert!(fonts.glyph(OutlineFont::new(&families), 'a').is_some());
        let inner = fonts.inner.lock().unwrap();
        assert!(inner.lookup.len() <= MAX_LOOKUPS);
        assert!(inner.faces.len() <= MAX_LOOKUPS);
    }
}

#[test]
fn generic_families_parse_from_their_names() {
    assert_eq!(
        GenericFamily::from_name(" Sans-Serif "),
        Some(GenericFamily::SansSerif)
    );
    assert_eq!(
        GenericFamily::from_name("ui-monospace"),
        Some(GenericFamily::Monospace)
    );
    assert_eq!(
        GenericFamily::from_name("system-ui"),
        Some(GenericFamily::SystemUi)
    );
    assert_eq!(GenericFamily::from_name("Helvetica"), None);
    // Each resolves through the interface fonts as any other request does.
    if cfg!(target_os = "macos") {
        assert!(FontSpec::Generic(GenericFamily::Serif).check().is_ok());
        assert!(FontSpec::Generic(GenericFamily::SystemUi).check().is_ok());
    }
}
