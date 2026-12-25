use crate::model::{EmoteScalePreference, Language};
use crate::ui::widgets::format_viewer_count;

/// Localized label for an inline emote scale option (`Auto (1x/2x)`, `1x`, `2x`).
#[inline]
pub const fn emote_scale_label(pref: EmoteScalePreference, lang: Language) -> &'static str {
    match pref {
        EmoteScalePreference::Auto => tr(lang, "Auto (1x/2x)", "Авто (1x/2x)"),
        EmoteScalePreference::Scale1x => "1x",
        EmoteScalePreference::Scale2x => "2x",
    }
}

/// Selects the static English or Russian string for `lang` with zero allocation.
#[inline]
pub const fn tr(lang: Language, en: &'static str, ru: &'static str) -> &'static str {
    match lang {
        Language::En => en,
        Language::Ru => ru,
    }
}

/// Selects the Russian Slavic plural form for `count`.
///
/// Rules:
/// - `n % 10 == 1 && n % 100 != 11` -> `one` (1 раздел, 21 раздел)
/// - `2..=4` excluding `12..=14` -> `few` (2 раздела, 4 раздела, 22 раздела)
/// - everything else -> `many` (0 разделов, 5 разделов, 11 разделов, 14 разделов)
#[inline]
pub const fn plural_ru(
    count: usize,
    one: &'static str,
    few: &'static str,
    many: &'static str,
) -> &'static str {
    let mod10 = count % 10;
    let mod100 = count % 100;
    if mod10 == 1 && mod100 != 11 {
        one
    } else if mod10 >= 2 && mod10 <= 4 && !(mod100 >= 12 && mod100 <= 14) {
        few
    } else {
        many
    }
}

/// Selects an English (`one`/`other`) or Russian (`one`/`few`/`many`) plural form.
#[inline]
pub const fn plural(
    lang: Language,
    count: usize,
    en_one: &'static str,
    en_other: &'static str,
    ru_one: &'static str,
    ru_few: &'static str,
    ru_many: &'static str,
) -> &'static str {
    match lang {
        Language::En => {
            if count == 1 {
                en_one
            } else {
                en_other
            }
        }
        Language::Ru => plural_ru(count, ru_one, ru_few, ru_many),
    }
}

/// Maps `Language` to `cpui::Locale`.
pub fn cpui_locale(lang: Language) -> cpui::Locale {
    match lang {
        Language::En => cpui::Locale::en(),
        Language::Ru => cpui::Locale::for_language("ru").unwrap_or_else(cpui::Locale::en),
    }
}

/// Formats the Settings header unsaved status text in English or Russian.
pub fn unsaved_sections_status(lang: Language, count: usize) -> String {
    match lang {
        Language::En => {
            let noun = if count == 1 { "section" } else { "sections" };
            format!("Unsaved changes in {count} {noun}.")
        }
        Language::Ru => {
            let noun = plural_ru(count, "разделе", "разделах", "разделах");
            format!("Несохранённые изменения в {count} {noun}.")
        }
    }
}

/// Formats the Settings leave confirmation prompt body in English or Russian.
pub fn unsaved_leave_prompt(lang: Language, count: usize) -> String {
    match lang {
        Language::En => {
            let noun = if count == 1 { "section" } else { "sections" };
            format!(
                "You have unsaved changes in {count} {noun}. Do you want to save before leaving Settings?"
            )
        }
        Language::Ru => {
            let noun = plural_ru(count, "разделе", "разделах", "разделах");
            format!(
                "Есть несохранённые изменения в {count} {noun}. Сохраните их перед выходом, отмените или останьтесь в настройках."
            )
        }
    }
}

/// Formats live viewer count badge in `PaneHeader` (`14.3K live` / `14.3K на стриме`).
pub fn live_viewers_badge(lang: Language, viewers: u64) -> String {
    let formatted = format_viewer_count(viewers);
    match lang {
        Language::En => format!("{formatted} live"),
        Language::Ru => format!("{formatted} на стриме"),
    }
}

/// Formats the paused chat resume pill (`Resume live chat` / `Вернуться к эфиру`).
pub fn resume_live_pill(lang: Language, missed: usize) -> String {
    match lang {
        Language::En => {
            if missed > 0 {
                format!("Resume live chat · {missed} new")
            } else {
                "Resume live chat".to_string()
            }
        }
        Language::Ru => {
            if missed > 0 {
                format!("Вернуться к эфиру · {missed} новых")
            } else {
                "Вернуться к эфиру".to_string()
            }
        }
    }
}

/// Formats the combined feed header title (`Combined feed (3)` / `Общая лента (3)`).
pub fn combined_feed_title(lang: Language, count: usize) -> String {
    match lang {
        Language::En => format!("Combined feed ({count})"),
        Language::Ru => format!("Общая лента ({count})"),
    }
}

/// Formats the in-pane search match counter.
pub fn search_matches_count(lang: Language, count: usize) -> String {
    match lang {
        Language::En => {
            let noun = if count == 1 { "match" } else { "matches" };
            format!("{count} {noun}")
        }
        Language::Ru => {
            let noun = plural_ru(count, "совпадение", "совпадения", "совпадений");
            format!("{count} {noun}")
        }
    }
}

/// Formats the font picker count label.
pub fn fonts_count_label(lang: Language, count: usize) -> String {
    match lang {
        Language::En => {
            let noun = if count == 1 { "font" } else { "fonts" };
            format!("{count} {noun}")
        }
        Language::Ru => {
            let noun = plural_ru(count, "шрифт", "шрифта", "шрифтов");
            format!("{count} {noun}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tr_selects_english_and_russian() {
        assert_eq!(tr(Language::En, "Settings", "Настройки"), "Settings");
        assert_eq!(tr(Language::Ru, "Settings", "Настройки"), "Настройки");
    }

    #[test]
    fn plural_ru_follows_slavic_rules() {
        assert_eq!(plural_ru(0, "раздел", "раздела", "разделов"), "разделов");
        assert_eq!(plural_ru(1, "раздел", "раздела", "разделов"), "раздел");
        assert_eq!(plural_ru(2, "раздел", "раздела", "разделов"), "раздела");
        assert_eq!(plural_ru(4, "раздел", "раздела", "разделов"), "раздела");
        assert_eq!(plural_ru(5, "раздел", "раздела", "разделов"), "разделов");
        assert_eq!(plural_ru(11, "раздел", "раздела", "разделов"), "разделов");
        assert_eq!(plural_ru(12, "раздел", "раздела", "разделов"), "разделов");
        assert_eq!(plural_ru(14, "раздел", "раздела", "разделов"), "разделов");
        assert_eq!(plural_ru(21, "раздел", "раздела", "разделов"), "раздел");
        assert_eq!(plural_ru(22, "раздел", "раздела", "разделов"), "раздела");
        assert_eq!(plural_ru(25, "раздел", "раздела", "разделов"), "разделов");
        assert_eq!(plural_ru(111, "раздел", "раздела", "разделов"), "разделов");
        assert_eq!(plural_ru(121, "раздел", "раздела", "разделов"), "раздел");
    }

    #[test]
    fn formatters_render_bilingual_strings() {
        assert_eq!(
            unsaved_sections_status(Language::En, 1),
            "Unsaved changes in 1 section."
        );
        assert_eq!(
            unsaved_sections_status(Language::En, 3),
            "Unsaved changes in 3 sections."
        );
        assert_eq!(
            unsaved_sections_status(Language::Ru, 1),
            "Несохранённые изменения в 1 разделе."
        );
        assert_eq!(
            unsaved_sections_status(Language::Ru, 3),
            "Несохранённые изменения в 3 разделах."
        );
        assert_eq!(live_viewers_badge(Language::En, 14_320), "14.3K live");
        assert_eq!(live_viewers_badge(Language::Ru, 14_320), "14.3K на стриме");
        assert_eq!(resume_live_pill(Language::En, 0), "Resume live chat");
        assert_eq!(
            resume_live_pill(Language::Ru, 5),
            "Вернуться к эфиру · 5 новых"
        );
        assert_eq!(cpui_locale(Language::En), cpui::Locale::en());
        assert_eq!(
            cpui_locale(Language::Ru),
            cpui::Locale::for_language("ru").unwrap_or_else(cpui::Locale::en)
        );
        assert_eq!(
            emote_scale_label(EmoteScalePreference::Auto, Language::En),
            "Auto (1x/2x)"
        );
        assert_eq!(
            emote_scale_label(EmoteScalePreference::Auto, Language::Ru),
            "Авто (1x/2x)"
        );
        assert_eq!(
            emote_scale_label(EmoteScalePreference::Scale1x, Language::En),
            "1x"
        );
        assert_eq!(
            emote_scale_label(EmoteScalePreference::Scale2x, Language::Ru),
            "2x"
        );
    }
}
