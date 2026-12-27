use cpui::{Color, CursorIcon, Key, Ui};
use uuid::Uuid;

use crate::assets::{UiIcon, donation_brand_bitmap};
use crate::i18n::{emote_scale_label, tr};
use crate::integrations::{DonationProvider, build_overlay_url};
use crate::model::{
    ActionBinding, ActionCategory, ActionKind, ChannelTranslationOverride, CustomCommand,
    DEFAULT_WARN_REASON, EmoteProvider, EmoteScalePreference, Language, MAX_MODERATION_BUTTONS,
    ModerationButtonConfig, OutgoingTranslationMode, OverlayAnimation, OverlayPosition, Platform,
    StreamerMode, TranslationProvider, default_moderation_buttons,
};
use crate::runtime::AppRuntime;
use crate::ui::settings::{
    LegacyHotkeyField, SettingsUiState, format_captured_shortcut, settings_row,
    settings_section_card_with_desc, settings_small_input,
};
use crate::ui::widgets::{
    ActionButtonVariant, action_button, color_picker_widget, form_input, hairline_h, slider_bar,
    switch_toggle, toggle_group,
};

const LANGUAGE_SUGGESTIONS: &[(&str, &str)] = &[
    ("auto", "Auto-detect"),
    ("en", "English"),
    ("ru", "Russian"),
    ("es", "Spanish"),
    ("de", "German"),
    ("fr", "French"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("zh-CN", "Chinese (Simplified)"),
    ("pt", "Portuguese"),
    ("uk", "Ukrainian"),
    ("pl", "Polish"),
    ("it", "Italian"),
    ("tr", "Turkish"),
];

const OVERLAY_BG_PRESETS: &[&str] = &[
    "transparent",
    "#00000080",
    "#17161ccc",
    "#0e0e10e6",
    "#18181b",
    "#ffffffcc",
];

const OVERLAY_TEXT_PRESETS: &[&str] = &[
    "#ffffff", "#ecebf1", "#000000", "#a78bfa", "#22c55e", "#f59e0b",
];

fn emote_provider_label(p: EmoteProvider) -> &'static str {
    match p {
        EmoteProvider::Twitch => "Twitch",
        EmoteProvider::SevenTv => "7TV",
        EmoteProvider::Bttv => "BetterTTV",
        EmoteProvider::Ffz => "FrankerFaceZ",
    }
}

// ============================================================
// Category 4: Emotes
// ============================================================

pub fn render_emotes_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    dirty: bool,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let mut clear_favs = false;
    let draft = settings_ui.ensure_draft(&runtime.prefs);
    let lang = draft.app_settings.language;
    let em = &mut draft.emote_preferences;
    let emote_scale = &mut draft.app_settings.emote_scale;

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Smile),
        tr(lang, "Emotes & Cosmetics", "Эмоуты и косметика"),
        None,
        lang,
        dirty,
        narrow,
        |ui, _| {
            // Provider precedence & enable switches
            ui.column().w_fill().gap(6).children(|ui| {
                ui.text(tr(
                    lang,
                    "Provider precedence & availability",
                    "Приоритет и доступность провайдеров",
                ))
                .text_size(13)
                .font_semibold()
                .text_color(theme.text);
                ui.text(tr(
                    lang,
                    "Higher providers take priority when two providers share an emote name.",
                    "Провайдеры выше имеют приоритет при совпадении названий эмоутов.",
                ))
                .text_size(11)
                .text_color(theme.text2);

                let mut swap: Option<(usize, usize)> = None;
                let len = em.precedence.len();
                for (idx, &prov) in em.precedence.iter().enumerate() {
                    let mut enabled = em.enabled.get(&prov).copied().unwrap_or(true);
                    ui.row()
                        .w_fill()
                        .px(12)
                        .py(8)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.text(format!("{}.", idx + 1))
                                    .text_size(12)
                                    .font_bold()
                                    .text_color(theme.text2);
                                ui.text(emote_provider_label(prov))
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(theme.text);
                            });
                            ui.row().gap(6).items_center().children(|ui| {
                                if idx > 0
                                    && action_button(
                                        ui,
                                        &theme,
                                        tr(lang, "Up", "Выше"),
                                        ActionButtonVariant::Ghost,
                                        false,
                                    )
                                    .clicked()
                                {
                                    swap = Some((idx, idx - 1));
                                }
                                if idx + 1 < len
                                    && action_button(
                                        ui,
                                        &theme,
                                        tr(lang, "Down", "Ниже"),
                                        ActionButtonVariant::Ghost,
                                        false,
                                    )
                                    .clicked()
                                {
                                    swap = Some((idx, idx + 1));
                                }
                                if switch_toggle(ui, &theme, &mut enabled, true) {
                                    em.enabled.insert(prov, enabled);
                                }
                            });
                        });
                }
                if let Some((a, b)) = swap {
                    em.precedence.swap(a, b);
                }
            });

            hairline_h(ui, theme.border);

            // Per-provider inline emote resolution (Auto 1x/2x, 1x, 2x)
            ui.column().w_fill().gap(4).children(|ui| {
                ui.text(tr(
                    lang,
                    "Inline emote resolution",
                    "Качество эмоутов в чате",
                ))
                .text_size(13)
                .font_semibold()
                .text_color(theme.text);
                ui.text(tr(
                    lang,
                    "Choose 1x, 2x, or Auto (1x on 1x displays, 2x on HiDPI or larger chat sizes) per provider. Hover tooltips lazy-load 4x.",
                    "Выберите 1x, 2x или Авто (1x на обычных экранах, 2x на HiDPI или при крупном шрифте) отдельно для каждого провайдера. При наведении подгружается 4x.",
                ))
                .text_size(11)
                .text_color(theme.text2);

                let scale_options = [
                    (
                        EmoteScalePreference::Auto,
                        emote_scale_label(EmoteScalePreference::Auto, lang),
                    ),
                    (
                        EmoteScalePreference::Scale1x,
                        emote_scale_label(EmoteScalePreference::Scale1x, lang),
                    ),
                    (
                        EmoteScalePreference::Scale2x,
                        emote_scale_label(EmoteScalePreference::Scale2x, lang),
                    ),
                ];

                for (idx, prov) in EmoteProvider::ALL.into_iter().enumerate() {
                    settings_row(
                        ui,
                        &theme,
                        emote_provider_label(prov),
                        None,
                        narrow,
                        |ui| {
                            toggle_group(
                                ui,
                                &theme,
                                emote_scale.for_provider_mut(prov),
                                &scale_options,
                            );
                        },
                    );
                    if idx + 1 < EmoteProvider::ALL.len() {
                        hairline_h(ui, theme.divider);
                    }
                }
            });

            hairline_h(ui, theme.border);

            // 6 behavior switches
            for (label, hint, flag) in [
                (
                    tr(lang, "Zero-width emotes", "Эмоуты нулевой ширины"),
                    tr(
                        lang,
                        "Layer zero-width overlay emotes on top of the previous emote",
                        "Накладывать zero-width эмоуты поверх предыдущего эмоута",
                    ),
                    &mut em.zero_width,
                ),
                (
                    tr(lang, "Emote modifiers", "Модификаторы эмоутов"),
                    tr(
                        lang,
                        "Apply wide, flip, rotate, rainbow and modifier effects",
                        "Применять эффекты растягивания, отражения, поворота и другие модификаторы",
                    ),
                    &mut em.modifiers,
                ),
                (
                    tr(lang, "Personal emote sets", "Персональные наборы эмоутов"),
                    tr(
                        lang,
                        "Render 7TV/BTTV/FFZ personal user emotes in chat",
                        "Отображать персональные эмоуты пользователей 7TV/BTTV/FFZ в чате",
                    ),
                    &mut em.personal,
                ),
                (
                    tr(lang, "Provider badges", "Значки провайдеров"),
                    tr(
                        lang,
                        "Show 7TV, BetterTTV, and FrankerFaceZ user badges",
                        "Показывать значки пользователей 7TV, BetterTTV и FrankerFaceZ",
                    ),
                    &mut em.badges,
                ),
                (
                    tr(lang, "7TV name paints", "Краски ников 7TV"),
                    tr(
                        lang,
                        "Render 7TV gradient and drop-shadow username paints",
                        "Отображать градиентные краски и тени ников 7TV",
                    ),
                    &mut em.paints,
                ),
                (
                    tr(
                        lang,
                        "Emoji shortcode completion",
                        "Автодополнение эмодзи по шорткодам",
                    ),
                    tr(
                        lang,
                        "Suggest Unicode emojis when typing :shortcodes: in composer",
                        "Предлагать Unicode-эмодзи при вводе :коротких_имён: в поле ввода",
                    ),
                    &mut em.emoji_completion,
                ),
            ] {
                settings_row(ui, &theme, label, Some(hint), narrow, |ui| {
                    switch_toggle(ui, &theme, flag, false);
                });
                hairline_h(ui, theme.border);
            }

            // 5 community badge provider switches
            ui.text(tr(
                lang,
                "Community badge providers",
                "Провайдеры значков сообщества",
            ))
            .text_size(13)
            .font_semibold()
            .text_color(theme.text);
            for (label, flag) in [
                (
                    tr(lang, "FFZ:AP badges", "Значки FFZ:AP"),
                    &mut em.community_badges.ffzap,
                ),
                (
                    tr(lang, "DankChat badges", "Значки DankChat"),
                    &mut em.community_badges.dankchat,
                ),
                (
                    tr(lang, "Chatsen badges", "Значки Chatsen"),
                    &mut em.community_badges.chatsen,
                ),
                (
                    tr(lang, "Homies Custom badges", "Значки Homies Custom"),
                    &mut em.community_badges.homies,
                ),
                (
                    tr(lang, "Twir badges", "Значки Twir"),
                    &mut em.community_badges.twir,
                ),
            ] {
                settings_row(ui, &theme, label, None, narrow, |ui| {
                    switch_toggle(ui, &theme, flag, true);
                });
            }

            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(lang, "Send 7TV presence", "Отправлять присутствие в 7TV"),
                Some(tr(
                    lang,
                    "Share active channel presence with 7TV so others see your cosmetics",
                    "Сообщать 7TV активный канал, чтобы другие видели вашу косметику",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut em.send_presence, false);
                },
            );
            hairline_h(ui, theme.border);
            let fav_count = em.favorites.len();
            let fav_hint = match lang {
                Language::En => format!("{fav_count} saved favorite emotes"),
                Language::Ru => format!("Сохранено избранных эмоутов: {fav_count}"),
            };
            settings_row(
                ui,
                &theme,
                tr(lang, "Favorite emotes", "Избранные эмоуты"),
                Some(&fav_hint),
                narrow,
                |ui| {
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Clear favorites", "Очистить избранное"),
                        ActionButtonVariant::Danger,
                        fav_count == 0,
                    )
                    .clicked()
                        && fav_count > 0
                    {
                        em.favorites.clear();
                        clear_favs = true;
                    }
                },
            );
        },
    );

    if clear_favs {
        runtime.clear_favorite_emotes();
    }
}

// ============================================================
// Category 5: Privacy (Streamer Mode + 9 granular switches)
// ============================================================

pub fn render_privacy_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    dirty: bool,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let obs_streaming = runtime
        .obs_snapshot
        .as_ref()
        .is_some_and(|s| s.connected && s.stream.active);
    let draft = settings_ui.ensure_draft(&runtime.prefs);
    let lang = draft.app_settings.language;
    let sm = &mut draft.streamer_mode;
    let active_now = match sm.mode {
        StreamerMode::On => true,
        StreamerMode::Off => false,
        StreamerMode::Auto => obs_streaming,
    };

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Lock),
        tr(
            lang,
            "Streamer Mode & Privacy",
            "Режим стримера и приватность",
        ),
        None,
        lang,
        dirty,
        narrow,
        |ui, _| {
            // Status banner
            ui.row()
                .w_fill()
                .p(10)
                .gap(8)
                .rounded(8)
                .bg(if active_now {
                    theme.semantic.error.alpha(0.14)
                } else {
                    theme.surface2
                })
                .border(
                    1,
                    if active_now {
                        theme.semantic.error.alpha(0.35)
                    } else {
                        theme.border
                    },
                )
                .items_center()
                .children(|ui| {
                    ui.row().size(8, 8).rounded_full().bg(if active_now {
                        theme.semantic.error
                    } else {
                        theme.text2
                    });
                    ui.text(if active_now {
                        tr(
                            lang,
                            "Streamer Mode is currently ACTIVE",
                            "Режим стримера сейчас АКТИВЕН",
                        )
                    } else {
                        tr(
                            lang,
                            "Streamer Mode is currently inactive",
                            "Режим стримера сейчас неактивен",
                        )
                    })
                    .text_size(12)
                    .font_semibold()
                    .text_color(if active_now {
                        theme.danger_text
                    } else {
                        theme.text2
                    });
                });

            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Streamer mode activation",
                    "Включение режима стримера",
                ),
                Some(tr(
                    lang,
                    "Auto activates automatically when OBS Remote is live",
                    "В режиме «Авто» включается автоматически при активном стриме в OBS Remote",
                )),
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut sm.mode,
                        &[
                            (StreamerMode::Auto, tr(lang, "Auto", "Авто")),
                            (StreamerMode::On, tr(lang, "On", "Вкл")),
                            (StreamerMode::Off, tr(lang, "Off", "Выкл")),
                        ],
                    );
                },
            );
            hairline_h(ui, theme.border);

            for (label, flag) in [
                (
                    tr(
                        lang,
                        "Hide user card avatars & banners",
                        "Скрывать аватары и баннеры в карточке пользователя",
                    ),
                    &mut sm.hide_usercard_avatars,
                ),
                (
                    tr(
                        lang,
                        "Hide link thumbnails & image previews",
                        "Скрывать превью ссылок и изображений",
                    ),
                    &mut sm.hide_link_thumbnails,
                ),
                (
                    tr(
                        lang,
                        "Hide moderation actions & logs",
                        "Скрывать действия и логи модерации",
                    ),
                    &mut sm.hide_mod_actions,
                ),
                (
                    tr(
                        lang,
                        "Hide restricted / suspicious user messages",
                        "Скрывать сообщения ограниченных и подозрительных пользователей",
                    ),
                    &mut sm.hide_restricted_users,
                ),
                (
                    tr(
                        lang,
                        "Mute mention & highlight sounds",
                        "Заглушать звуки упоминаний и подсветок",
                    ),
                    &mut sm.mute_mentions,
                ),
                (
                    tr(
                        lang,
                        "Suppress inline whispers",
                        "Скрывать встроенные шёпоты",
                    ),
                    &mut sm.suppress_inline_whispers,
                ),
                (
                    tr(
                        lang,
                        "Hide blocked term text",
                        "Скрывать текст заблокированных слов",
                    ),
                    &mut sm.hide_blocked_term_text,
                ),
                (
                    tr(
                        lang,
                        "Hide viewer count & stream duration",
                        "Скрывать число зрителей и длительность стрима",
                    ),
                    &mut sm.hide_viewer_count_and_duration,
                ),
                (
                    tr(
                        lang,
                        "Suppress live notifications",
                        "Отключить уведомления о начале эфира",
                    ),
                    &mut sm.suppress_live_notifications,
                ),
            ] {
                settings_row(ui, &theme, label, None, narrow, |ui| {
                    switch_toggle(ui, &theme, flag, false);
                });
                hairline_h(ui, theme.border);
            }
        },
    );
}

// ============================================================
// Category 6: Translation
// ============================================================

pub fn render_translation_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    dirty: bool,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let draft_provider = settings_ui
        .ensure_draft(&runtime.prefs)
        .translation
        .provider;
    let has_key = runtime.has_translation_api_key(draft_provider);

    let mut paste_api_key = false;
    let mut remove_api_key = false;

    let draft = settings_ui.draft.as_mut().expect("draft ready");
    let lang = draft.app_settings.language;
    let trans = &mut draft.translation;

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Globe),
        tr(lang, "Translation", "Перевод"),
        None,
        lang,
        dirty,
        narrow,
        |ui, _| {
            settings_row(
                ui,
                &theme,
                tr(lang, "Translation provider", "Провайдер перевода"),
                Some(tr(
                    lang,
                    "Select a free or API-keyed translation backend",
                    "Выберите бесплатный сервис или провайдер с API-ключом",
                )),
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut trans.provider,
                        &[
                            (TranslationProvider::GoogleFree, "Google"),
                            (TranslationProvider::MicrosoftFree, "Microsoft"),
                            (TranslationProvider::Deepl, "DeepL"),
                            (TranslationProvider::Libretranslate, "Libre"),
                            (TranslationProvider::GoogleCloud, "GCloud"),
                            (TranslationProvider::Azure, "Azure"),
                        ],
                    );
                },
            );
            hairline_h(ui, theme.border);

            // Provider-specific endpoints & encrypted API key
            if trans.provider == TranslationProvider::Libretranslate {
                let mut ep = trans.libre_endpoint.clone().unwrap_or_default();
                settings_row(
                    ui,
                    &theme,
                    tr(lang, "LibreTranslate endpoint", "Эндпоинт LibreTranslate"),
                    Some(tr(
                        lang,
                        "Default: https://libretranslate.com",
                        "По умолчанию: https://libretranslate.com",
                    )),
                    narrow,
                    |ui| {
                        ui.row().w(260).children(|ui| {
                            if form_input(ui, &theme, &mut ep, "https://libretranslate.com")
                                .changed()
                            {
                                let t = ep.trim().to_string();
                                trans.libre_endpoint = (!t.is_empty()).then_some(t);
                            }
                        });
                    },
                );
                hairline_h(ui, theme.border);
            }
            if trans.provider == TranslationProvider::Azure {
                let mut ep = trans.azure_endpoint.clone().unwrap_or_default();
                let mut reg = trans.azure_region.clone().unwrap_or_default();
                settings_row(
                    ui,
                    &theme,
                    tr(lang, "Azure endpoint", "Эндпоинт Azure"),
                    None,
                    narrow,
                    |ui| {
                        ui.row().w(260).children(|ui| {
                            if form_input(
                                ui,
                                &theme,
                                &mut ep,
                                "https://api.cognitive.microsofttranslator.com",
                            )
                            .changed()
                            {
                                let t = ep.trim().to_string();
                                trans.azure_endpoint = (!t.is_empty()).then_some(t);
                            }
                        });
                    },
                );
                settings_row(
                    ui,
                    &theme,
                    tr(lang, "Azure region", "Регион Azure"),
                    None,
                    narrow,
                    |ui| {
                        ui.row().w(180).children(|ui| {
                            if form_input(ui, &theme, &mut reg, "westeurope").changed() {
                                let t = reg.trim().to_string();
                                trans.azure_region = (!t.is_empty()).then_some(t);
                            }
                        });
                    },
                );
                hairline_h(ui, theme.border);
            }
            if matches!(
                trans.provider,
                TranslationProvider::Deepl
                    | TranslationProvider::Libretranslate
                    | TranslationProvider::GoogleCloud
                    | TranslationProvider::Azure
            ) {
                settings_row(
                    ui,
                    &theme,
                    tr(lang, "Encrypted API key", "Зашифрованный API-ключ"),
                    Some(if has_key {
                        tr(
                            lang,
                            "API key stored encrypted in local SQLite vault",
                            "API-ключ зашифрован и сохранён в локальном хранилище SQLite",
                        )
                    } else {
                        tr(
                            lang,
                            "No API key stored yet for this provider",
                            "Для этого провайдера API-ключ ещё не сохранён",
                        )
                    }),
                    narrow,
                    |ui| {
                        ui.row().gap(8).children(|ui| {
                            if action_button(
                                ui,
                                &theme,
                                if has_key {
                                    tr(
                                        lang,
                                        "Replace key from clipboard",
                                        "Заменить ключ из буфера",
                                    )
                                } else {
                                    tr(lang, "Paste key from clipboard", "Вставить ключ из буфера")
                                },
                                ActionButtonVariant::Accent,
                                false,
                            )
                            .clicked()
                            {
                                paste_api_key = true;
                            }
                            if has_key
                                && action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Remove key", "Удалить ключ"),
                                    ActionButtonVariant::Danger,
                                    false,
                                )
                                .clicked()
                            {
                                remove_api_key = true;
                            }
                        });
                    },
                );
                hairline_h(ui, theme.border);
            }

            // Source & Target language + suggestion chips
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Source / Target languages",
                    "Исходный / целевой языки",
                ),
                Some(tr(
                    lang,
                    "ISO language codes (use 'auto' for source auto-detection)",
                    "Коды языков ISO (используйте 'auto' для автоопределения)",
                )),
                narrow,
                |ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        settings_small_input(ui, &theme, &mut trans.source_language, 80.0, "auto");
                        ui.text("->").text_size(12).text_color(theme.text2);
                        settings_small_input(ui, &theme, &mut trans.target_language, 80.0, "en");
                        if action_button(
                            ui,
                            &theme,
                            if settings_ui.show_lang_suggestions {
                                tr(lang, "Hide codes", "Скрыть коды")
                            } else {
                                tr(lang, "Suggestions", "Подсказки")
                            },
                            ActionButtonVariant::Ghost,
                            false,
                        )
                        .clicked()
                        {
                            settings_ui.show_lang_suggestions = !settings_ui.show_lang_suggestions;
                        }
                    });
                },
            );
            if settings_ui.show_lang_suggestions {
                ui.column().w_fill().gap(6).pb(6).children(|ui| {
                    form_input(
                        ui,
                        &theme,
                        &mut settings_ui.lang_search,
                        tr(lang, "Filter language suggestions...", "Фильтр языков..."),
                    );
                    let q = settings_ui.lang_search.trim().to_lowercase();
                    ui.flow().w_fill().gap(4).children(|ui| {
                        for &(code, name) in LANGUAGE_SUGGESTIONS
                            .iter()
                            .filter(|(c, n)| {
                                q.is_empty()
                                    || c.to_lowercase().contains(&q)
                                    || n.to_lowercase().contains(&q)
                            })
                            .take(12)
                        {
                            let (_, r) = ui
                                .row()
                                .px(8)
                                .py(4)
                                .rounded(999)
                                .bg(theme.surface2)
                                .border(1, theme.border)
                                .hover(|s| s.bg(theme.accent.tint15))
                                .children_with_response(|ui| {
                                    ui.text(format!("{name} ({code})"))
                                        .text_size(11)
                                        .text_color(theme.text);
                                });
                            if r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if r.clicked() && code != "auto" {
                                trans.target_language = code.to_string();
                            }
                        }
                    });
                });
            }
            hairline_h(ui, theme.border);

            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Auto-translate incoming messages",
                    "Автоперевод входящих сообщений",
                ),
                None,
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut trans.auto_incoming, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Decode Morse code automatically",
                    "Автоматически декодировать азбуку Морзе",
                ),
                Some(tr(
                    lang,
                    "Detect and decode International Morse code in chat",
                    "Определять и расшифровывать код Морзе в сообщениях чата",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut trans.decode_morse, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Outgoing message translation",
                    "Перевод исходящих сообщений",
                ),
                None,
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut trans.outgoing_mode,
                        &[
                            (OutgoingTranslationMode::Off, tr(lang, "Off", "Выкл")),
                            (
                                OutgoingTranslationMode::Preview,
                                tr(lang, "Preview", "Предпросмотр"),
                            ),
                            (
                                OutgoingTranslationMode::Send,
                                tr(lang, "Send", "При отправке"),
                            ),
                        ],
                    );
                },
            );
            hairline_h(ui, theme.border);

            // Per-channel overrides
            ui.column().w_fill().py(6).gap(8).children(|ui| {
                ui.text(tr(
                    lang,
                    "Per-channel overrides",
                    "Переопределения по каналам",
                ))
                .text_size(13)
                .font_semibold()
                .text_color(theme.text);
                let mut remove_idx: Option<usize> = None;
                for (idx, ov) in trans.channels.iter_mut().enumerate() {
                    ui.column()
                        .w_fill()
                        .p(10)
                        .gap(6)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .children(|ui| {
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text(format!(
                                        "{} / #{}",
                                        ov.platform.display_name(),
                                        ov.channel_id
                                    ))
                                    .text_size(12)
                                    .font_semibold()
                                    .text_color(theme.text);
                                    if action_button(
                                        ui,
                                        &theme,
                                        tr(lang, "Remove", "Удалить"),
                                        ActionButtonVariant::Danger,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
                                });
                            let mut inc: i8 = match ov.incoming {
                                None => 0,
                                Some(true) => 1,
                                Some(false) => 2,
                            };
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.text(tr(lang, "Incoming", "Входящие"))
                                    .text_size(11)
                                    .text_color(theme.text2);
                                if toggle_group(
                                    ui,
                                    &theme,
                                    &mut inc,
                                    &[
                                        (0, tr(lang, "Inherit", "По умолчанию")),
                                        (1, tr(lang, "On", "Вкл")),
                                        (2, tr(lang, "Off", "Выкл")),
                                    ],
                                ) {
                                    ov.incoming = match inc {
                                        1 => Some(true),
                                        2 => Some(false),
                                        _ => None,
                                    };
                                }
                            });
                            let mut out_mode: i8 = match ov.outgoing_mode {
                                None => 0,
                                Some(OutgoingTranslationMode::Off) => 1,
                                Some(OutgoingTranslationMode::Preview) => 2,
                                Some(OutgoingTranslationMode::Send) => 3,
                            };
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.text(tr(lang, "Outgoing", "Исходящие"))
                                    .text_size(11)
                                    .text_color(theme.text2);
                                if toggle_group(
                                    ui,
                                    &theme,
                                    &mut out_mode,
                                    &[
                                        (0, tr(lang, "Inherit", "По умолчанию")),
                                        (1, tr(lang, "Off", "Выкл")),
                                        (2, tr(lang, "Preview", "Предпросмотр")),
                                        (3, tr(lang, "Send", "Отправка")),
                                    ],
                                ) {
                                    ov.outgoing_mode = match out_mode {
                                        1 => Some(OutgoingTranslationMode::Off),
                                        2 => Some(OutgoingTranslationMode::Preview),
                                        3 => Some(OutgoingTranslationMode::Send),
                                        _ => None,
                                    };
                                }
                            });
                            let mut src_buf = ov.source_language.clone().unwrap_or_default();
                            let mut tgt_buf = ov.target_language.clone().unwrap_or_default();
                            ui.row().gap(8).items_center().children(|ui| {
                                if settings_small_input(ui, &theme, &mut src_buf, 80.0, "src") {
                                    let t = src_buf.trim().to_string();
                                    ov.source_language = (!t.is_empty()).then_some(t);
                                }
                                ui.text("->").text_size(11).text_color(theme.text2);
                                if settings_small_input(ui, &theme, &mut tgt_buf, 80.0, "target") {
                                    let t = tgt_buf.trim().to_string();
                                    ov.target_language = (!t.is_empty()).then_some(t);
                                }
                            });
                        });
                }
                if let Some(i) = remove_idx {
                    trans.channels.remove(i);
                }

                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut settings_ui.new_tr_platform,
                        &[
                            (Platform::Twitch, "Twitch"),
                            (Platform::Kick, "Kick"),
                            (Platform::YouTube, "YT"),
                            (Platform::VkPlay, "VK"),
                        ],
                    );
                    ui.row().fill().children(|ui| {
                        form_input(
                            ui,
                            &theme,
                            &mut settings_ui.new_tr_channel,
                            tr(lang, "channel login", "логин канала"),
                        );
                    });
                    let disabled = settings_ui.new_tr_channel.trim().is_empty();
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Add", "Добавить"),
                        ActionButtonVariant::Default,
                        disabled,
                    )
                    .clicked()
                        && !disabled
                    {
                        let slug = settings_ui
                            .new_tr_platform
                            .normalize_channel_slug(&settings_ui.new_tr_channel);
                        if !slug.is_empty() {
                            trans.channels.push(ChannelTranslationOverride {
                                platform: settings_ui.new_tr_platform,
                                channel_id: slug,
                                incoming: None,
                                outgoing_mode: None,
                                source_language: None,
                                target_language: None,
                            });
                            settings_ui.new_tr_channel.clear();
                        }
                    }
                });
            });
        },
    );

    if paste_api_key {
        if let Some(clip) = ui.clipboard_text() {
            runtime.save_translation_api_key(draft_provider, &clip);
        } else {
            runtime.push_toast(
                tr(lang, "Clipboard is empty", "Буфер обмена пуст").to_string(),
                true,
            );
        }
    }
    if remove_api_key {
        runtime.remove_translation_api_key(draft_provider);
    }
}

// ============================================================
// Category 7: Moderation
// ============================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModBtnActionKind {
    Ban,
    Timeout,
    Warn,
    DeleteMessage,
    Unban,
}

fn mod_btn_kind(btn: &ModerationButtonConfig) -> ModBtnActionKind {
    match btn {
        ModerationButtonConfig::Ban { .. } => ModBtnActionKind::Ban,
        ModerationButtonConfig::Timeout { .. } => ModBtnActionKind::Timeout,
        ModerationButtonConfig::Warn { .. } => ModBtnActionKind::Warn,
        ModerationButtonConfig::DeleteMessage { .. } => ModBtnActionKind::DeleteMessage,
        ModerationButtonConfig::Unban { .. } => ModBtnActionKind::Unban,
    }
}

fn mod_btn_id(btn: &ModerationButtonConfig) -> &str {
    match btn {
        ModerationButtonConfig::Ban { id, .. }
        | ModerationButtonConfig::Timeout { id, .. }
        | ModerationButtonConfig::Warn { id, .. }
        | ModerationButtonConfig::DeleteMessage { id, .. }
        | ModerationButtonConfig::Unban { id, .. } => id.as_str(),
    }
}

fn mod_btn_chip_label(btn: &ModerationButtonConfig) -> String {
    match btn {
        ModerationButtonConfig::Ban { label, .. } => {
            label.clone().unwrap_or_else(|| "Ban".to_string())
        }
        ModerationButtonConfig::Timeout {
            label,
            duration_seconds,
            ..
        } => label
            .clone()
            .unwrap_or_else(|| format!("{duration_seconds}s")),
        ModerationButtonConfig::Warn { label, .. } => {
            label.clone().unwrap_or_else(|| "Warn".to_string())
        }
        ModerationButtonConfig::DeleteMessage { label, .. } => {
            label.clone().unwrap_or_else(|| "Del".to_string())
        }
        ModerationButtonConfig::Unban { label, .. } => {
            label.clone().unwrap_or_else(|| "Unban".to_string())
        }
    }
}

pub fn render_moderation_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    dirty: bool,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let _ = settings_ui.ensure_draft(&runtime.prefs);
    let draft = settings_ui.draft.as_mut().expect("draft ready");
    let lang = draft.app_settings.language;
    let app = &mut draft.app_settings;
    let mod_s = &mut draft.moderation_settings;

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Ban),
        tr(lang, "Moderation Controls", "Инструменты модерации"),
        None,
        lang,
        dirty,
        narrow,
        |ui, _| {
            settings_row(
                ui,
                &theme,
                tr(lang, "Show moderation rail", "Показывать панель модерации"),
                Some(tr(
                    lang,
                    "Display left-edge drag-to-timeout/ban rail on chat rows",
                    "Показывать боковую панель перетаскивания для мута/бана у сообщений",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.show_moderation_rail, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Show inline moderation buttons",
                    "Показывать кнопки модерации в строках",
                ),
                Some(tr(
                    lang,
                    "Render quick Ban/Timeout/Warn/Delete buttons directly inside chat rows",
                    "Отображать быстрые кнопки бана, мута, предупреждения и удаления прямо в строках чата",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.show_moderation_buttons, false);
                },
            );
            hairline_h(ui, theme.border);

            // Live chat row preview with configured moderation buttons
            ui.row()
                .w_fill()
                .p(10)
                .gap(6)
                .rounded(8)
                .bg(theme.bg)
                .border(1, theme.border)
                .items_center()
                .children(|ui| {
                    ui.text("04:02 PM").text_size(11).text_color(theme.text2);
                    for btn in app.moderation_buttons.iter().filter(|b| match b {
                        ModerationButtonConfig::Ban { enabled, .. }
                        | ModerationButtonConfig::Timeout { enabled, .. }
                        | ModerationButtonConfig::Warn { enabled, .. }
                        | ModerationButtonConfig::DeleteMessage { enabled, .. }
                        | ModerationButtonConfig::Unban { enabled, .. } => *enabled,
                    }) {
                        ui.row()
                            .px(5)
                            .py(2)
                            .rounded(4)
                            .bg(theme.surface2)
                            .border(1, theme.border)
                            .children(|ui| {
                                ui.text(mod_btn_chip_label(btn))
                                    .text_size(10)
                                    .font_semibold()
                                    .text_color(theme.text2);
                            });
                    }
                    ui.text("EtoNeLexot:")
                        .text_size(12)
                        .font_semibold()
                        .text_color(theme.accent.primary);
                    ui.text(tr(
                        lang,
                        "Sample message preview",
                        "Пример сообщения в чате",
                    ))
                    .text_size(12)
                    .text_color(theme.text)
                    .truncate();
                });

            // Inline Moderation Buttons Editor (up to 16)
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .pt(6)
                .children(|ui| {
                    ui.text(match lang {
                        Language::En => format!(
                            "Inline buttons ({}/{MAX_MODERATION_BUTTONS})",
                            app.moderation_buttons.len()
                        ),
                        Language::Ru => format!(
                            "Кнопки в строках ({}/{MAX_MODERATION_BUTTONS})",
                            app.moderation_buttons.len()
                        ),
                    })
                    .text_size(13)
                    .font_semibold()
                    .text_color(theme.text);
                    ui.row().gap(6).children(|ui| {
                        let can_add = app.moderation_buttons.len() < MAX_MODERATION_BUTTONS;
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "+ Add button", "+ Добавить кнопку"),
                            ActionButtonVariant::Accent,
                            !can_add,
                        )
                        .clicked()
                            && can_add
                        {
                            let id = format!("mod-{}", Uuid::new_v4());
                            app.moderation_buttons
                                .push(ModerationButtonConfig::Timeout {
                                    id: id.clone(),
                                    enabled: true,
                                    label: Some("1m".to_string()),
                                    duration_seconds: 60,
                                    reason: None,
                                });
                            settings_ui.expanded_mod_btn_id = Some(id);
                        }
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "Reset to defaults", "Сбросить по умолчанию"),
                            ActionButtonVariant::Ghost,
                            false,
                        )
                        .clicked()
                        {
                            app.moderation_buttons = default_moderation_buttons();
                        }
                    });
                });

            let mut swap: Option<(usize, usize)> = None;
            let mut del: Option<usize> = None;
            let len = app.moderation_buttons.len();
            for (idx, btn) in app.moderation_buttons.iter_mut().enumerate() {
                let bid = mod_btn_id(btn).to_string();
                let is_open = settings_ui.expanded_mod_btn_id.as_deref() == Some(bid.as_str());
                let chip = mod_btn_chip_label(btn);

                ui.key(bid.as_str(), |ui| {
                    ui.column()
                        .w_fill()
                        .p(10)
                        .gap(8)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .children(|ui| {
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.row().gap(8).items_center().children(|ui| {
                                        let en = match btn {
                                            ModerationButtonConfig::Ban { enabled, .. }
                                            | ModerationButtonConfig::Timeout { enabled, .. }
                                            | ModerationButtonConfig::Warn { enabled, .. }
                                            | ModerationButtonConfig::DeleteMessage {
                                                enabled,
                                                ..
                                            }
                                            | ModerationButtonConfig::Unban { enabled, .. } => {
                                                enabled
                                            }
                                        };
                                        switch_toggle(ui, &theme, en, true);
                                        ui.row()
                                            .px(8)
                                            .py(3)
                                            .rounded(5)
                                            .bg(theme.fill)
                                            .border(1, theme.border)
                                            .children(|ui| {
                                                ui.text(&chip)
                                                    .text_size(11)
                                                    .font_semibold()
                                                    .text_color(theme.text);
                                            });
                                    });
                                    ui.row().gap(4).children(|ui| {
                                        if idx > 0
                                            && action_button(
                                                ui,
                                                &theme,
                                                tr(lang, "Up", "Выше"),
                                                ActionButtonVariant::Ghost,
                                                false,
                                            )
                                            .clicked()
                                        {
                                            swap = Some((idx, idx - 1));
                                        }
                                        if idx + 1 < len
                                            && action_button(
                                                ui,
                                                &theme,
                                                tr(lang, "Down", "Ниже"),
                                                ActionButtonVariant::Ghost,
                                                false,
                                            )
                                            .clicked()
                                        {
                                            swap = Some((idx, idx + 1));
                                        }
                                        if action_button(
                                            ui,
                                            &theme,
                                            if is_open {
                                                tr(lang, "Collapse", "Свернуть")
                                            } else {
                                                tr(lang, "Edit", "Изменить")
                                            },
                                            ActionButtonVariant::Default,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            settings_ui.expanded_mod_btn_id =
                                                if is_open { None } else { Some(bid.clone()) };
                                        }
                                        if action_button(
                                            ui,
                                            &theme,
                                            tr(lang, "Delete", "Удалить"),
                                            ActionButtonVariant::Danger,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            del = Some(idx);
                                        }
                                    });
                                });

                            if is_open {
                                let mut kind = mod_btn_kind(btn);
                                if toggle_group(
                                    ui,
                                    &theme,
                                    &mut kind,
                                    &[
                                        (ModBtnActionKind::Ban, tr(lang, "Ban", "Бан")),
                                        (ModBtnActionKind::Timeout, tr(lang, "Timeout", "Мут")),
                                        (ModBtnActionKind::Warn, tr(lang, "Warn", "Пред.")),
                                        (
                                            ModBtnActionKind::DeleteMessage,
                                            tr(lang, "Delete", "Удалить"),
                                        ),
                                        (ModBtnActionKind::Unban, tr(lang, "Unban", "Разбан")),
                                    ],
                                ) {
                                    *btn = match kind {
                                        ModBtnActionKind::Ban => ModerationButtonConfig::Ban {
                                            id: bid.clone(),
                                            enabled: true,
                                            label: None,
                                            reason: None,
                                        },
                                        ModBtnActionKind::Timeout => {
                                            ModerationButtonConfig::Timeout {
                                                id: bid.clone(),
                                                enabled: true,
                                                label: Some("5m".to_string()),
                                                duration_seconds: 300,
                                                reason: None,
                                            }
                                        }
                                        ModBtnActionKind::Warn => ModerationButtonConfig::Warn {
                                            id: bid.clone(),
                                            enabled: true,
                                            label: None,
                                            reason: DEFAULT_WARN_REASON.to_string(),
                                        },
                                        ModBtnActionKind::DeleteMessage => {
                                            ModerationButtonConfig::DeleteMessage {
                                                id: bid.clone(),
                                                enabled: true,
                                                label: None,
                                            }
                                        }
                                        ModBtnActionKind::Unban => ModerationButtonConfig::Unban {
                                            id: bid.clone(),
                                            enabled: true,
                                            label: None,
                                        },
                                    };
                                }

                                // Label & optional duration/reason fields
                                let lbl_slot = match btn {
                                    ModerationButtonConfig::Ban { label, .. }
                                    | ModerationButtonConfig::Timeout { label, .. }
                                    | ModerationButtonConfig::Warn { label, .. }
                                    | ModerationButtonConfig::DeleteMessage { label, .. }
                                    | ModerationButtonConfig::Unban { label, .. } => label,
                                };
                                let mut lbl_buf = lbl_slot.clone().unwrap_or_default();
                                if form_input(
                                    ui,
                                    &theme,
                                    &mut lbl_buf,
                                    tr(
                                        lang,
                                        "Custom label (optional)",
                                        "Своя подпись (необязательно)",
                                    ),
                                )
                                .changed()
                                {
                                    let t = lbl_buf.trim().to_string();
                                    *lbl_slot = (!t.is_empty()).then_some(t);
                                }

                                match btn {
                                    ModerationButtonConfig::Timeout {
                                        duration_seconds,
                                        reason,
                                        ..
                                    } => {
                                        let mut dur_buf = duration_seconds.to_string();
                                        ui.row().gap(6).items_center().children(|ui| {
                                            ui.text(tr(lang, "Seconds", "Секунды"))
                                                .text_size(12)
                                                .text_color(theme.text2);
                                            if settings_small_input(
                                                ui,
                                                &theme,
                                                &mut dur_buf,
                                                90.0,
                                                "300",
                                            ) && let Ok(s) = dur_buf.trim().parse::<u32>()
                                            {
                                                *duration_seconds = s.clamp(1, 1_209_600);
                                            }
                                            for (ql, qs) in [
                                                ("1m", 60),
                                                ("5m", 300),
                                                ("10m", 600),
                                                ("1h", 3600),
                                            ] {
                                                if action_button(
                                                    ui,
                                                    &theme,
                                                    ql,
                                                    ActionButtonVariant::Ghost,
                                                    false,
                                                )
                                                .clicked()
                                                {
                                                    *duration_seconds = qs;
                                                }
                                            }
                                        });
                                        let mut r_buf = reason.clone().unwrap_or_default();
                                        if form_input(
                                            ui,
                                            &theme,
                                            &mut r_buf,
                                            tr(
                                                lang,
                                                "Reason (optional)",
                                                "Причина (необязательно)",
                                            ),
                                        )
                                        .changed()
                                        {
                                            let t = r_buf.trim().to_string();
                                            *reason = (!t.is_empty()).then_some(t);
                                        }
                                    }
                                    ModerationButtonConfig::Ban { reason, .. } => {
                                        let mut r_buf = reason.clone().unwrap_or_default();
                                        if form_input(
                                            ui,
                                            &theme,
                                            &mut r_buf,
                                            tr(
                                                lang,
                                                "Ban reason (optional)",
                                                "Причина бана (необязательно)",
                                            ),
                                        )
                                        .changed()
                                        {
                                            let t = r_buf.trim().to_string();
                                            *reason = (!t.is_empty()).then_some(t);
                                        }
                                    }
                                    ModerationButtonConfig::Warn { reason, .. } => {
                                        form_input(
                                            ui,
                                            &theme,
                                            reason,
                                            tr(
                                                lang,
                                                "Warning reason (required)",
                                                "Причина предупреждения (обязательно)",
                                            ),
                                        );
                                    }
                                    _ => {}
                                }
                            }
                        });
                });
            }
            if let Some((a, b)) = swap {
                app.moderation_buttons.swap(a, b);
            }
            if let Some(i) = del {
                app.moderation_buttons.remove(i);
            }

            hairline_h(ui, theme.border);

            // User Card 8 timeout presets + quick reasons + default reason
            ui.text(tr(
                lang,
                "User Card Timeout Presets (8 slots)",
                "Пресеты мута в карточке пользователя (8 слотов)",
            ))
            .text_size(13)
            .font_semibold()
            .text_color(theme.text);
            ui.flow().w_fill().gap(8).children(|ui| {
                for (i, preset) in mod_s.timeout_presets.iter_mut().take(8).enumerate() {
                    ui.key(i, |ui| {
                        ui.row()
                            .w(165)
                            .p(6)
                            .gap(4)
                            .rounded(7)
                            .bg(theme.surface2)
                            .border(1, theme.border)
                            .items_center()
                            .children(|ui| {
                                settings_small_input(ui, &theme, &mut preset.label, 58.0, "5m");
                                let mut sec_buf = preset.seconds.to_string();
                                if settings_small_input(ui, &theme, &mut sec_buf, 86.0, "300")
                                    && let Ok(s) = sec_buf.trim().parse::<u32>()
                                {
                                    preset.seconds = s.clamp(1, 1_209_600);
                                }
                            });
                    });
                }
            });

            ui.text(tr(
                lang,
                "Quick moderation reasons (one per line)",
                "Быстрые причины модерации (по одной на строку)",
            ))
            .text_size(12)
            .text_color(theme.text2);
            if ui
                .textarea(&mut settings_ui.mod_reasons_buf)
                .placeholder(tr(
                    lang,
                    "Spam\nSelf-promotion\nRespect chat rules",
                    "Спам\nСамореклама\nСоблюдайте правила чата",
                ))
                .multiline(3)
                .max_rows(5)
                .w_fill()
                .changed()
            {
                mod_s.reasons = settings_ui
                    .mod_reasons_buf
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
            }

            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Default moderation reason",
                    "Причина модерации по умолчанию",
                ),
                None,
                narrow,
                |ui| {
                    ui.row().w(260).children(|ui| {
                        form_input(
                            ui,
                            &theme,
                            &mut mod_s.default_reason,
                            tr(
                                lang,
                                "Optional default reason",
                                "Причина по умолчанию (необязательно)",
                            ),
                        );
                    });
                },
            );
        },
    );
}

// ============================================================
// Category 8: Commands, Bot Integrations & External Stream Players
// ============================================================

pub fn render_commands_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    dirty: bool,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let _ = settings_ui.ensure_draft(&runtime.prefs);
    let draft = settings_ui.draft.as_mut().expect("draft ready");
    let lang = draft.app_settings.language;

    // Custom Slash Commands
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Code),
        tr(lang, "Custom Slash Commands", "Свои слэш-команды"),
        None,
        lang,
        dirty,
        narrow,
        |ui, _| {
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.text(tr(
                        lang,
                        "Supports placeholders: {user.name}, {1}, {channel.name}",
                        "Поддерживаются переменные: {user.name}, {1}, {channel.name}",
                    ))
                    .text_size(11)
                    .text_color(theme.text2);
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "+ Add command", "+ Добавить команду"),
                        ActionButtonVariant::Accent,
                        draft.custom_commands.len() >= 100,
                    )
                    .clicked()
                    {
                        let id = format!("cmd-{}", Uuid::new_v4());
                        draft.custom_commands.push(CustomCommand {
                            id: id.clone(),
                            name: "so".to_string(),
                            template: "Check out {1} at twitch.tv/{1}!".to_string(),
                            platform: None,
                            channel: None,
                            show_in_message_menu: false,
                        });
                        settings_ui.expanded_cmd_id = Some(id);
                    }
                });

            let mut swap: Option<(usize, usize)> = None;
            let mut del: Option<usize> = None;
            let len = draft.custom_commands.len();
            if len == 0 {
                ui.text(tr(
                    lang,
                    "No custom slash commands yet.",
                    "Пользовательских команд пока нет.",
                ))
                .text_size(12)
                .text_color(theme.text2);
            }
            for (idx, cmd) in draft.custom_commands.iter_mut().enumerate() {
                let cid = cmd.id.clone();
                let is_open = settings_ui.expanded_cmd_id.as_deref() == Some(cid.as_str());
                ui.key(cid.as_str(), |ui| {
                    ui.column()
                        .w_fill()
                        .p(10)
                        .gap(8)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .children(|ui| {
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text(format!("/{}", cmd.name))
                                        .text_size(13)
                                        .font_semibold()
                                        .text_color(theme.link);
                                    ui.row().gap(4).children(|ui| {
                                        if idx > 0
                                            && action_button(
                                                ui,
                                                &theme,
                                                tr(lang, "Up", "Выше"),
                                                ActionButtonVariant::Ghost,
                                                false,
                                            )
                                            .clicked()
                                        {
                                            swap = Some((idx, idx - 1));
                                        }
                                        if idx + 1 < len
                                            && action_button(
                                                ui,
                                                &theme,
                                                tr(lang, "Down", "Ниже"),
                                                ActionButtonVariant::Ghost,
                                                false,
                                            )
                                            .clicked()
                                        {
                                            swap = Some((idx, idx + 1));
                                        }
                                        if action_button(
                                            ui,
                                            &theme,
                                            if is_open {
                                                tr(lang, "Collapse", "Свернуть")
                                            } else {
                                                tr(lang, "Edit", "Изменить")
                                            },
                                            ActionButtonVariant::Default,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            settings_ui.expanded_cmd_id =
                                                if is_open { None } else { Some(cid.clone()) };
                                        }
                                        if action_button(
                                            ui,
                                            &theme,
                                            tr(lang, "Delete", "Удалить"),
                                            ActionButtonVariant::Danger,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            del = Some(idx);
                                        }
                                    });
                                });
                            if is_open {
                                form_input(
                                    ui,
                                    &theme,
                                    &mut cmd.name,
                                    tr(lang, "Command trigger (no /)", "Имя команды (без /)"),
                                );
                                ui.textarea(&mut cmd.template)
                                    .placeholder(tr(
                                        lang,
                                        "Template using {user.name}, {1}, {channel.name}",
                                        "Шаблон с {user.name}, {1}, {channel.name}",
                                    ))
                                    .multiline(2)
                                    .max_rows(4)
                                    .w_fill();
                                let mut plat_choice: u8 = match cmd.platform {
                                    None => 0,
                                    Some(Platform::Twitch) => 1,
                                    Some(Platform::Kick) => 2,
                                    Some(Platform::YouTube) => 3,
                                    Some(Platform::VkPlay) => 4,
                                    Some(Platform::Plugin) => 0,
                                };
                                if toggle_group(
                                    ui,
                                    &theme,
                                    &mut plat_choice,
                                    &[
                                        (0, tr(lang, "All", "Все")),
                                        (1, "Twitch"),
                                        (2, "Kick"),
                                        (3, "YouTube"),
                                        (4, "VK Play"),
                                    ],
                                ) {
                                    cmd.platform = match plat_choice {
                                        1 => Some(Platform::Twitch),
                                        2 => Some(Platform::Kick),
                                        3 => Some(Platform::YouTube),
                                        4 => Some(Platform::VkPlay),
                                        _ => None,
                                    };
                                }
                                let mut ch_buf = cmd.channel.clone().unwrap_or_default();
                                if form_input(
                                    ui,
                                    &theme,
                                    &mut ch_buf,
                                    tr(lang, "Channel scope (optional)", "Канал (необязательно)"),
                                )
                                .changed()
                                {
                                    let t = ch_buf.trim().to_string();
                                    cmd.channel = (!t.is_empty()).then_some(t);
                                }
                                ui.row().gap(6).items_center().children(|ui| {
                                    switch_toggle(ui, &theme, &mut cmd.show_in_message_menu, true);
                                    ui.text(tr(
                                        lang,
                                        "Show in message context menu",
                                        "Показывать в контекстном меню сообщения",
                                    ))
                                    .text_size(12)
                                    .text_color(theme.text);
                                });
                            }
                        });
                });
            }
            if let Some((a, b)) = swap {
                draft.custom_commands.swap(a, b);
            }
            if let Some(i) = del {
                draft.custom_commands.remove(i);
            }
        },
    );

    // 5 Bot integration switches
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Sparkle),
        tr(
            lang,
            "Bot Command Autocomplete",
            "Автодополнение команд ботов",
        ),
        None,
        lang,
        false,
        narrow,
        |ui, _| {
            let app = &mut draft.app_settings;
            for (label, flag) in [
                (
                    tr(lang, "JeetBot integration", "Интеграция JeetBot"),
                    &mut app.jeetbot_integration_enabled,
                ),
                (
                    tr(lang, "Fossabot integration", "Интеграция Fossabot"),
                    &mut app.fossabot_integration_enabled,
                ),
                (
                    tr(lang, "Nightbot integration", "Интеграция Nightbot"),
                    &mut app.nightbot_integration_enabled,
                ),
                (
                    tr(
                        lang,
                        "Streamlabs Cloudbot integration",
                        "Интеграция Streamlabs Cloudbot",
                    ),
                    &mut app.streamlabs_integration_enabled,
                ),
                (
                    tr(
                        lang,
                        "StreamElements integration",
                        "Интеграция StreamElements",
                    ),
                    &mut app.stream_elements_integration_enabled,
                ),
                (
                    tr(lang, "PotatBotat integration", "Интеграция PotatBotat"),
                    &mut app.potat_integration_enabled,
                ),
                (
                    tr(lang, "Supibot integration", "Интеграция Supibot"),
                    &mut app.supibot_integration_enabled,
                ),
            ] {
                settings_row(ui, &theme, label, None, narrow, |ui| {
                    switch_toggle(ui, &theme, flag, false);
                });
            }
        },
    );

    // External Stream Players (custom e.g. mpv + streamlink)
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Play),
        tr(lang, "External Stream Players", "Внешние плееры стримов"),
        None,
        lang,
        false,
        narrow,
        |ui, _| {
            let pl = &mut draft.player_settings;
            ui.text(tr(
                lang,
                "Custom player executable (e.g. /usr/bin/mpv)",
                "Исполняемый файл плеера (например, /usr/bin/mpv)",
            ))
            .text_size(12)
            .text_color(theme.text2);
            form_input(ui, &theme, &mut pl.custom.executable, "/usr/bin/mpv");
            ui.text(tr(
                lang,
                "Custom player arguments (one per line; supports {url})",
                "Аргументы плеера (по одному на строку; поддерживается {url})",
            ))
            .text_size(12)
            .text_color(theme.text2);
            if ui
                .textarea(&mut settings_ui.custom_player_args_buf)
                .placeholder("--hwdec=auto\n{url}")
                .multiline(2)
                .max_rows(4)
                .w_fill()
                .changed()
            {
                pl.custom.arguments = settings_ui
                    .custom_player_args_buf
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
            }

            hairline_h(ui, theme.border);
            ui.text(tr(
                lang,
                "Streamlink executable",
                "Исполняемый файл Streamlink",
            ))
            .text_size(12)
            .text_color(theme.text2);
            form_input(ui, &theme, &mut pl.streamlink.executable, "streamlink");
            ui.text(tr(
                lang,
                "Streamlink arguments (one per line)",
                "Аргументы Streamlink (по одному на строку)",
            ))
            .text_size(12)
            .text_color(theme.text2);
            if ui
                .textarea(&mut settings_ui.streamlink_args_buf)
                .placeholder("best\n--player=mpv")
                .multiline(2)
                .max_rows(4)
                .w_fill()
                .changed()
            {
                pl.streamlink.arguments = settings_ui
                    .streamlink_args_buf
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect();
            }
        },
    );
}

// ============================================================
// Category 9: Twir
// ============================================================

pub fn render_twir_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    dirty: bool,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let draft = settings_ui.ensure_draft(&runtime.prefs);
    let lang = draft.app_settings.language;
    let app = &mut draft.app_settings;

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Sparkle),
        tr(lang, "Twir Integration", "Интеграция Twir"),
        None,
        lang,
        dirty,
        narrow,
        |ui, _| {
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Twir bot command autocomplete",
                    "Автодополнение команд бота Twir",
                ),
                Some(tr(
                    lang,
                    "Fetch channel commands from Twir for composer autocomplete",
                    "Загружать команды канала из Twir для автодополнения в поле ввода",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.twir_integration_enabled, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Twir Now Playing banner",
                    "Баннер «Сейчас играет» Twir",
                ),
                Some(tr(
                    lang,
                    "Display the channel's currently playing song above chat",
                    "Показывать текущий трек канала над чатом",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.twir_now_playing_enabled, false);
                },
            );
        },
    );
}

// ============================================================
// Category 10: Plugins
// ============================================================

pub fn render_plugins_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let lang = settings_ui
        .draft
        .as_ref()
        .map_or(runtime.prefs.app_settings.language, |d| {
            d.app_settings.language
        });
    let plugins = runtime.installed_plugins.clone();
    if settings_ui.plugin_last_clear_nonce != runtime.plugin_clear_input_nonce {
        settings_ui.plugin_source_input.clear();
        settings_ui.plugin_last_clear_nonce = runtime.plugin_clear_input_nonce;
    }

    let install_busy = runtime.plugin_install_in_flight;
    let updating_id = runtime.plugin_updating_id.clone();
    let registrations = runtime.plugin_registrations.clone();
    let mut toggle_id: Option<String> = None;
    let mut retry_id: Option<String> = None;
    let mut update_id: Option<String> = None;
    let mut remove_id: Option<String> = None;
    let mut install_src: Option<String> = None;

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Sliders),
        tr(lang, "Plugins", "Плагины"),
        None,
        lang,
        false,
        narrow,
        |ui, _| {
            ui.text(tr(
                lang,
                "Install a TwirChat plugin from a local manifest.json/directory path or an HTTPS/GitHub manifest URL. Newly installed plugins start disabled until you enable them.",
                "Установите плагин TwirChat по локальному пути (папка или manifest.json) или HTTPS/GitHub-ссылке на manifest.json. Установленные плагины сначала отключены — включите их вручную.",
            ))
            .text_size(12)
            .text_color(theme.text2);

            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.row().fill().children(|ui| {
                    let r = form_input(
                        ui,
                        &theme,
                        &mut settings_ui.plugin_source_input,
                        "https://github.com/.../manifest.json",
                    );
                    if r.submitted()
                        && !install_busy
                        && !settings_ui.plugin_source_input.trim().is_empty()
                    {
                        install_src = Some(settings_ui.plugin_source_input.clone());
                    }
                });
                let disabled = install_busy || settings_ui.plugin_source_input.trim().is_empty();
                if action_button(
                    ui,
                    &theme,
                    if install_busy {
                        tr(lang, "Installing...", "Установка...")
                    } else {
                        tr(lang, "Install", "Установить")
                    },
                    ActionButtonVariant::Accent,
                    disabled,
                )
                .clicked()
                    && !disabled
                {
                    install_src = Some(settings_ui.plugin_source_input.clone());
                }
            });

            hairline_h(ui, theme.border);

            if plugins.is_empty() {
                ui.text(tr(lang, "No plugins installed.", "Плагины не установлены."))
                    .text_size(12)
                    .text_color(theme.text2);
            } else {
                for p in &plugins {
                    let is_updating = updating_id.as_deref() == Some(p.id.as_str());
                    let status_label = match p.status.as_str() {
                        "running" => tr(lang, "running", "работает"),
                        "starting" => tr(lang, "starting", "запуск"),
                        "disabled" => tr(lang, "disabled", "отключён"),
                        "incompatible" => tr(lang, "incompatible", "несовместим"),
                        "error" => tr(lang, "error", "ошибка"),
                        "stopped" => tr(lang, "stopped", "остановлен"),
                        other => other,
                    };
                    let display_source = p
                        .source_url
                        .as_deref()
                        .map(|u| u.split(['?', '#']).next().unwrap_or(u))
                        .unwrap_or(p.source.as_str());
                    let reg = registrations.get(&p.id);
                    ui.column()
                        .w_fill()
                        .p(10)
                        .gap(6)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .children(|ui| {
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.column().fill().gap(2).children(|ui| {
                                        ui.row().gap(6).items_center().children(|ui| {
                                            ui.text(&p.name)
                                                .text_size(13)
                                                .font_semibold()
                                                .text_color(theme.text);
                                            if !p.version.is_empty() {
                                                ui.text(format!("v{}", p.version))
                                                    .text_size(11)
                                                    .text_color(theme.text2);
                                            }
                                            ui.row()
                                                .px(6)
                                                .py(1)
                                                .rounded(999)
                                                .bg(theme.fill)
                                                .children(|ui| {
                                                    ui.text(status_label)
                                                        .text_size(10)
                                                        .font_bold()
                                                        .text_color(if p.status == "running" {
                                                            theme.success_text
                                                        } else if p.status == "error"
                                                            || p.status == "incompatible"
                                                        {
                                                            theme.danger_text
                                                        } else {
                                                            theme.text2
                                                        });
                                                });
                                        });
                                        ui.text(display_source)
                                            .text_size(11)
                                            .text_color(theme.text2)
                                            .truncate();
                                        if let Some(reg) = reg {
                                            let mut caps = Vec::new();
                                            if !reg.transports.is_empty() {
                                                let names: Vec<&str> = reg
                                                    .transports
                                                    .iter()
                                                    .map(|t| t.name.as_str())
                                                    .collect();
                                                caps.push(format!(
                                                    "{}: {}",
                                                    tr(lang, "Transports", "Транспорты"),
                                                    names.join(", ")
                                                ));
                                            }
                                            if !reg.commands.is_empty() {
                                                let cmds: Vec<String> = reg
                                                    .commands
                                                    .iter()
                                                    .map(|c| format!("/{c}"))
                                                    .collect();
                                                caps.push(format!(
                                                    "{}: {}",
                                                    tr(lang, "Commands", "Команды"),
                                                    cmds.join(", ")
                                                ));
                                            }
                                            if !caps.is_empty() {
                                                ui.text(caps.join(" · "))
                                                    .text_size(11)
                                                    .text_color(theme.text2);
                                            }
                                        }
                                    });
                                    ui.row().gap(6).children(|ui| {
                                        if (p.status != "incompatible" || p.enabled)
                                            && action_button(
                                                ui,
                                                &theme,
                                                if p.enabled {
                                                    tr(lang, "Disable", "Отключить")
                                                } else {
                                                    tr(lang, "Enable", "Включить")
                                                },
                                                ActionButtonVariant::Default,
                                                is_updating,
                                            )
                                            .clicked()
                                            && !is_updating
                                        {
                                            toggle_id = Some(p.id.clone());
                                        }
                                        if p.status == "error"
                                            && action_button(
                                                ui,
                                                &theme,
                                                tr(lang, "Retry", "Повторить"),
                                                ActionButtonVariant::Accent,
                                                is_updating,
                                            )
                                            .clicked()
                                            && !is_updating
                                        {
                                            retry_id = Some(p.id.clone());
                                        }
                                        if p.source_url.is_some()
                                            && action_button(
                                                ui,
                                                &theme,
                                                if is_updating {
                                                    tr(lang, "Checking...", "Проверка...")
                                                } else {
                                                    tr(
                                                        lang,
                                                        "Check for update",
                                                        "Проверить обновление",
                                                    )
                                                },
                                                ActionButtonVariant::Default,
                                                updating_id.is_some(),
                                            )
                                            .clicked()
                                            && updating_id.is_none()
                                        {
                                            update_id = Some(p.id.clone());
                                        }
                                        if action_button(
                                            ui,
                                            &theme,
                                            tr(lang, "Remove", "Удалить"),
                                            ActionButtonVariant::Danger,
                                            is_updating,
                                        )
                                        .clicked()
                                            && !is_updating
                                        {
                                            remove_id = Some(p.id.clone());
                                        }
                                    });
                                });
                            if let Some(err) = &p.error {
                                ui.text(err).text_size(11).text_color(theme.danger_text);
                            }
                            if let Some(err) = &p.update_error {
                                ui.text(format!(
                                    "{}: {err}",
                                    tr(lang, "Update failed", "Ошибка обновления")
                                ))
                                .text_size(11)
                                .text_color(theme.danger_text);
                            }
                        });
                }
            }
        },
    );

    if let Some(src) = install_src {
        runtime.install_plugin_from_source(&src);
    }
    if let Some(id) = toggle_id {
        runtime.toggle_plugin_enabled(&id);
    }
    if let Some(id) = retry_id {
        runtime.start_installed_plugin(&id);
    }
    if let Some(id) = update_id {
        runtime.check_plugin_update(&id);
    }
    if let Some(id) = remove_id {
        runtime.remove_plugin(&id);
    }
}

// ============================================================
// Category 11: Integrations
// ============================================================

pub fn render_integrations_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    lang: Language,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let active_platforms = runtime.active_accounts.len();
    let connected_donations = runtime
        .donation_states
        .values()
        .filter(|s| s.connected)
        .count();
    let obs_connected = runtime.obs_snapshot.as_ref().is_some_and(|s| s.connected);

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Link),
        tr(lang, "Integrations Overview", "Обзор интеграций"),
        None,
        lang,
        false,
        narrow,
        |ui, _| {
            ui.text(tr(
                lang,
                "Summary of connected services across TwirChat desktop.",
                "Сводка подключённых сервисов в TwirChat.",
            ))
            .text_size(12)
            .text_color(theme.text2);
            ui.row().w_fill().gap(10).children(|ui| {
                for (title, value) in [
                    (
                        tr(lang, "Streaming Accounts", "Аккаунты платформ"),
                        match lang {
                            Language::En => format!("{active_platforms} active"),
                            Language::Ru => format!("Активно: {active_platforms}"),
                        },
                    ),
                    (
                        tr(lang, "Donation Providers", "Сервисы донатов"),
                        match lang {
                            Language::En => format!("{connected_donations} connected"),
                            Language::Ru => format!("Подключено: {connected_donations}"),
                        },
                    ),
                    (
                        "OBS WebSocket",
                        if obs_connected {
                            tr(lang, "Connected", "Подключено").to_string()
                        } else {
                            tr(lang, "Disconnected", "Отключено").to_string()
                        },
                    ),
                ] {
                    ui.column()
                        .fill()
                        .p(12)
                        .gap(4)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .children(|ui| {
                            ui.text(title).text_size(11).text_color(theme.text2);
                            ui.text(value)
                                .text_size(14)
                                .font_semibold()
                                .text_color(theme.text);
                        });
                }
            });
        },
    );
}

// ============================================================
// Category 12: Donations
// ============================================================

pub fn render_donations_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let lang = settings_ui
        .draft
        .as_ref()
        .map_or(runtime.prefs.app_settings.language, |d| {
            d.app_settings.language
        });
    let states = runtime.donation_states.clone();
    let oauth_supported =
        DonationProvider::ALL.map(|provider| runtime.supports_donation_browser_oauth(provider));
    let mut connect_req: Option<(DonationProvider, String)> = None;
    let mut oauth_connect_req: Option<DonationProvider> = None;
    let mut disconnect_req: Option<DonationProvider> = None;
    let mut share_req: Option<(DonationProvider, bool)> = None;
    let mut open_url_req: Option<String> = None;

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Gift),
        tr(lang, "Donation Alerts", "Оповещения о донатах"),
        None,
        lang,
        false,
        narrow,
        |ui, _| {
            ui.text(tr(
                lang,
                "Connect donation alert providers to display real-time donations directly in your Home chat feed.",
                "Подключите сервисы донатов, чтобы видеть пожертвования в реальном времени прямо в ленте чата.",
            ))
            .text_size(12)
            .text_color(theme.text2);

            for (idx, provider) in DonationProvider::ALL.into_iter().enumerate() {
                let st = states.get(&provider).cloned().unwrap_or_default();
                let has_oauth = oauth_supported[idx];
                let busy = st.connected || st.connecting || st.authorizing;
                let key_input = settings_ui.donation_key_inputs.entry(provider).or_default();
                let auth_hint = match provider {
                    DonationProvider::DonatePay => tr(lang, "API key", "API-ключ"),
                    DonationProvider::Streamlabs => {
                        tr(lang, "Socket API token", "Socket API токен")
                    }
                    _ if has_oauth => tr(lang, "Browser OAuth", "Вход через браузер"),
                    _ => tr(lang, "Access token", "Токен доступа"),
                };
                let icon_sz = (42.0 * provider.brand_icon_scale()).round();

                ui.column()
                    .w_fill()
                    .p(12)
                    .gap(8)
                    .rounded(10)
                    .bg(theme.surface2)
                    .border(1, theme.border)
                    .children(|ui| {
                        ui.row().w_fill().gap(12).items_center().children(|ui| {
                            // 42x42 DonationBrandMark with exact brand plate
                            ui.row()
                                .size(42, 42)
                                .rounded(10)
                                .bg(Color::hex(provider.brand_plate_hex()))
                                .border(1, theme.border)
                                .center()
                                .overflow_hidden()
                                .children(|ui| {
                                    if let Some(bmp) = donation_brand_bitmap(provider) {
                                        ui.image(&bmp).size(icon_sz, icon_sz);
                                    } else {
                                        ui.text(&provider.label()[..2])
                                            .text_size(13)
                                            .font_bold()
                                            .text_color(theme.text);
                                    }
                                });

                            ui.column().fill().gap(2).children(|ui| {
                                ui.text(provider.label())
                                    .text_size(14)
                                    .font_semibold()
                                    .text_color(theme.text);
                                ui.row().gap(6).items_center().children(|ui| {
                                    let dot_c = if st.connected {
                                        Color::hex(0x22C55E)
                                    } else if st.connecting || st.authorizing {
                                        Color::hex(0xF59E0B)
                                    } else if st.error.is_some() {
                                        Color::hex(0xEF4444)
                                    } else {
                                        Color::hex(0x4B5563)
                                    };
                                    ui.row().size(6, 6).rounded_full().bg(dot_c);
                                    let st_text = if st.connected {
                                        tr(lang, "Connected", "Подключено")
                                    } else if st.authorizing {
                                        tr(lang, "Authorizing...", "Авторизация...")
                                    } else if st.connecting {
                                        tr(lang, "Connecting...", "Подключение...")
                                    } else {
                                        auth_hint
                                    };
                                    ui.text(st_text).text_size(11).text_color(theme.text2);
                                });
                            });

                            if busy {
                                if action_button(
                                    ui,
                                    &theme,
                                    if st.connected {
                                        tr(lang, "Disconnect", "Отключить")
                                    } else {
                                        tr(lang, "Cancel", "Отмена")
                                    },
                                    ActionButtonVariant::Danger,
                                    false,
                                )
                                .clicked()
                                {
                                    disconnect_req = Some(provider);
                                }
                            } else if has_oauth {
                                if action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Connect", "Подключить"),
                                    ActionButtonVariant::Accent,
                                    false,
                                )
                                .clicked()
                                {
                                    oauth_connect_req = Some(provider);
                                }
                            } else if provider == DonationProvider::DonatePay
                                && action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Get API key", "Получить API-ключ"),
                                    ActionButtonVariant::Ghost,
                                    false,
                                )
                                .clicked()
                            {
                                open_url_req = Some("https://donatepay.ru/page/api".to_string());
                            } else if provider == DonationProvider::Streamlabs
                                && action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Get Socket token", "Получить Socket токен"),
                                    ActionButtonVariant::Ghost,
                                    false,
                                )
                                .clicked()
                            {
                                open_url_req = Some(
                                    "https://streamlabs.com/dashboard#/settings/api-settings"
                                        .to_string(),
                                );
                            }
                        });

                        // DonatePay API key / Streamlabs Socket token / manual token input when browser OAuth is unset
                        if !busy
                            && (!has_oauth
                                || matches!(
                                    provider,
                                    DonationProvider::DonatePay | DonationProvider::Streamlabs
                                ))
                        {
                            ui.row().w_fill().gap(8).items_center().children(|ui| {
                                ui.row().fill().children(|ui| {
                                    let placeholder = match lang {
                                        Language::En => {
                                            format!("Paste {} {auth_hint}...", provider.label())
                                        }
                                        Language::Ru => {
                                            format!("Вставьте {auth_hint} {}...", provider.label())
                                        }
                                    };
                                    form_input(ui, &theme, key_input, &placeholder);
                                });
                                let disabled = key_input.trim().is_empty();
                                if action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Connect", "Подключить"),
                                    ActionButtonVariant::Accent,
                                    disabled,
                                )
                                .clicked()
                                    && !disabled
                                {
                                    connect_req = Some((provider, key_input.clone()));
                                }
                            });
                        }

                        if st.connected && provider.is_shareable() {
                            let mut share = st.share_with_viewers;
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text(tr(
                                        lang,
                                        "Share donations with viewers",
                                        "Показывать донаты зрителям",
                                    ))
                                    .text_size(12)
                                    .text_color(theme.text);
                                    if switch_toggle(ui, &theme, &mut share, true) {
                                        share_req = Some((provider, share));
                                    }
                                });
                        }

                        if let Some(err) = &st.error {
                            ui.text(err).text_size(11).text_color(theme.danger_text);
                        }
                    });
            }
        },
    );

    if let Some((p, key)) = connect_req {
        runtime.connect_donation_provider(p, key);
        if let Some(buf) = settings_ui.donation_key_inputs.get_mut(&p) {
            buf.clear();
        }
    }
    if let Some(p) = oauth_connect_req {
        runtime.connect_donation_provider_oauth(p);
    }
    if let Some(p) = disconnect_req {
        runtime.disconnect_donation_provider(p);
    }
    if let Some((p, share)) = share_req {
        runtime.set_donation_sharing(p, share);
    }
    if let Some(url) = open_url_req {
        runtime.open_url_in_browser(url);
    }
}

// ============================================================
// Category 13: OBS Overlay
// ============================================================

pub fn render_overlay_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    dirty: bool,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let mut copy_url: Option<String> = None;

    let _ = settings_ui.ensure_draft(&runtime.prefs);
    let draft = settings_ui.draft.as_mut().expect("draft ready");
    let lang = draft.app_settings.language;
    let ov = &mut draft.app_settings.overlay;
    let url = build_overlay_url(ov.port, ov);

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Monitor),
        tr(lang, "OBS Browser Source Overlay", "OBS-оверлей чата"),
        None,
        lang,
        dirty,
        narrow,
        |ui, _| {
            // Generated live URL bar + Copy button
            ui.row()
                .w_fill()
                .px(14)
                .py(10)
                .gap(10)
                .rounded(8)
                .bg(theme.surface2)
                .border(1, theme.border)
                .items_center()
                .children(|ui| {
                    ui.text(&url)
                        .text_size(11)
                        .mono()
                        .text_color(theme.accent.primary)
                        .truncate()
                        .w_fill();
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Copy", "Копировать"),
                        ActionButtonVariant::Accent,
                        false,
                    )
                    .clicked()
                    {
                        copy_url = Some(url.clone());
                    }
                });

            settings_row(
                ui,
                &theme,
                tr(lang, "Local server port", "Порт локального сервера"),
                Some(tr(
                    lang,
                    "HTTP & WebSocket port on 127.0.0.1",
                    "Порт HTTP и WebSocket на 127.0.0.1",
                )),
                narrow,
                |ui| {
                    if settings_small_input(
                        ui,
                        &theme,
                        &mut settings_ui.overlay_port_buf,
                        96.0,
                        "45823",
                    ) && let Ok(p) = settings_ui.overlay_port_buf.trim().parse::<u16>()
                        && p >= 1024
                    {
                        ov.port = p;
                    }
                },
            );
            hairline_h(ui, theme.border);

            settings_row(
                ui,
                &theme,
                tr(lang, "Background color", "Цвет фона"),
                None,
                narrow,
                |ui| {
                    ui.row().w(240).children(|ui| {
                        color_picker_widget(ui, &theme, &mut ov.background, OVERLAY_BG_PRESETS);
                    });
                },
            );
            hairline_h(ui, theme.border);

            settings_row(
                ui,
                &theme,
                tr(lang, "Text color", "Цвет текста"),
                None,
                narrow,
                |ui| {
                    ui.row().w(240).children(|ui| {
                        color_picker_widget(ui, &theme, &mut ov.text_color, OVERLAY_TEXT_PRESETS);
                    });
                },
            );
            hairline_h(ui, theme.border);

            settings_row(
                ui,
                &theme,
                tr(lang, "Font size", "Размер шрифта"),
                Some(&format!("{}px (11–28px)", ov.font_size)),
                narrow,
                |ui| {
                    let mut fs = f32::from(ov.font_size);
                    if slider_bar(ui, &theme, &mut fs, 11.0, 28.0, 160.0) {
                        ov.font_size = fs.round() as u16;
                    }
                },
            );
            hairline_h(ui, theme.border);

            settings_row(
                ui,
                &theme,
                tr(lang, "Font family", "Шрифт оверлея"),
                Some(tr(
                    lang,
                    "CSS font-family (e.g. Inter, sans-serif)",
                    "CSS font-family (например, Inter, sans-serif)",
                )),
                narrow,
                |ui| {
                    ui.row().w(200).children(|ui| {
                        form_input(ui, &theme, &mut ov.font_family, "Inter, sans-serif");
                    });
                },
            );
            hairline_h(ui, theme.border);

            let timeout_hint = if ov.message_timeout == 0 {
                tr(lang, "0s (never auto-hide)", "0 сек (не скрывать)").to_string()
            } else {
                format!("{}s (0–300s)", ov.message_timeout)
            };
            settings_row(
                ui,
                &theme,
                tr(lang, "Message timeout", "Автоскрытие сообщений"),
                Some(&timeout_hint),
                narrow,
                |ui| {
                    let mut secs = ov.message_timeout as f32;
                    if slider_bar(ui, &theme, &mut secs, 0.0, 300.0, 160.0) {
                        ov.message_timeout = secs.round() as u32;
                    }
                },
            );
            hairline_h(ui, theme.border);

            let max_msg_hint = match lang {
                Language::En => format!("{} messages (1–50)", ov.max_messages),
                Language::Ru => format!("Сообщений: {} (1–50)", ov.max_messages),
            };
            settings_row(
                ui,
                &theme,
                tr(lang, "Max visible messages", "Максимум видимых сообщений"),
                Some(&max_msg_hint),
                narrow,
                |ui| {
                    let mut mm = f32::from(ov.max_messages);
                    if slider_bar(ui, &theme, &mut mm, 1.0, 50.0, 160.0) {
                        ov.max_messages = mm.round() as u16;
                    }
                },
            );
            hairline_h(ui, theme.border);

            settings_row(
                ui,
                &theme,
                tr(lang, "Animation", "Анимация"),
                None,
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut ov.animation,
                        &[
                            (OverlayAnimation::Slide, tr(lang, "Slide", "Сдвиг")),
                            (OverlayAnimation::Fade, tr(lang, "Fade", "Плавная")),
                            (OverlayAnimation::None, tr(lang, "None", "Нет")),
                        ],
                    );
                },
            );
            hairline_h(ui, theme.border);

            settings_row(
                ui,
                &theme,
                tr(lang, "Message alignment", "Выравнивание сообщений"),
                None,
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut ov.position,
                        &[
                            (OverlayPosition::Bottom, tr(lang, "Bottom", "Снизу")),
                            (OverlayPosition::Top, tr(lang, "Top", "Сверху")),
                        ],
                    );
                },
            );
            hairline_h(ui, theme.border);

            settings_row(
                ui,
                &theme,
                tr(lang, "Show platform icon", "Показывать иконку платформы"),
                None,
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut ov.show_platform_icon, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(lang, "Show avatars", "Показывать аватары"),
                None,
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut ov.show_avatar, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(lang, "Show badges", "Показывать значки"),
                None,
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut ov.show_badges, false);
                },
            );
        },
    );

    if let Some(u) = copy_url {
        ui.copy_text(&u);
        runtime.push_toast(
            tr(
                lang,
                "Copied OBS overlay URL to clipboard",
                "URL OBS-оверлея скопирован в буфер обмена",
            )
            .to_string(),
            false,
        );
    }
}

// ============================================================
// Category 14: Shortcuts (Legacy + 4-Category / 73-Action Hotkeys)
// ============================================================

fn action_category_label(cat: ActionCategory, lang: Language) -> &'static str {
    match cat {
        ActionCategory::Window => tr(lang, "Window", "Окно"),
        ActionCategory::Split => tr(lang, "Split", "Панель"),
        ActionCategory::SplitInput => tr(lang, "Split Input", "Ввод панели"),
        ActionCategory::PopupWindow => tr(lang, "Popup", "Всплывающее окно"),
    }
}

pub fn render_shortcuts_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    dirty: bool,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    // Capture live key chords if recording is active!
    let captured_chord: Option<String> = if settings_ui.recording_legacy_hotkey.is_some()
        || settings_ui.new_binding_form.recording
    {
        if ui.take_key(Key::Escape) && !ui.input().command && !ui.input().shift {
            settings_ui.recording_legacy_hotkey = None;
            settings_ui.new_binding_form.recording = false;
            None
        } else {
            ui.input()
                .shortcuts
                .first()
                .and_then(format_captured_shortcut)
        }
    } else {
        None
    };

    let _ = settings_ui.ensure_draft(&runtime.prefs);
    let draft = settings_ui.draft.as_mut().expect("draft ready");
    let lang = draft.app_settings.language;
    let hotkeys = &mut draft.app_settings.hotkeys;
    let ab = &mut draft.action_bindings;

    if let Some(chord) = captured_chord {
        if let Some(field) = settings_ui.recording_legacy_hotkey.take() {
            match field {
                LegacyHotkeyField::NewTab => hotkeys.new_tab = chord,
                LegacyHotkeyField::NextTab => hotkeys.next_tab = chord,
                LegacyHotkeyField::PrevTab => hotkeys.prev_tab = chord,
                LegacyHotkeyField::TabSelector => hotkeys.tab_selector = chord,
            }
        } else if settings_ui.new_binding_form.recording {
            let existing: Vec<&str> = settings_ui
                .new_binding_form
                .keys_text
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            if existing.len() < 4 {
                if !settings_ui.new_binding_form.keys_text.is_empty()
                    && !settings_ui.new_binding_form.keys_text.ends_with('\n')
                {
                    settings_ui.new_binding_form.keys_text.push('\n');
                }
                settings_ui.new_binding_form.keys_text.push_str(&chord);
            }
        }
    }

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Sliders),
        tr(
            lang,
            "Shortcuts & Action Hotkeys",
            "Горячие клавиши и действия",
        ),
        None,
        lang,
        dirty,
        narrow,
        |ui, _| {
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Enable legacy navigation shortcuts",
                    "Включить стандартные сочетания навигации",
                ),
                Some(tr(
                    lang,
                    "Keep Ctrl+T, Ctrl+Tab, Alt+Left and Ctrl+L navigation bindings active",
                    "Сохранить активными Ctrl+T, Ctrl+Tab, Alt+Left и Ctrl+L",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut ab.legacy_navigation, false);
                },
            );
            hairline_h(ui, theme.border);

            // 4 Legacy navigation hotkey editors
            for (field, label, current) in [
                (
                    LegacyHotkeyField::NewTab,
                    tr(lang, "New tab", "Новая вкладка"),
                    &hotkeys.new_tab,
                ),
                (
                    LegacyHotkeyField::NextTab,
                    tr(lang, "Next tab", "Следующая вкладка"),
                    &hotkeys.next_tab,
                ),
                (
                    LegacyHotkeyField::PrevTab,
                    tr(lang, "Previous tab", "Предыдущая вкладка"),
                    &hotkeys.prev_tab,
                ),
                (
                    LegacyHotkeyField::TabSelector,
                    tr(lang, "Quick tab switcher", "Быстрый переход по вкладкам"),
                    &hotkeys.tab_selector,
                ),
            ] {
                let is_rec = settings_ui.recording_legacy_hotkey == Some(field);
                settings_row(ui, &theme, label, None, narrow, |ui| {
                    let (_, chip_r) = ui
                        .row()
                        .min_w(120)
                        .px(12)
                        .py(6)
                        .rounded(6)
                        .bg(if is_rec {
                            theme.accent.tint20
                        } else {
                            theme.surface2
                        })
                        .border(
                            1,
                            if is_rec {
                                theme.accent.primary
                            } else {
                                theme.border
                            },
                        )
                        .center()
                        .hover(|s| s.border(1, theme.accent.primary))
                        .children_with_response(|ui| {
                            ui.text(if is_rec {
                                tr(lang, "Press key combo...", "Нажмите сочетание...")
                            } else {
                                current.as_str()
                            })
                            .text_size(12)
                            .mono()
                            .text_color(if is_rec {
                                theme.accent.primary
                            } else {
                                theme.text
                            });
                        });
                    if chip_r.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if chip_r.clicked() {
                        settings_ui.recording_legacy_hotkey =
                            if is_rec { None } else { Some(field) };
                    }
                });
            }

            hairline_h(ui, theme.border);

            // Custom Action Hotkeys list (up to 512) + Add Shortcut inline editor
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.text(match lang {
                        Language::En => format!("Custom action hotkeys ({})", ab.bindings.len()),
                        Language::Ru => format!("Свои сочетания действий ({})", ab.bindings.len()),
                    })
                    .text_size(13)
                    .font_semibold()
                    .text_color(theme.text);
                    if action_button(
                        ui,
                        &theme,
                        if settings_ui.new_binding_form.open {
                            tr(lang, "Cancel", "Отмена")
                        } else {
                            tr(lang, "+ Add shortcut", "+ Добавить сочетание")
                        },
                        ActionButtonVariant::Accent,
                        false,
                    )
                    .clicked()
                    {
                        settings_ui.new_binding_form.open = !settings_ui.new_binding_form.open;
                        settings_ui.new_binding_form.recording = false;
                    }
                });

            if settings_ui.new_binding_form.open {
                let form = &mut settings_ui.new_binding_form;
                ui.column()
                    .w_fill()
                    .p(12)
                    .gap(8)
                    .rounded(8)
                    .bg(theme.surface2)
                    .border(1, theme.border)
                    .children(|ui| {
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            ui.row().fill().children(|ui| {
                                form_input(
                                    ui,
                                    &theme,
                                    &mut form.name,
                                    tr(lang, "Shortcut name", "Название сочетания"),
                                );
                            });
                            switch_toggle(ui, &theme, &mut form.enabled, true);
                        });

                        // 4 Categories
                        if toggle_group(
                            ui,
                            &theme,
                            &mut form.category,
                            &[
                                (ActionCategory::Window, tr(lang, "Window", "Окно")),
                                (ActionCategory::Split, tr(lang, "Split", "Панель")),
                                (
                                    ActionCategory::SplitInput,
                                    tr(lang, "Split Input", "Ввод панели"),
                                ),
                                (
                                    ActionCategory::PopupWindow,
                                    tr(lang, "Popup", "Всплывающее"),
                                ),
                            ],
                        ) {
                            let acts = ActionKind::actions_for_category(form.category);
                            if !acts.contains(&form.action)
                                && let Some(&first) = acts.first()
                            {
                                form.action = first;
                            }
                        }

                        // All actions for selected category (total 73 across 4 categories)
                        ui.flow().w_fill().gap(4).children(|ui| {
                            for &act in ActionKind::actions_for_category(form.category) {
                                let selected = form.action == act;
                                let (_, r) = ui
                                    .row()
                                    .px(7)
                                    .py(3)
                                    .rounded(5)
                                    .bg(if selected {
                                        theme.accent.tint20
                                    } else {
                                        theme.fill
                                    })
                                    .border(
                                        1,
                                        if selected {
                                            theme.accent.primary
                                        } else {
                                            theme.border
                                        },
                                    )
                                    .children_with_response(|ui| {
                                        ui.text(format!("{act:?}")).text_size(10).text_color(
                                            if selected { theme.link } else { theme.text2 },
                                        );
                                    });
                                if r.hovered() {
                                    ui.set_cursor(CursorIcon::Pointer);
                                }
                                if r.clicked() {
                                    form.action = act;
                                }
                            }
                        });

                        // Key sequence + Record keys capture box
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            ui.text(tr(
                                lang,
                                "Key sequence (up to 4 chords, one per line)",
                                "Последовательность клавиш (до 4, по одной на строку)",
                            ))
                            .text_size(11)
                            .text_color(theme.text2);
                            if action_button(
                                ui,
                                &theme,
                                if form.recording {
                                    tr(lang, "Finish recording", "Остановить запись")
                                } else {
                                    tr(lang, "Record keys", "Записать клавиши")
                                },
                                if form.recording {
                                    ActionButtonVariant::Accent
                                } else {
                                    ActionButtonVariant::Default
                                },
                                false,
                            )
                            .clicked()
                            {
                                form.recording = !form.recording;
                            }
                        });
                        if form.recording {
                            ui.row()
                                .w_fill()
                                .p(8)
                                .rounded(6)
                                .bg(theme.accent.tint15)
                                .border(1, theme.accent.primary)
                                .children(|ui| {
                                    ui.text(tr(
                                        lang,
                                        "Listening for key chords... press any combo (Esc stops)",
                                        "Ожидание клавиш... нажмите сочетание (Esc — стоп)",
                                    ))
                                    .text_size(12)
                                    .text_color(theme.link);
                                });
                        }
                        ui.textarea(&mut form.keys_text)
                            .placeholder("ctrl+k\nctrl+s")
                            .multiline(2)
                            .max_rows(4)
                            .w_fill();
                        ui.textarea(&mut form.arguments_text)
                            .placeholder(tr(
                                lang,
                                "Optional arguments (one per line)",
                                "Дополнительные аргументы (по одному на строку)",
                            ))
                            .multiline(2)
                            .max_rows(3)
                            .w_fill();

                        let keys: Vec<String> = form
                            .keys_text
                            .lines()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .take(4)
                            .map(str::to_string)
                            .collect();
                        let can_save = !keys.is_empty() && ab.bindings.len() < 512;
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "Save shortcut", "Сохранить сочетание"),
                            ActionButtonVariant::Accent,
                            !can_save,
                        )
                        .clicked()
                            && can_save
                        {
                            let name = if form.name.trim().is_empty() {
                                format!("{:?}", form.action)
                            } else {
                                form.name.trim().to_string()
                            };
                            let args: Vec<String> = form
                                .arguments_text
                                .lines()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .collect();
                            ab.bindings.push(ActionBinding {
                                id: format!("act-{}", Uuid::new_v4()),
                                name,
                                enabled: form.enabled,
                                category: form.category,
                                action: form.action,
                                keys,
                                arguments: args,
                            });
                            form.open = false;
                            form.recording = false;
                            form.name.clear();
                            form.keys_text.clear();
                            form.arguments_text.clear();
                        }
                    });
            }

            let mut remove_idx: Option<usize> = None;
            for (idx, b) in ab.bindings.iter_mut().enumerate() {
                ui.row()
                    .w_fill()
                    .px(10)
                    .py(8)
                    .gap(10)
                    .rounded(7)
                    .bg(theme.surface2)
                    .border(1, theme.border)
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        switch_toggle(ui, &theme, &mut b.enabled, true);
                        ui.column().fill().gap(2).children(|ui| {
                            ui.row().gap(6).items_center().children(|ui| {
                                ui.text(&b.name)
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(theme.text);
                                ui.text(format!(
                                    "{} · {:?}",
                                    action_category_label(b.category, lang),
                                    b.action
                                ))
                                .text_size(11)
                                .text_color(theme.text2);
                                if !b.enabled {
                                    ui.text(tr(lang, "(disabled)", "(отключено)"))
                                        .text_size(10)
                                        .text_color(theme.warning_text);
                                }
                            });
                            ui.text(b.keys.join(" -> "))
                                .text_size(11)
                                .mono()
                                .text_color(theme.link);
                        });
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "Remove", "Удалить"),
                            ActionButtonVariant::Danger,
                            false,
                        )
                        .clicked()
                        {
                            remove_idx = Some(idx);
                        }
                    });
            }
            if let Some(i) = remove_idx {
                ab.bindings.remove(i);
            }
        },
    );
}

// ============================================================
// Category 15: Twitch Session (Channel Points Device + Manual Web OAuth)
// ============================================================

pub fn render_twitch_session_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    lang: Language,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let points_session = runtime.twitch_points_session.clone();
    let web_session = runtime.twitch_web_session.clone();

    let mut connect_points = false;
    let mut disconnect_points = false;
    let mut paste_web_token = false;
    let mut disconnect_web = false;

    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::ChannelPoints),
        tr(lang, "Twitch Session", "Сессия Twitch"),
        None,
        lang,
        false,
        narrow,
        |ui, _| {
            // Channel Points Android TV Device Session
            let points_hint = match &points_session {
                Some(s) => match lang {
                    Language::En => format!("Connected as @{}", s.username),
                    Language::Ru => format!("Подключено как @{}", s.username),
                },
                None => tr(
                    lang,
                    "Not connected (uses Android TV device code flow for Channel Points redemptions)",
                    "Не подключено (авторизация по коду устройства Android TV для наград за баллы канала)",
                )
                .to_string(),
            };
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Channel Points device session",
                    "Сессия устройства для баллов канала",
                ),
                Some(&points_hint),
                narrow,
                |ui| {
                    if points_session.is_some() {
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "Disconnect", "Отключить"),
                            ActionButtonVariant::Danger,
                            false,
                        )
                        .clicked()
                        {
                            disconnect_points = true;
                        }
                    } else if action_button(
                        ui,
                        &theme,
                        tr(lang, "Connect Channel Points", "Подключить баллы канала"),
                        ActionButtonVariant::Accent,
                        false,
                    )
                    .clicked()
                    {
                        connect_points = true;
                    }
                },
            );

            hairline_h(ui, theme.border);

            // Manual Twitch Web OAuth Session
            let web_hint = match &web_session {
                Some(s) => match lang {
                    Language::En => format!("Connected as @{}", s.username),
                    Language::Ru => format!("Подключено как @{}", s.username),
                },
                None => tr(
                    lang,
                    "Not connected (copy auth-token cookie from twitch.tv and paste from clipboard)",
                    "Не подключено (скопируйте cookie auth-token с twitch.tv и вставьте из буфера)",
                )
                .to_string(),
            };
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Manual Twitch Web OAuth session",
                    "Веб-сессия Twitch (вручную)",
                ),
                Some(&web_hint),
                narrow,
                |ui| {
                    ui.row().gap(8).children(|ui| {
                        if action_button(
                            ui,
                            &theme,
                            tr(
                                lang,
                                "Paste token from clipboard",
                                "Вставить токен из буфера",
                            ),
                            ActionButtonVariant::Accent,
                            false,
                        )
                        .clicked()
                        {
                            paste_web_token = true;
                        }
                        if web_session.is_some()
                            && action_button(
                                ui,
                                &theme,
                                tr(lang, "Disconnect", "Отключить"),
                                ActionButtonVariant::Danger,
                                false,
                            )
                            .clicked()
                        {
                            disconnect_web = true;
                        }
                    });
                },
            );
        },
    );

    if connect_points {
        runtime.connect_twitch_points();
    }
    if disconnect_points {
        runtime.disconnect_twitch_points();
    }
    if paste_web_token {
        if let Some(clip) = ui.clipboard_text() {
            runtime.set_twitch_web_session_token(clip);
        } else {
            runtime.push_toast(
                tr(lang, "Clipboard is empty", "Буфер обмена пуст").to_string(),
                true,
            );
        }
    }
    if disconnect_web {
        runtime.disconnect_twitch_web_session();
    }
}
