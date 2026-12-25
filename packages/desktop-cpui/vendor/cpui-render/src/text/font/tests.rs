//! Tests of fallbacks, italics, weights, bold and the fast paths.

use super::*;

/// Builds font data with only a table directory listing `tags`, each table empty.
pub(crate) fn bare_font(tags: &[&[u8; 4]]) -> Vec<u8> {
    let count = tags.len() as u16;
    let mut data = Vec::new();
    data.extend(0x0001_0000u32.to_be_bytes());
    data.extend(count.to_be_bytes());
    data.extend([0; 6]);
    let end = 12 + 16 * u32::from(count);
    for tag in tags {
        data.extend(*tag);
        data.extend(0u32.to_be_bytes());
        data.extend(end.to_be_bytes());
        data.extend(0u32.to_be_bytes());
    }
    data
}

/// `bytes` as the contents of a font file.
pub(crate) fn shared(bytes: Vec<u8>) -> std::sync::Arc<face::FontData> {
    std::sync::Arc::new(face::FontData::Owned(bytes))
}

/// Loads `mono`, `ui` and one monospaced stack of `stack` with weights `(ui, mono, stack)`.
fn fonts_with(
    mono: &[FontSpec],
    ui: &[FontSpec],
    stack: &[FontSpec],
    (ui_weight, mono_weight, stack_weight): (u16, u16, u16),
) -> Fonts {
    let mut set = FontSet {
        mono: mono.to_vec(),
        ui: ui.to_vec(),
        // Not the languages of whoever runs the tests, which pick other CJK fonts.
        cjk_language: Some("zh-CN".into()),
        ..FontSet::default()
    };
    set.weights = FontWeights {
        ui: FontWeight(ui_weight),
        mono: FontWeight(mono_weight),
    };
    assert_eq!(
        set.add(FontStack::monospaced(stack.to_vec()).weight(FontWeight(stack_weight))),
        STACK
    );
    Fonts::load(&set).expect("the system has fonts")
}

/// The stack of [`fonts_with`].
const STACK: FontKind = FontKind::Custom(0);

#[cfg(target_os = "macos")]
#[test]
fn kana_does_not_fall_to_the_korean_font_in_chinese() {
    let mut fonts = defaults();
    let (slot, _) = fonts.resolve(FontKind::Ui, false, 'あ');
    let Slot::Ready(loaded) = &fonts.slots[usize::from(slot)] else {
        panic!("no face for kana");
    };
    let file = loaded.origin.as_ref().unwrap().0.path.to_string_lossy();
    assert!(!file.ends_with("AppleSDGothicNeo.ttc"), "{file}");
}

/// With the app in Japanese, Han characters come from a Japanese font, and bold ones from its
/// own heavier face.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn japanese_han_and_its_bold_come_from_a_japanese_font() {
    let set = FontSet {
        cjk_language: Some("ja-JP".into()),
        ..FontSet::default()
    };
    let found = Candidates::for_platform(&[], &[], Some("ja"));
    let installed = found.fallbacks[0].all().into_iter().find(|file| file.path.is_file());
    let Some(japanese) = installed else {
        return;
    };
    let mut fonts = Fonts::load(&set).unwrap();
    for kind in [FontKind::Ui, FontKind::Mono] {
        for c in ['直', '画', '骨'] {
            let (slot, glyph) = fonts.resolve(kind, false, c);
            let Slot::Ready(loaded) = &fonts.slots[usize::from(slot)] else {
                panic!("the face for {c} is missing");
            };
            assert_eq!(loaded.origin.as_ref().unwrap().0.path, japanese.path, "{c}");
            assert_ne!(glyph, 0, "{c}");
            // MS Gothic, the last resort on Windows, has no bold of its own.
            if !japanese.path.ends_with("msgothic.ttc") {
                let (bold, _, widened) = fonts.resolve_weighted(kind, 3, false, c);
                assert!(bold != slot && widened == 0, "{c}: a heavier face");
            }
        }
    }
}

/// Loads the platform defaults.
fn defaults() -> Fonts {
    fonts_with(&[], &[], &[], (400, 400, 400))
}

/// Returns the platform fallback slots at the weight of `kind`.
fn fallbacks(fonts: &mut Fonts, kind: FontKind) -> Vec<u8> {
    let shift = fonts.families[fonts.family(kind)].shift;
    fonts.fallback_slots(shift)
}

#[test]
#[cfg(target_os = "macos")]
fn italics_are_found_next_to_the_regular_face() {
    // `SFNSMonoItalic.ttf` beside `SFNSMono.ttf`.
    let sf = FontFile::first("/System/Library/Fonts/SFNSMono.ttf");
    let face = Face::open(&sf).expect("SF Mono ships with macOS");
    let found = italic_candidates(&sf, &face);
    assert_eq!(
        found[0].path,
        std::path::PathBuf::from("/System/Library/Fonts/SFNSMonoItalic.ttf")
    );

    // `Menlo-Italic` in the same collection.
    let menlo = FontFile::first("/System/Library/Fonts/Menlo.ttc");
    let face = Face::open(&menlo).unwrap();
    let found = italic_candidates(&menlo, &face);
    assert_eq!(found[0].postscript.as_deref(), Some("Menlo-Italic"));
    let italic = Face::open(&found[0]).unwrap();
    assert_eq!(
        postscript_name(italic.font()).as_deref(),
        Some("Menlo-Italic")
    );
}

#[cfg(target_os = "macos")]
#[test]
fn italic_ascii_takes_the_fast_path_without_an_italic() {
    // Monaco has no italic: italic text falls on the upright face through the ASCII table.
    let monaco = FontSpec::Path("/System/Library/Fonts/Monaco.ttf".into());
    let mut fonts = fonts_with(&[monaco], &[], &[], (400, 400, 400));
    let regular = fonts.resolve(FontKind::Mono, false, 'a');
    assert_eq!(fonts.resolve(FontKind::Mono, true, 'a'), regular);
    assert_eq!(fonts.families[MONO_FAMILY].italic, None);
    assert!(fonts.resolved.is_empty());
}

#[cfg(target_os = "macos")]
#[test]
fn a_monospaced_font_draws_italics_with_its_own_italic() {
    // Menlo has an italic with the same cells.
    let menlo = FontSpec::Path("/System/Library/Fonts/Menlo.ttc".into());
    let mut fonts = fonts_with(&[menlo], &[], &[], (400, 400, 400));
    let regular = fonts.resolve(FontKind::Mono, false, 'a');
    let italic = fonts.resolve(FontKind::Mono, true, 'a');
    assert_ne!(italic.0, regular.0);
    assert!(fonts.is_italic_slot(italic.0) && !fonts.is_italic_slot(regular.0));
    // So does its bold, which is then not slanted again.
    let (bold, _, widened) = fonts.resolve_weighted(FontKind::Mono, 3, true, 'a');
    assert!(fonts.is_italic_slot(bold) && widened == 0);
    // Proportional text has no italic of its own: it is slanted.
    let ui = fonts.resolve(FontKind::Ui, false, 'a');
    assert_eq!(fonts.resolve(FontKind::Ui, true, 'a'), ui);
}

#[cfg(target_os = "macos")]
#[test]
fn a_stack_uses_its_own_fonts_then_those_it_is_based_on() {
    // An empty stack is the kind it is based on; so is one whose fonts cannot open.
    let mut fonts = defaults();
    let mono = fonts.resolve(FontKind::Mono, false, 'a');
    assert_eq!(fonts.resolve(STACK, false, 'a'), mono);
    assert_eq!(
        fonts.resolve(STACK, true, 'a').0,
        fonts.resolve(FontKind::Mono, true, 'a').0
    );
    let missing = FontSpec::Path("/nonexistent/font.ttf".into());
    let mut fonts = fonts_with(&[], &[], &[missing], (400, 400, 400));
    assert_eq!(fonts.resolve(STACK, false, 'a'), mono);
    // A stack that is not in the set draws as interface text.
    let ui = fonts.resolve(FontKind::Ui, false, 'a');
    assert_eq!(fonts.resolve(FontKind::Custom(7), false, 'a'), ui);
    assert!(!fonts.monospaced(FontKind::Custom(7)));

    // A font of its own is primary. Monaco has no italic, so its italic is the upright.
    let monaco = FontSpec::Path("/System/Library/Fonts/Monaco.ttf".into());
    let mut fonts = fonts_with(&[], &[], std::slice::from_ref(&monaco), (400, 400, 400));
    let (slot, glyph) = fonts.resolve(STACK, false, 'a');
    assert_eq!(slot, fonts.primary(STACK));
    assert_ne!(slot, fonts.primary(FontKind::Mono));
    assert_ne!(glyph, 0);
    assert_eq!(fonts.resolve(STACK, true, 'a'), (slot, glyph));
    assert!(fonts.monospaced(STACK));
    // Characters it lacks come from the fonts after it.
    let (cjk, glyph) = fonts.resolve(STACK, false, '字');
    assert_ne!(glyph, 0);
    assert_ne!(cjk, slot);
    assert_eq!(fonts.resolve(FontKind::Mono, false, '字').0, cjk);

    // A proportional stack continues with the interface fonts.
    let mut set = FontSet::default();
    let body = set.add(FontStack::proportional(vec![monaco]));
    let mut fonts = Fonts::load(&set).unwrap();
    assert_eq!(fonts.resolve(body, false, 'a').0, fonts.primary(body));
    assert_ne!(fonts.primary(body), UI);
    assert!(!fonts.monospaced(body));
    assert_eq!(
        fonts.resolve(body, false, '字'),
        fonts.resolve(FontKind::Ui, false, '字')
    );
}

#[test]
fn a_separate_stack_weight_uses_its_own_faces() {
    // The stack gets its own primary and fallbacks; CJK comes from its copy.
    let mut fonts = fonts_with(&[], &[], &[], (400, 400, 300));
    let shared = fallbacks(&mut fonts, FontKind::Mono);
    let own = fallbacks(&mut fonts, STACK);
    assert_ne!(fonts.primary(STACK), fonts.primary(FontKind::Mono));
    assert_eq!(own.len(), shared.len());
    let (cjk, _) = fonts.resolve(STACK, false, '中');
    assert!(!shared.contains(&cjk), "{cjk}");
    // Color emoji have no weight and share one slot.
    assert!(own.contains(&fonts.emoji));
    let (slot, _) = fonts.resolve(STACK, false, '😀');
    assert_eq!(slot, fonts.resolve(FontKind::Mono, false, '😀').0);

    // At the weight of the kind it is based on, the stack shares its fonts.
    let fonts = defaults();
    assert_eq!(fonts.primary(STACK), fonts.primary(FontKind::Mono));
    assert_eq!(fonts.fallback_sets.len(), 1);
}

#[test]
fn a_separate_monospaced_weight_uses_its_own_fallback_faces() {
    // Monospaced CJK comes from its own copy; interface text keeps the original.
    let mut fonts = fonts_with(&[], &[], &[], (400, 600, 600));
    let (ui_set, mono_set) = (
        fallbacks(&mut fonts, FontKind::Ui),
        fallbacks(&mut fonts, FontKind::Mono),
    );
    assert_eq!(mono_set.len(), ui_set.len());
    let (mono, _) = fonts.resolve(FontKind::Mono, false, '中');
    let (ui, _) = fonts.resolve(FontKind::Ui, false, '中');
    // From the fallbacks, or from the interface chain where fontconfig lists a CJK font.
    let ui_chain = &fonts.families[UI_FAMILY].chain;
    assert!(
        !ui_set.contains(&mono) && !ui_chain.contains(&mono),
        "{mono}"
    );
    assert!(ui_set.contains(&ui) || ui_chain.contains(&ui), "{ui}");
    // Color emoji still share one slot.
    assert!(mono_set.contains(&fonts.emoji));
    // A stack at the monospaced weight shares its fonts.
    assert_eq!(fonts.primary(STACK), fonts.primary(FontKind::Mono));
    assert_eq!(fonts.resolve(STACK, false, '中').0, mono);

    // At the interface weight nothing is copied.
    let fonts = fonts_with(&[], &[], &[], (500, 500, 500));
    assert_eq!(fonts.fallback_sets.len(), 1);
    assert_eq!(
        fonts.placed.iter().filter(|(_, shift, _)| *shift != 100).count(),
        0
    );
}

#[test]
fn italic_text_falls_back_to_the_regular_face() {
    let mut fonts = defaults();
    // The italic with one, the upright without; either draws.
    let (slot, glyph) = fonts.resolve(FontKind::Mono, true, 'a');
    assert!(fonts.is_italic_slot(slot) || slot == fonts.primary(FontKind::Mono));
    assert_ne!(glyph, 0);
    // Characters the italic lacks fall back as upright ones do; nothing to compare on systems
    // without Chinese fonts.
    let regular = fonts.resolve(FontKind::Mono, false, '中');
    if regular.1 != 0 {
        assert_eq!(fonts.resolve(FontKind::Mono, true, '中'), regular);
    }
}

/// A version 1 OS/2 table lacks x-height and cap height, so they are measured from outlines.
#[test]
fn fonts_without_stated_heights_measure_their_letters() {
    let fonts = defaults();
    let face = fonts.primary_face(FontKind::Mono).unwrap();
    let font = face.font();
    let stated = crate::text::glyphs::heights(font, 100.0);

    // A copy of the font with the OS/2 version set to 1.
    let skrifa::font::Source::Blob(file) = font.source() else {
        panic!("fonts are read from files");
    };
    let os2 = font.tables().os2_data().expect("the font has an OS/2 table");
    let at = os2.as_ptr() as usize - file.as_ptr() as usize;
    let mut data = file.to_vec();
    data[at..at + 2].copy_from_slice(&1u16.to_be_bytes());
    let data = shared(data);
    let name = postscript_name(font);
    let old = face::fonts(&data).map(|(_, old)| old).find(|old| postscript_name(old) == name);
    let old = face::instance(&old.expect("the copy has the font"), &face.coords);
    assert!(old.metrics().x_height.is_none_or(|h| h.to_f32() == 0.0));

    let measured = crate::text::glyphs::heights(&old, 100.0);
    // Outlines include overshoot, a few percent off the declared values.
    assert!(
        (measured.0 - stated.0).abs() < 4.0,
        "{measured:?} {stated:?}"
    );
    assert!(
        (measured.1 - stated.1).abs() < 4.0,
        "{measured:?} {stated:?}"
    );
    assert!(measured.0 > 30.0 && measured.1 > measured.0, "{measured:?}");
}

/// A name that is not found must not let a fontconfig fallback take the next one's place.
#[cfg(target_os = "linux")]
#[test]
fn a_missing_font_does_not_take_the_place_of_the_next_one() {
    use crate::text::fontconfig::test_fonts::{self, Isolated};

    let Some(isolated) = Isolated::new() else {
        return;
    };
    let specs = [
        FontSpec::Name("Cpui Missing 7f3a".into()),
        FontSpec::Name(test_fonts::DEFAULT.into()),
    ];
    let files = resolve_list(&specs);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, isolated.regular(test_fonts::DEFAULT));
}

/// The CJK fallback slot skips fonts without Han characters that fontconfig ranks first.
#[cfg(target_os = "linux")]
#[test]
fn the_cjk_slot_skips_fonts_without_chinese() {
    let query = "sans-serif:lang=zh-cn";
    let covers = |file: &FontFile| Face::open(file).is_some_and(|face| face.glyph('中') != 0);
    let sorted = fontconfig::sorted(query);
    let Some(chinese) = sorted.iter().find(|file| covers(file)) else {
        return;
    };
    let latin = sorted.iter().find(|file| Face::open(file).is_some() && !covers(file));
    let Some(latin) = latin else {
        return;
    };

    // A font without Han comes first; the later one is chosen.
    let choices = Choices {
        query: None,
        files: vec![latin.clone(), chinese.clone()],
        probe: Some('中'),
    };
    let (face, _) = choices.open(0).unwrap();
    assert_ne!(face.glyph('中'), 0);

    // The same for query results, whatever fontconfig ranks first.
    let choices = Choices {
        query: Some(query.to_owned()),
        files: Vec::new(),
        probe: Some('中'),
    };
    assert_ne!(choices.open(0).unwrap().0.glyph('中'), 0);

    // If none has it, the first that opens is used.
    let choices = Choices {
        query: None,
        files: vec![latin.clone()],
        probe: Some('中'),
    };
    assert!(choices.open(0).is_some());
}

/// The default Linux fonts draw Chinese when a Chinese font is installed.
#[cfg(target_os = "linux")]
#[test]
fn chinese_text_finds_a_font_on_linux() {
    let files = fontconfig::files().unwrap_or_default();
    let has_chinese = files.iter().any(|path| {
        Face::open(&FontFile::first(path.clone())).is_some_and(|face| face.glyph('中') != 0)
    });
    if !has_chinese {
        return;
    }
    let mut fonts = defaults();
    for kind in [FontKind::Ui, FontKind::Mono] {
        let (_, glyph) = fonts.resolve(kind, false, '中');
        assert_ne!(glyph, 0, "{kind:?}");
    }
}

/// Later listed fonts precede the interface and platform fallbacks, unopenable ones are skipped,
/// and a stack shares the monospaced list while interface text does not use it.
#[cfg(target_os = "macos")]
#[test]
fn font_lists_fall_back_in_order() {
    let path = |p: &str| FontSpec::Path(p.into());
    let mono = [
        path("/System/Library/Fonts/Monaco.ttf"),
        path("/nonexistent/font.ttf"),
        path("/System/Library/Fonts/Hiragino Sans GB.ttc"),
    ];
    let mut fonts = fonts_with(&mono, &[], &[], (400, 400, 400));
    let primary = fonts.primary(FontKind::Mono);
    assert_eq!(fonts.resolve(FontKind::Mono, false, 'a').0, primary);
    let (slot, glyph) = fonts.resolve(FontKind::Mono, false, '中');
    assert_ne!(glyph, 0);
    // The listed font, which comes before the platform fallbacks in the chain.
    let chain = &fonts.families[MONO_FAMILY].chain;
    assert_eq!(chain[..2], [primary, slot], "{chain:?}");
    assert!(!fallbacks(&mut fonts, FontKind::Mono).contains(&slot));
    assert_eq!(fonts.resolve(FontKind::Mono, true, '中').0, slot);
    assert_eq!(fonts.resolve(STACK, false, '中').0, slot);
    assert_ne!(fonts.resolve(FontKind::Ui, false, '中').0, slot);

    // The first font that opens becomes primary.
    let mut fonts = fonts_with(&mono[1..], &[], &[], (400, 400, 400));
    let primary = fonts.primary(FontKind::Mono);
    assert_eq!(fonts.resolve(FontKind::Mono, false, '中').0, primary);
}

/// Configured monospaced and interface fonts are each other's fallbacks only as a last resort.
#[cfg(target_os = "macos")]
#[test]
fn a_configured_font_stays_in_its_own_area() {
    let hiragino = FontSpec::Path("/System/Library/Fonts/Hiragino Sans GB.ttc".into());
    let mut builtin = defaults();
    let ui = builtin.resolve(FontKind::Ui, false, '中');
    assert!(
        fallbacks(&mut builtin, FontKind::Ui).contains(&ui.0),
        "{ui:?}"
    );
    let file = |fonts: &Fonts, slot: u8| {
        let placed = fonts.placed.iter().find(|(_, _, at)| *at == slot);
        placed.map(|(file, _, _)| file.path.clone())
    };

    let mut fonts = fonts_with(std::slice::from_ref(&hiragino), &[], &[], (400, 400, 400));
    let primary = fonts.primary(FontKind::Mono);
    assert_eq!(fonts.resolve(FontKind::Mono, false, '中').0, primary);
    assert_eq!(fonts.resolve(STACK, false, '中').0, primary);
    for kind in [FontKind::Ui, FontKind::Math] {
        let (slot, _) = fonts.resolve(kind, false, '中');
        assert_eq!(file(&fonts, slot), None, "{kind:?}");
        assert!(fallbacks(&mut fonts, kind).contains(&slot), "{kind:?}");
    }

    let mut fonts = fonts_with(&[], std::slice::from_ref(&hiragino), &[], (400, 400, 400));
    assert_eq!(fonts.resolve(FontKind::Ui, false, '中').0, UI);
    for kind in [FontKind::Mono, STACK] {
        let (slot, _) = fonts.resolve(kind, false, '中');
        assert!(fallbacks(&mut fonts, kind).contains(&slot), "{kind:?}");
    }

    // Nor at a separate stack weight: it comes only after everything else.
    let fonts = fonts_with(&[], &[hiragino], &[], (400, 400, 300));
    let ui_file = file(&fonts, UI);
    let chain = &fonts.families[FIRST_STACK].chain;
    let (last, rest) = chain.split_last().expect("a chain has its primary");
    assert_eq!(file(&fonts, *last), ui_file);
    assert!(rest.iter().all(|&slot| file(&fonts, slot) != ui_file));
}

#[test]
fn emoji_use_the_color_font_before_symbol_fonts() {
    let mut fonts = defaults();
    let emoji = fonts.emoji;
    assert!(fallbacks(&mut fonts, FontKind::Ui).contains(&emoji));
    fonts.ensure_loaded(emoji);
    // Nothing to compare without a color emoji font.
    let Some(face) = fonts.face(emoji) else {
        return;
    };
    let covered: Vec<(char, u16)> = ['😀', '⭐', '✅', '❌', '⚡', '☕', '✔', 'a']
        .into_iter()
        .map(|c| (c, face.glyph(c)))
        .filter(|&(_, glyph)| glyph != 0)
        .collect();
    for (c, glyph) in covered {
        for kind in [FontKind::Mono, FontKind::Ui, STACK] {
            let found = fonts.resolve(kind, false, c);
            if crate::text::emoji::presentation(c) {
                // The color font wins over earlier fonts that also have the character.
                assert_eq!(found, (emoji, glyph), "{c}");
            } else if c == 'a' {
                assert_ne!(found.0, emoji);
            }
        }
    }
}

/// A generated font as a configured one. Leaked: built-in fonts live as long as the program.
fn generated(bytes: Vec<u8>) -> FontSpec {
    FontSpec::Bytes(bytes.leak())
}

/// The file of the configured color emoji font; `None` when no configured font is one.
fn configured_emoji(fonts: &mut Fonts) -> Option<FontFile> {
    let slot = fonts.configured_emoji?;
    fonts.ensure_loaded(slot);
    match &fonts.slots[usize::from(slot)] {
        Slot::Ready(loaded) => loaded.origin.as_ref().map(|(file, _)| file.clone()),
        _ => None,
    }
}

/// Wherever it is configured, a color emoji font draws the emoji it has in every kind, ahead of
/// the platform's emoji font, and leaves the rest to the fonts that drew them before.
#[test]
fn a_configured_color_emoji_font_draws_its_emoji_in_every_kind() {
    use crate::text::test_font::emoji_font;

    let font = generated(emoji_font("CpuiEmoji", &['a', '⭐', '😀'], true));
    let file = font.resolve().unwrap();
    let (own, none): (&[FontSpec], &[FontSpec]) = (&[font], &[]);
    for (ui, mono, stack) in [(own, none, none), (none, own, none), (none, none, own)] {
        let mut fonts = fonts_with(mono, ui, stack, (400, 500, 600));
        assert_eq!(configured_emoji(&mut fonts), Some(file.clone()));
        let slot = fonts.configured_emoji.unwrap();
        assert!(fonts.is_emoji_slot(slot) && fonts.is_emoji_slot(fonts.emoji));
        assert_eq!(fonts.emoji_face("😀").map(|(found, _)| found), Some(slot));
        for kind in [FontKind::Ui, FontKind::Mono, STACK] {
            for c in ['⭐', '😀'] {
                assert_eq!(fonts.resolve(kind, false, c).0, slot, "{c} in {kind:?}");
                // Color emoji have no weight.
                assert_eq!(fonts.resolve_weighted(kind, 3, false, c).0, slot, "{c}");
            }
            // An emoji it lacks, and text, come from the fonts that have them.
            for c in ['✅', 'a'] {
                assert_ne!(fonts.resolve(kind, false, c).0, slot, "{c} in {kind:?}");
            }
        }
        assert_ne!(fonts.emoji_face("✅").map(|(found, _)| found), Some(slot));
    }
}

/// The first color emoji font is taken, reading the interface fonts, the monospaced ones, then
/// the stacks; one of flags alone counts.
#[test]
fn the_first_configured_color_emoji_font_is_taken() {
    use crate::text::test_font::emoji_font;

    let text = generated(emoji_font("CpuiText", &['a', '😀'], false));
    let flags = generated(emoji_font("CpuiFlags", &['\u{1f1e8}', '\u{1f1e6}'], true));
    let emoji = generated(emoji_font("CpuiLater", &['😀'], true));
    let file = flags.resolve().unwrap();
    let mut fonts = fonts_with(&[flags], &[text], &[emoji], (400, 400, 400));
    assert_eq!(configured_emoji(&mut fonts), Some(file));
    let slot = fonts.configured_emoji.unwrap();
    assert_eq!(fonts.resolve(FontKind::Ui, false, '\u{1f1e8}').0, slot);
    // What the flags font lacks is not looked for in a later color font.
    assert_ne!(fonts.resolve(FontKind::Ui, false, '😀').0, slot);
}

/// A text font is no emoji font, whether it has a glyph for an emoji or color glyphs for text.
#[test]
fn configured_text_fonts_are_not_emoji_fonts() {
    use crate::text::test_font::emoji_font;

    assert_eq!(defaults().configured_emoji, None);
    let missing = [FontSpec::Path("/nonexistent/font.ttf".into())];
    let fonts = fonts_with(&missing, &missing, &missing, (400, 400, 400));
    assert_eq!(fonts.configured_emoji, None);
    let plain = generated(emoji_font("CpuiPlain", &['a', '😀'], false));
    let colored = generated(emoji_font("CpuiColored", &['a', '⭐'], true));
    let mut fonts = fonts_with(&[plain], &[colored], &[], (400, 400, 400));
    assert_eq!(configured_emoji(&mut fonts), None);
    let slot = fonts.configured_emoji.unwrap();
    for c in ['⭐', '😀'] {
        assert_ne!(fonts.resolve(FontKind::Ui, false, c).0, slot, "{c}");
    }
    let platform = fonts.emoji;
    assert!(fonts.emoji_face("😀").is_none_or(|(found, _)| found == platform));
}

#[test]
fn a_family_uses_the_ui_font_when_none_of_its_own_opens() {
    // As monospaced and math text do on a system without such fonts.
    let mut fonts = defaults();
    let missing = FontFile::first("/nonexistent/font.ttf");
    fonts.add_family(&[missing], &(Vec::new(), Vec::new()), 0, true, &[]);
    let kind = FontKind::Custom((fonts.families.len() - 1 - FIRST_STACK) as u8);
    assert_eq!(fonts.resolve(kind, false, 'a').0, UI);
    // Italic takes the interface font's own italic where it has one.
    let (italic, _) = fonts.resolve(kind, true, 'a');
    assert!(
        italic == UI || fonts.italics.contains(&(italic, UI)),
        "{italic}"
    );
    assert_eq!(fonts.primary(kind), UI);
    let ui = fonts.face(UI).unwrap();
    assert!(std::ptr::eq(fonts.primary_face(kind).unwrap(), ui));
    assert_eq!(
        fonts.resolve(kind, false, 'a'),
        fonts.resolve(FontKind::Ui, false, 'a')
    );
}

#[test]
fn sibling_files_share_the_name_up_to_the_first_hyphen() {
    use std::path::Path;

    let prefix = |name: &str| weight::name_prefix(Path::new(name));
    assert_eq!(
        prefix("JetBrainsMono-Regular.ttf").as_deref(),
        Some("jetbrainsmono-")
    );
    // A longer family name in the same directory is not a sibling.
    assert!(!"notosansmono-bold.ttf".starts_with(&prefix("NotoSans-Regular.ttf").unwrap()));
    // Without `-`, three characters: weights of a family often share only the start.
    assert_eq!(prefix("segoeui.ttf").as_deref(), Some("seg"));
    assert!("seguisb.ttf".starts_with(&prefix("segoeui.ttf").unwrap()));
    assert!("msyhbd.ttc".starts_with(&prefix("msyh.ttc").unwrap()));
    assert!("dejavusansmono-bold.ttf".starts_with(&prefix("DejaVuSansMono.ttf").unwrap()));
    assert_eq!(prefix("ab"), None);
}

/// Bold takes a derived slot when the font has a weight axis, a heavier sibling or a heavier
/// system instance; otherwise it keeps the slot and widens strokes.
#[cfg(target_os = "macos")]
#[test]
fn bold_uses_the_weight_the_font_provides() {
    let mut fonts = defaults();
    // Interface Latin comes from SF (axis), Chinese from PingFang (instances up to Semibold 600).
    for (c, gained) in [('A', 300.0), ('中', 200.0)] {
        let (regular, _) = fonts.resolve(FontKind::Ui, false, c);
        let (slot, glyph, style) = fonts.resolve_weighted(FontKind::Ui, 3, false, c);
        assert_eq!(style, 0, "{c}");
        assert_ne!(slot, regular, "{c}");
        assert_ne!(glyph, 0, "{c}");
        assert!(fonts.is_derived_slot(slot), "{c}");
        assert_eq!(fonts.face(slot).unwrap().gained, gained, "{c}");
    }
    let (regular, _) = fonts.resolve(STACK, false, 'A');
    let (slot, _, style) = fonts.resolve_weighted(STACK, 3, false, 'A');
    assert_eq!(style, 0);
    assert_ne!(slot, regular);
    // A derived bold is its own end: it derives nothing more.
    let count = fonts.slots.len();
    assert_eq!(fonts.weighted(slot, 3), None);
    assert_eq!(fonts.slots.len(), count);

    // Monaco has no siblings: bold keeps the slot, even below regular weight.
    let monaco = FontSpec::Path("/System/Library/Fonts/Monaco.ttf".into());
    for weight in [400, 300] {
        let mut fonts = fonts_with(
            std::slice::from_ref(&monaco),
            &[],
            &[],
            (400, weight, weight),
        );
        let (slot, glyph) = fonts.resolve(FontKind::Mono, false, 'A');
        assert_eq!(
            fonts.resolve_weighted(FontKind::Mono, 3, false, 'A'),
            (slot, glyph, 3),
            "{weight}"
        );
    }
}

/// Color emoji keep their slot and are never widened.
#[test]
fn bold_emoji_keep_their_glyph() {
    let mut fonts = defaults();
    let emoji = fonts.resolve(FontKind::Ui, false, '😀');
    if emoji.1 != 0 {
        assert_eq!(
            fonts.resolve_weighted(FontKind::Ui, 3, false, '😀'),
            (emoji.0, emoji.1, 0)
        );
    }
}

/// `PingFang` has no axis to follow: the weight setting takes a named instance.
#[cfg(target_os = "macos")]
#[test]
fn system_outlined_fonts_follow_the_weight_with_named_instances() {
    let mut fonts = fonts_with(&[], &[], &[], (600, 600, 600));
    let (slot, _) = fonts.resolve(FontKind::Ui, false, '中');
    let face = fonts.face(slot).unwrap();
    if face.system.is_none() {
        return;
    }
    assert_eq!((face.gained, face.embolden), (200.0, 0.0));
}

/// On Linux a font without a weight axis takes the bold file beside it; skipped without
/// `DejaVuSansMono.ttf`.
#[cfg(target_os = "linux")]
#[test]
fn bold_uses_the_bold_file_next_to_the_regular_one() {
    let dir = std::path::Path::new("/usr/share/fonts/truetype/dejavu");
    let regular = dir.join("DejaVuSansMono.ttf");
    if !regular.is_file() || !dir.join("DejaVuSansMono-Bold.ttf").is_file() {
        return;
    }
    let mut fonts = fonts_with(&[FontSpec::Path(regular)], &[], &[], (400, 400, 400));
    let (regular, _) = fonts.resolve(FontKind::Mono, false, 'A');
    let (slot, _, style) = fonts.resolve_weighted(FontKind::Mono, 3, false, 'A');
    assert_eq!(style, 0);
    assert_ne!(slot, regular);
    let face = fonts.face(slot).unwrap();
    assert_eq!((face.gained, face.embolden), (300.0, 0.0));
}

/// Without configured monospaced fonts, characters the primary lacks (Nerd Font icons) follow
/// the chain fontconfig has for `monospace`, in a monospaced stack at another weight too.
#[cfg(target_os = "linux")]
#[test]
fn the_default_monospace_font_falls_back_in_the_configured_order() {
    use crate::text::fontconfig::test_fonts::{self, CHAIN_SYMBOL, Isolated};
    let Some(isolated) = Isolated::new() else {
        return;
    };
    let file_of = |fonts: &Fonts, slot: u8| match &fonts.slots[usize::from(slot)] {
        Slot::Ready(loaded) => loaded.origin.as_ref().map(|(file, _)| file.path.clone()),
        _ => None,
    };
    let next = Some(isolated.regular(test_fonts::CHAIN_NEXT));
    for stack_weight in [400, 700] {
        let mut fonts = fonts_with(&[], &[], &[], (400, 400, stack_weight));
        for kind in [FontKind::Mono, STACK] {
            let (slot, glyph) = fonts.resolve(kind, false, CHAIN_SYMBOL);
            assert_ne!(glyph, 0, "{kind:?}");
            assert_eq!(file_of(&fonts, slot), next, "{kind:?} {stack_weight}");
        }
    }
}

/// Configured fonts that are all missing fall back to the defaults without an error.
#[test]
fn missing_configured_fonts_are_no_error() {
    let missing = FontSpec::Path("/nonexistent/font.ttf".into());
    let mut set = FontSet {
        ui: vec![missing.clone()],
        mono: vec![missing.clone()],
        ..FontSet::default()
    };
    let terminal = set.add(FontStack::monospaced(vec![missing.clone()]));
    let body = set.add(FontStack::proportional(vec![missing]));
    let mut fonts = Fonts::load(&set).expect("the defaults load");
    for kind in [FontKind::Ui, FontKind::Mono, terminal, body] {
        assert_ne!(fonts.resolve(kind, false, 'a').1, 0, "{kind:?}");
    }
}

/// A character only the other kind's configured font has still shows: that font comes after
/// the platform's, which a browser lacks altogether.
#[test]
fn a_configured_font_is_the_other_kinds_last_resort() {
    const INTER: &[u8] = include_bytes!("../../../../../assets/fonts/Inter-Regular.ttf");
    const MONO: &[u8] = include_bytes!("../../../../../assets/fonts/GeistMono-Regular.ttf");
    let set = FontSet {
        ui: vec![FontSpec::Bytes(INTER)],
        mono: vec![FontSpec::Bytes(MONO)],
        ..FontSet::default()
    };
    let fonts = Fonts::load(&set).expect("the fonts are built in");
    let chain = &fonts.families[MONO_FAMILY].chain;
    assert_eq!(chain.first(), Some(&fonts.primary(FontKind::Mono)));
    assert_eq!(chain.last(), Some(&fonts.primary(FontKind::Ui)));
}

/// Scripts outside the fixed fallback fonts come from whichever installed font the system
/// names for them, at both kinds; a character nothing has stays the missing glyph.
#[cfg(target_os = "macos")]
#[test]
fn the_system_names_a_font_for_scripts_the_fallbacks_lack() {
    let samples = [
        ("Thai", 'ก'),
        ("Thai mark", '\u{0e35}'),
        ("Lao", 'ສ'),
        ("Mongolian", 'ᠮ'),
        ("Syriac", 'ܐ'),
        ("Thaana", 'ދ'),
        ("Armenian", 'ա'),
        ("Devanagari", 'क'),
        ("Bengali", 'ক'),
        ("Gurmukhi", 'ਕ'),
        ("Gujarati", 'ક'),
        ("Oriya", 'କ'),
        ("Tamil", 'க'),
        ("Telugu", 'క'),
        ("Kannada", 'ಕ'),
        ("Malayalam", 'ക'),
        ("Sinhala", 'ක'),
        ("Khmer", 'ក'),
        ("Myanmar", 'က'),
        ("Tibetan", 'ཀ'),
        ("Ethiopic", 'አ'),
        ("Cherokee", 'Ꭰ'),
    ];
    let mut fonts = defaults();
    for kind in [FontKind::Ui, FontKind::Mono] {
        let blank: Vec<&str> = samples
            .iter()
            .filter(|&&(_, c)| fonts.resolve(kind, false, c).1 == 0)
            .map(|&(name, _)| name)
            .collect();
        assert!(blank.is_empty(), "{kind:?}: {blank:?}");
    }
    // Bold keeps the font found, widened or at its own weight.
    let (slot, glyph, _) = fonts.resolve_weighted(FontKind::Ui, 3, false, 'ก');
    assert!(glyph != 0 && fonts.face(slot).is_some());
}

/// Thai takes the system's font, whose own tables place its marks, `morx` alone included.
#[cfg(target_os = "macos")]
#[test]
fn thai_marks_are_placed_by_the_font() {
    use crate::Renderer;
    let renderer = Renderer::offscreen(10.0, 10.0, 1.0, crate::Color::hex(0xffffff)).unwrap();
    let mut cache = renderer.fonts.0.borrow_mut();
    // A tone mark over a vowel over a consonant.
    let text = "ที่";
    let line = cache.line(
        FontKind::Ui,
        crate::text::FontStyle::default(),
        40.0,
        text,
        None,
    );
    let plain: Vec<(u8, u16)> =
        text.chars().map(|c| cache.fonts.resolve(FontKind::Ui, false, c)).collect();
    let shaped: Vec<(u8, u16)> = line.glyphs.iter().map(|g| (g.slot, g.id)).collect();
    assert!(
        shaped.iter().all(|&(slot, _)| slot == plain[0].0),
        "{shaped:?}"
    );
    // Composed or substituted: not the glyphs each character maps to.
    assert_ne!(shaped, plain);
    assert_eq!(line.clusters.len(), 1);
}

#[test]
fn a_font_already_open_serves_a_character_before_the_system_is_asked() {
    let mut fonts = defaults();
    // The interface font stands in for a fallback the system opened for an earlier character.
    let (file, shift, slot) = fonts.placed[0].clone();
    fonts.system.push((file, shift, slot));
    let glyph = fonts.face(slot).expect("opened").glyph('A');
    assert_ne!(glyph, 0);
    let asked = SYSTEM_LOOKUPS.with(std::cell::Cell::get);
    assert_eq!(fonts.system_font_for(shift, 'A'), Some((slot, glyph)));
    assert_eq!(
        SYSTEM_LOOKUPS.with(std::cell::Cell::get),
        asked,
        "no lookup for a face already open"
    );
}
