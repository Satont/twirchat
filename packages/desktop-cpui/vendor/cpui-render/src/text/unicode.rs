//! Unicode properties of characters, for choosing fonts and shaping.

use harfrust::Script;
use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};

/// The script of `c`; Common or Inherited for characters shared by scripts.
pub(crate) fn script(c: char) -> Script {
    harfrust::unicode::script(c as u32)
}

/// Whether text in `script` needs a shaper of its own: its letters join, reorder, compose or stack
/// marks.
pub(crate) fn is_complex(script: Script) -> bool {
    matches!(
        script,
        Script::ADLAM
            | Script::AHOM
            | Script::ARABIC
            | Script::BALINESE
            | Script::BATAK
            | Script::BENGALI
            | Script::BERIA_ERFE
            | Script::BHAIKSUKI
            | Script::BRAHMI
            | Script::BUGINESE
            | Script::BUHID
            | Script::CHAKMA
            | Script::CHAM
            | Script::CHORASMIAN
            | Script::CYPRO_MINOAN
            | Script::DEVANAGARI
            | Script::DIVES_AKURU
            | Script::DOGRA
            | Script::DUPLOYAN
            | Script::EGYPTIAN_HIEROGLYPHS
            | Script::ELYMAIC
            | Script::GARAY
            | Script::GRANTHA
            | Script::GUJARATI
            | Script::GUNJALA_GONDI
            | Script::GURMUKHI
            | Script::GURUNG_KHEMA
            | Script::HANIFI_ROHINGYA
            | Script::HANGUL
            | Script::HANUNOO
            | Script::HEBREW
            | Script::JAVANESE
            | Script::JURCHEN
            | Script::KAITHI
            | Script::KANNADA
            | Script::KAWI
            | Script::KAYAH_LI
            | Script::KHAROSHTHI
            | Script::KHITAN_SMALL_SCRIPT
            | Script::KHMER
            | Script::KHOJKI
            | Script::KHUDAWADI
            | Script::KIRAT_RAI
            | Script::LAO
            | Script::LEPCHA
            | Script::LIMBU
            | Script::MAHAJANI
            | Script::MAKASAR
            | Script::MALAYALAM
            | Script::MANDAIC
            | Script::MANICHAEAN
            | Script::MARCHEN
            | Script::MASARAM_GONDI
            | Script::MEDEFAIDRIN
            | Script::MEETEI_MAYEK
            | Script::MIAO
            | Script::MODI
            | Script::MONGOLIAN
            | Script::MULTANI
            | Script::MYANMAR
            | Script::NAG_MUNDARI
            | Script::NANDINAGARI
            | Script::NEWA
            | Script::NKO
            | Script::NYIAKENG_PUACHUE_HMONG
            | Script::OLD_SOGDIAN
            | Script::OLD_UYGHUR
            | Script::OL_ONAL
            | Script::ORIYA
            | Script::PAHAWH_HMONG
            | Script::PHAGS_PA
            | Script::PROTO_CUNEIFORM
            | Script::PSALTER_PAHLAVI
            | Script::REJANG
            | Script::SAURASHTRA
            | Script::SEAL
            | Script::SHARADA
            | Script::SIDDHAM
            | Script::SIDETIC
            | Script::SINHALA
            | Script::SOGDIAN
            | Script::SOYOMBO
            | Script::SUNDANESE
            | Script::SUNUWAR
            | Script::SYLOTI_NAGRI
            | Script::SYRIAC
            | Script::TAGALOG
            | Script::TAGBANWA
            | Script::TAI_LE
            | Script::TAI_THAM
            | Script::TAI_VIET
            | Script::TAI_YO
            | Script::TAKRI
            | Script::TAMIL
            | Script::TANGSA
            | Script::TELUGU
            | Script::THAI
            | Script::TIBETAN
            | Script::TIFINAGH
            | Script::TIRHUTA
            | Script::TODHRI
            | Script::TOLONG_SIKI
            | Script::TOTO
            | Script::TULU_TIGALARI
            | Script::VITHKUQI
            | Script::WANCHO
            | Script::YEZIDI
            | Script::ZANABAZAR_SQUARE
    )
}

/// Whether `script` belongs to no script of its own: Common or Inherited.
pub(crate) fn is_shared(script: Script) -> bool {
    script == Script::COMMON || script == Script::INHERITED
}

/// Whether `c` attaches to the character before it: a mark, or a format character such as a
/// joiner.
pub(crate) fn attaches(c: char) -> bool {
    matches!(
        c.general_category(),
        GeneralCategory::NonspacingMark
            | GeneralCategory::EnclosingMark
            | GeneralCategory::SpacingMark
            | GeneralCategory::Format
    )
}

/// Whether adjacent letters can be joined by the script's cursive shaping.
pub(super) fn connected(a: char, b: char) -> bool {
    if a.is_ascii() || b.is_ascii() || !a.is_alphabetic() || !b.is_alphabetic() {
        return false;
    }
    // Tatweel has Script=Common but takes part in joined Arabic lettering.
    let script = |c| {
        if c == '\u{0640}' {
            Script::ARABIC
        } else {
            self::script(c)
        }
    };
    let a = script(a);
    matches!(
        a,
        Script::ADLAM
            | Script::ARABIC
            | Script::CHORASMIAN
            | Script::HANIFI_ROHINGYA
            | Script::MANDAIC
            | Script::MANICHAEAN
            | Script::MONGOLIAN
            | Script::NKO
            | Script::OLD_UYGHUR
            | Script::PHAGS_PA
            | Script::PSALTER_PAHLAVI
            | Script::SOGDIAN
            | Script::SYRIAC
    ) && a == script(b)
}

/// Whether `c` is a letter or a decimal digit.
pub(crate) fn is_letter_or_digit(c: char) -> bool {
    matches!(
        c.general_category(),
        GeneralCategory::LowercaseLetter
            | GeneralCategory::ModifierLetter
            | GeneralCategory::OtherLetter
            | GeneralCategory::TitlecaseLetter
            | GeneralCategory::UppercaseLetter
            | GeneralCategory::DecimalNumber
    )
}

/// Whether `c` is in a block of CJK symbols, radicals, kana or compatibility forms.
pub(crate) fn in_cjk_block(c: char) -> bool {
    matches!(
        c as u32,
        // Radicals Supplement, Kangxi Radicals, Ideographic Description Characters.
        0x2E80..=0x2EFF | 0x2F00..=0x2FDF | 0x2FF0..=0x2FFF
            // Symbols and Punctuation, Hiragana, Katakana.
            | 0x3000..=0x30FF
            // Kanbun, Strokes, Enclosed Letters and Months, Compatibility.
            | 0x3190..=0x319F | 0x31C0..=0x31EF | 0x3200..=0x33FF
            // Vertical Forms, Compatibility Forms, Small Form Variants.
            | 0xFE10..=0xFE1F | 0xFE30..=0xFE6F
            // Enclosed Ideographic Supplement.
            | 0x1F200..=0x1F2FF
    )
}
