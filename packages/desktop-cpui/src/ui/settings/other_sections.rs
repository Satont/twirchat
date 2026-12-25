use std::sync::OnceLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use cpui::{Bitmap, Color, CursorIcon, Key, Ui};
use uuid::Uuid;

use crate::assets::{UiIcon, donation_brand_marks, rasterize_color_svg};
use crate::integrations::{DonationProvider, build_overlay_url};
use crate::model::{
    ActionBinding, ActionCategory, ActionKind, ChannelTranslationOverride, CustomCommand,
    DEFAULT_WARN_REASON, EmoteProvider, MAX_MODERATION_BUTTONS, ModerationButtonConfig,
    OutgoingTranslationMode, OverlayAnimation, OverlayPosition, Platform, StreamerMode,
    TranslationProvider, default_moderation_buttons,
};
use crate::runtime::AppRuntime;
use crate::ui::settings::{
    LegacyHotkeyField, SettingsUiState, format_captured_shortcut, settings_row,
    settings_section_card, settings_small_input,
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

fn donation_brand_bitmap(provider: DonationProvider) -> Option<Bitmap> {
    static DA: OnceLock<Option<Bitmap>> = OnceLock::new();
    static DP: OnceLock<Option<Bitmap>> = OnceLock::new();
    static DX: OnceLock<Option<Bitmap>> = OnceLock::new();
    static MA: OnceLock<Option<Bitmap>> = OnceLock::new();
    let marks = donation_brand_marks();
    match provider {
        DonationProvider::DonationAlerts => DA
            .get_or_init(|| rasterize_color_svg(&marks.donation_alerts_svg, 64, 64).ok())
            .clone(),
        DonationProvider::DonatePay => DP
            .get_or_init(|| rasterize_color_svg(&marks.donate_pay_svg, 64, 64).ok())
            .clone(),
        DonationProvider::DonateX => DX
            .get_or_init(|| rasterize_color_svg(&marks.donate_x_svg, 64, 64).ok())
            .clone(),
        DonationProvider::MemeAlerts => MA
            .get_or_init(|| {
                let raw = marks
                    .meme_alerts_png_base64
                    .split_once(',')
                    .map_or(marks.meme_alerts_png_base64.as_str(), |(_, b)| b);
                let bytes = BASE64.decode(raw.trim()).ok()?;
                Bitmap::from_png(&bytes).ok()
            })
            .clone(),
    }
}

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
    let em = &mut draft.emote_preferences;

    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Smile),
        "Emotes & Cosmetics",
        dirty,
        narrow,
        |ui, _| {
            // Provider precedence & enable switches
            ui.column().w_fill().gap(6).children(|ui| {
                ui.text("Provider precedence & availability")
                    .text_size(13)
                    .font_semibold()
                    .text_color(theme.text);
                ui.text("Higher providers take priority when two providers share an emote name.")
                    .text_size(11)
                    .text_color(theme.text2);

                let mut swap: Option<(usize, usize)> = None;
                let len = em.precedence.len();
                for idx in 0..len {
                    let prov = em.precedence[idx];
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
                                        "Up",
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
                                        "Down",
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

            // 6 behavior switches
            for (label, hint, flag) in [
                (
                    "Zero-width emotes",
                    "Layer zero-width overlay emotes on top of the previous emote",
                    &mut em.zero_width,
                ),
                (
                    "Emote modifiers",
                    "Apply wide, flip, rotate, rainbow and modifier effects",
                    &mut em.modifiers,
                ),
                (
                    "Personal emote sets",
                    "Render 7TV/BTTV/FFZ personal user emotes in chat",
                    &mut em.personal,
                ),
                (
                    "Provider badges",
                    "Show 7TV, BetterTTV, and FrankerFaceZ user badges",
                    &mut em.badges,
                ),
                (
                    "7TV name paints",
                    "Render 7TV gradient and drop-shadow username paints",
                    &mut em.paints,
                ),
                (
                    "Emoji shortcode completion",
                    "Suggest Unicode emojis when typing :shortcodes: in composer",
                    &mut em.emoji_completion,
                ),
            ] {
                settings_row(ui, &theme, label, Some(hint), narrow, |ui| {
                    switch_toggle(ui, &theme, flag, false);
                });
                hairline_h(ui, theme.border);
            }

            // 5 community badge provider switches
            ui.text("Community badge providers")
                .text_size(13)
                .font_semibold()
                .text_color(theme.text);
            for (label, flag) in [
                ("FFZ:AP badges", &mut em.community_badges.ffzap),
                ("DankChat badges", &mut em.community_badges.dankchat),
                ("Chatsen badges", &mut em.community_badges.chatsen),
                ("Homies Custom badges", &mut em.community_badges.homies),
                ("Twir badges", &mut em.community_badges.twir),
            ] {
                settings_row(ui, &theme, label, None, narrow, |ui| {
                    switch_toggle(ui, &theme, flag, true);
                });
            }

            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                "Send 7TV presence",
                Some("Share active channel presence with 7TV so others see your cosmetics"),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut em.send_presence, false);
                },
            );
            hairline_h(ui, theme.border);
            let fav_count = em.favorites.len();
            settings_row(
                ui,
                &theme,
                "Favorite emotes",
                Some(&format!("{fav_count} saved favorite emotes")),
                narrow,
                |ui| {
                    if action_button(
                        ui,
                        &theme,
                        "Clear favorites",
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
    let sm = &mut draft.streamer_mode;
    let active_now = match sm.mode {
        StreamerMode::On => true,
        StreamerMode::Off => false,
        StreamerMode::Auto => obs_streaming,
    };

    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Lock),
        "Streamer Mode & Privacy",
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
                        "Streamer Mode is currently ACTIVE"
                    } else {
                        "Streamer Mode is currently inactive"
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
                "Streamer mode activation",
                Some("Auto activates automatically when OBS Remote is live"),
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut sm.mode,
                        &[
                            (StreamerMode::Auto, "Auto"),
                            (StreamerMode::On, "On"),
                            (StreamerMode::Off, "Off"),
                        ],
                    );
                },
            );
            hairline_h(ui, theme.border);

            for (label, flag) in [
                (
                    "Hide user card avatars & banners",
                    &mut sm.hide_usercard_avatars,
                ),
                (
                    "Hide link thumbnails & image previews",
                    &mut sm.hide_link_thumbnails,
                ),
                ("Hide moderation actions & logs", &mut sm.hide_mod_actions),
                (
                    "Hide restricted / suspicious user messages",
                    &mut sm.hide_restricted_users,
                ),
                ("Mute mention & highlight sounds", &mut sm.mute_mentions),
                ("Suppress inline whispers", &mut sm.suppress_inline_whispers),
                ("Hide blocked term text", &mut sm.hide_blocked_term_text),
                (
                    "Hide viewer count & stream duration",
                    &mut sm.hide_viewer_count_and_duration,
                ),
                (
                    "Suppress live notifications",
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
    let tr = &mut draft.translation;

    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Globe),
        "Translation",
        dirty,
        narrow,
        |ui, _| {
            settings_row(
                ui,
                &theme,
                "Translation provider",
                Some("Select a free or API-keyed translation backend"),
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut tr.provider,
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
            if tr.provider == TranslationProvider::Libretranslate {
                let mut ep = tr.libre_endpoint.clone().unwrap_or_default();
                settings_row(
                    ui,
                    &theme,
                    "LibreTranslate endpoint",
                    Some("Default: https://libretranslate.com"),
                    narrow,
                    |ui| {
                        ui.row().w(260).children(|ui| {
                            if form_input(ui, &theme, &mut ep, "https://libretranslate.com")
                                .changed()
                            {
                                let t = ep.trim().to_string();
                                tr.libre_endpoint = (!t.is_empty()).then_some(t);
                            }
                        });
                    },
                );
                hairline_h(ui, theme.border);
            }
            if tr.provider == TranslationProvider::Azure {
                let mut ep = tr.azure_endpoint.clone().unwrap_or_default();
                let mut reg = tr.azure_region.clone().unwrap_or_default();
                settings_row(ui, &theme, "Azure endpoint", None, narrow, |ui| {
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
                            tr.azure_endpoint = (!t.is_empty()).then_some(t);
                        }
                    });
                });
                settings_row(ui, &theme, "Azure region", None, narrow, |ui| {
                    ui.row().w(180).children(|ui| {
                        if form_input(ui, &theme, &mut reg, "westeurope").changed() {
                            let t = reg.trim().to_string();
                            tr.azure_region = (!t.is_empty()).then_some(t);
                        }
                    });
                });
                hairline_h(ui, theme.border);
            }
            if matches!(
                tr.provider,
                TranslationProvider::Deepl
                    | TranslationProvider::Libretranslate
                    | TranslationProvider::GoogleCloud
                    | TranslationProvider::Azure
            ) {
                settings_row(
                    ui,
                    &theme,
                    "Encrypted API key",
                    Some(if has_key {
                        "API key stored encrypted in local SQLite vault"
                    } else {
                        "No API key stored yet for this provider"
                    }),
                    narrow,
                    |ui| {
                        ui.row().gap(8).children(|ui| {
                            if action_button(
                                ui,
                                &theme,
                                if has_key {
                                    "Replace key from clipboard"
                                } else {
                                    "Paste key from clipboard"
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
                                    "Remove key",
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
                "Source / Target languages",
                Some("ISO language codes (use 'auto' for source auto-detection)"),
                narrow,
                |ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        settings_small_input(ui, &theme, &mut tr.source_language, 80.0, "auto");
                        ui.text("->").text_size(12).text_color(theme.text2);
                        settings_small_input(ui, &theme, &mut tr.target_language, 80.0, "en");
                        if action_button(
                            ui,
                            &theme,
                            if settings_ui.show_lang_suggestions {
                                "Hide codes"
                            } else {
                                "Suggestions"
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
                        "Filter language suggestions...",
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
                                tr.target_language = code.to_string();
                            }
                        }
                    });
                });
            }
            hairline_h(ui, theme.border);

            settings_row(
                ui,
                &theme,
                "Auto-translate incoming messages",
                None,
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut tr.auto_incoming, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                "Decode Morse code automatically",
                Some("Detect and decode International Morse code in chat"),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut tr.decode_morse, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                "Outgoing message translation",
                None,
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut tr.outgoing_mode,
                        &[
                            (OutgoingTranslationMode::Off, "Off"),
                            (OutgoingTranslationMode::Preview, "Preview"),
                            (OutgoingTranslationMode::Send, "Send"),
                        ],
                    );
                },
            );
            hairline_h(ui, theme.border);

            // Per-channel overrides
            ui.column().w_fill().py(6).gap(8).children(|ui| {
                ui.text("Per-channel overrides")
                    .text_size(13)
                    .font_semibold()
                    .text_color(theme.text);
                let mut remove_idx: Option<usize> = None;
                for (idx, ov) in tr.channels.iter_mut().enumerate() {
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
                                        "Remove",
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
                                ui.text("Incoming").text_size(11).text_color(theme.text2);
                                if toggle_group(
                                    ui,
                                    &theme,
                                    &mut inc,
                                    &[(0, "Inherit"), (1, "On"), (2, "Off")],
                                ) {
                                    ov.incoming = match inc {
                                        1 => Some(true),
                                        2 => Some(false),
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
                    tr.channels.remove(i);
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
                        form_input(ui, &theme, &mut settings_ui.new_tr_channel, "channel login");
                    });
                    let disabled = settings_ui.new_tr_channel.trim().is_empty();
                    if action_button(ui, &theme, "Add", ActionButtonVariant::Default, disabled)
                        .clicked()
                        && !disabled
                    {
                        let slug = settings_ui
                            .new_tr_platform
                            .normalize_channel_slug(&settings_ui.new_tr_channel);
                        if !slug.is_empty() {
                            tr.channels.push(ChannelTranslationOverride {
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
            runtime.push_toast("Clipboard is empty".to_string(), true);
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
    let app = &mut draft.app_settings;
    let mod_s = &mut draft.moderation_settings;

    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Ban),
        "Moderation Controls",
        dirty,
        narrow,
        |ui, _| {
            settings_row(
                ui,
                &theme,
                "Show moderation rail",
                Some("Display left-edge drag-to-timeout/ban rail on chat rows"),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.show_moderation_rail, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                "Show inline moderation buttons",
                Some("Render quick Ban/Timeout/Warn/Delete buttons directly inside chat rows"),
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
                    ui.text("Sample message preview")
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
                    ui.text(format!(
                        "Inline buttons ({}/{MAX_MODERATION_BUTTONS})",
                        app.moderation_buttons.len()
                    ))
                    .text_size(13)
                    .font_semibold()
                    .text_color(theme.text);
                    ui.row().gap(6).children(|ui| {
                        let can_add = app.moderation_buttons.len() < MAX_MODERATION_BUTTONS;
                        if action_button(
                            ui,
                            &theme,
                            "+ Add button",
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
                            "Reset to defaults",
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
            for idx in 0..len {
                let bid = mod_btn_id(&app.moderation_buttons[idx]).to_string();
                let is_open = settings_ui.expanded_mod_btn_id.as_deref() == Some(bid.as_str());
                let chip = mod_btn_chip_label(&app.moderation_buttons[idx]);

                ui.key(bid.as_str(), |ui| {
                    ui.column()
                        .w_fill()
                        .p(10)
                        .gap(8)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .children(|ui| {
                            let btn = &mut app.moderation_buttons[idx];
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
                                                "Up",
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
                                                "Down",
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
                                            if is_open { "Collapse" } else { "Edit" },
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
                                            "Delete",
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
                                        (ModBtnActionKind::Ban, "Ban"),
                                        (ModBtnActionKind::Timeout, "Timeout"),
                                        (ModBtnActionKind::Warn, "Warn"),
                                        (ModBtnActionKind::DeleteMessage, "Delete"),
                                        (ModBtnActionKind::Unban, "Unban"),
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
                                if form_input(ui, &theme, &mut lbl_buf, "Custom label (optional)")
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
                                            ui.text("Seconds")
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
                                        if form_input(ui, &theme, &mut r_buf, "Reason (optional)")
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
                                            "Ban reason (optional)",
                                        )
                                        .changed()
                                        {
                                            let t = r_buf.trim().to_string();
                                            *reason = (!t.is_empty()).then_some(t);
                                        }
                                    }
                                    ModerationButtonConfig::Warn { reason, .. } => {
                                        form_input(ui, &theme, reason, "Warning reason (required)");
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
            ui.text("User Card Timeout Presets (8 slots)")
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

            ui.text("Quick moderation reasons (one per line)")
                .text_size(12)
                .text_color(theme.text2);
            if ui
                .textarea(&mut settings_ui.mod_reasons_buf)
                .placeholder("Spam\nSelf-promotion\nRespect chat rules")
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
                "Default moderation reason",
                None,
                narrow,
                |ui| {
                    ui.row().w(260).children(|ui| {
                        form_input(
                            ui,
                            &theme,
                            &mut mod_s.default_reason,
                            "Optional default reason",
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

    // Custom Slash Commands
    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Code),
        "Custom Slash Commands",
        dirty,
        narrow,
        |ui, _| {
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.text("Supports placeholders: {user.name}, {1}, {channel.name}")
                        .text_size(11)
                        .text_color(theme.text2);
                    if action_button(
                        ui,
                        &theme,
                        "+ Add command",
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
                ui.text("No custom slash commands yet.")
                    .text_size(12)
                    .text_color(theme.text2);
            }
            for idx in 0..len {
                let cid = draft.custom_commands[idx].id.clone();
                let is_open = settings_ui.expanded_cmd_id.as_deref() == Some(cid.as_str());
                let cmd = &mut draft.custom_commands[idx];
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
                                                "Up",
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
                                                "Down",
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
                                            if is_open { "Collapse" } else { "Edit" },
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
                                            "Delete",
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
                                form_input(ui, &theme, &mut cmd.name, "Command trigger (no /)");
                                ui.textarea(&mut cmd.template)
                                    .placeholder("Template using {user.name}, {1}, {channel.name}")
                                    .multiline(2)
                                    .max_rows(4)
                                    .w_fill();
                                let mut plat_choice: u8 = match cmd.platform {
                                    None => 0,
                                    Some(Platform::Twitch) => 1,
                                    Some(Platform::Kick) => 2,
                                    Some(Platform::YouTube) => 3,
                                    Some(Platform::VkPlay) => 4,
                                };
                                if toggle_group(
                                    ui,
                                    &theme,
                                    &mut plat_choice,
                                    &[
                                        (0, "All"),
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
                                if form_input(ui, &theme, &mut ch_buf, "Channel scope (optional)")
                                    .changed()
                                {
                                    let t = ch_buf.trim().to_string();
                                    cmd.channel = (!t.is_empty()).then_some(t);
                                }
                                ui.row().gap(6).items_center().children(|ui| {
                                    switch_toggle(ui, &theme, &mut cmd.show_in_message_menu, true);
                                    ui.text("Show in message context menu")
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
    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Sparkle),
        "Bot Command Autocomplete",
        false,
        narrow,
        |ui, _| {
            let app = &mut draft.app_settings;
            for (label, flag) in [
                ("JeetBot integration", &mut app.jeetbot_integration_enabled),
                (
                    "Fossabot integration",
                    &mut app.fossabot_integration_enabled,
                ),
                (
                    "Nightbot integration",
                    &mut app.nightbot_integration_enabled,
                ),
                ("PotatBotat integration", &mut app.potat_integration_enabled),
                ("Supibot integration", &mut app.supibot_integration_enabled),
            ] {
                settings_row(ui, &theme, label, None, narrow, |ui| {
                    switch_toggle(ui, &theme, flag, false);
                });
            }
        },
    );

    // External Stream Players (custom e.g. mpv + streamlink)
    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Play),
        "External Stream Players",
        false,
        narrow,
        |ui, _| {
            let pl = &mut draft.player_settings;
            ui.text("Custom player executable (e.g. /usr/bin/mpv)")
                .text_size(12)
                .text_color(theme.text2);
            form_input(ui, &theme, &mut pl.custom.executable, "/usr/bin/mpv");
            ui.text("Custom player arguments (one per line; supports {url})")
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
            ui.text("Streamlink executable")
                .text_size(12)
                .text_color(theme.text2);
            form_input(ui, &theme, &mut pl.streamlink.executable, "streamlink");
            ui.text("Streamlink arguments (one per line)")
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
    let app = &mut draft.app_settings;

    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Sparkle),
        "Twir Integration",
        dirty,
        narrow,
        |ui, _| {
            settings_row(
                ui,
                &theme,
                "Twir bot command autocomplete",
                Some("Fetch channel commands from Twir for composer autocomplete"),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.twir_integration_enabled, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                "Twir Now Playing banner",
                Some("Display the channel's currently playing song above chat"),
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
    let plugins = runtime.installed_plugins.clone();
    let mut toggle_id: Option<String> = None;
    let mut retry_id: Option<String> = None;
    let mut remove_id: Option<String> = None;
    let mut install_src: Option<String> = None;

    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Sliders),
        "Plugins",
        false,
        narrow,
        |ui, _| {
            ui.text(
                "Install a local TwirChat JSON-RPC 2.0 plugin by directory or manifest.json path.",
            )
            .text_size(12)
            .text_color(theme.text2);

            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.row().fill().children(|ui| {
                    let r = form_input(
                        ui,
                        &theme,
                        &mut settings_ui.plugin_source_input,
                        "/path/to/plugin/manifest.json",
                    );
                    if r.submitted() && !settings_ui.plugin_source_input.trim().is_empty() {
                        install_src = Some(settings_ui.plugin_source_input.clone());
                    }
                });
                let disabled = settings_ui.plugin_source_input.trim().is_empty();
                if action_button(ui, &theme, "Install", ActionButtonVariant::Accent, disabled)
                    .clicked()
                    && !disabled
                {
                    install_src = Some(settings_ui.plugin_source_input.clone());
                }
            });

            hairline_h(ui, theme.border);

            if plugins.is_empty() {
                ui.text("No plugins installed.")
                    .text_size(12)
                    .text_color(theme.text2);
            } else {
                for p in &plugins {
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
                                            ui.text(format!("v{}", p.version))
                                                .text_size(11)
                                                .text_color(theme.text2);
                                            ui.row()
                                                .px(6)
                                                .py(1)
                                                .rounded(999)
                                                .bg(theme.fill)
                                                .children(|ui| {
                                                    ui.text(&p.status)
                                                        .text_size(10)
                                                        .font_bold()
                                                        .text_color(if p.status == "running" {
                                                            theme.success_text
                                                        } else if p.status == "error" {
                                                            theme.danger_text
                                                        } else {
                                                            theme.text2
                                                        });
                                                });
                                        });
                                        ui.text(&p.source)
                                            .text_size(11)
                                            .text_color(theme.text2)
                                            .truncate();
                                    });
                                    ui.row().gap(6).children(|ui| {
                                        if action_button(
                                            ui,
                                            &theme,
                                            if p.enabled { "Disable" } else { "Enable" },
                                            ActionButtonVariant::Default,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            toggle_id = Some(p.id.clone());
                                        }
                                        if p.status == "error"
                                            && action_button(
                                                ui,
                                                &theme,
                                                "Retry",
                                                ActionButtonVariant::Accent,
                                                false,
                                            )
                                            .clicked()
                                        {
                                            retry_id = Some(p.id.clone());
                                        }
                                        if action_button(
                                            ui,
                                            &theme,
                                            "Remove",
                                            ActionButtonVariant::Danger,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            remove_id = Some(p.id.clone());
                                        }
                                    });
                                });
                            if let Some(err) = &p.error {
                                ui.text(err).text_size(11).text_color(theme.danger_text);
                            }
                        });
                }
            }
        },
    );

    if let Some(src) = install_src {
        runtime.install_plugin_from_source(&src);
        settings_ui.plugin_source_input.clear();
    }
    if let Some(id) = toggle_id {
        runtime.toggle_plugin_enabled(&id);
    }
    if let Some(id) = retry_id {
        runtime.start_installed_plugin(&id);
    }
    if let Some(id) = remove_id {
        runtime.remove_plugin(&id);
    }
}

// ============================================================
// Category 11: Integrations
// ============================================================

pub fn render_integrations_category(ui: &mut Ui<'_>, runtime: &mut AppRuntime, narrow: bool) {
    let theme = runtime.resolved_theme;
    let active_platforms = runtime.active_accounts.len();
    let connected_donations = runtime
        .donation_states
        .values()
        .filter(|s| s.connected)
        .count();
    let obs_connected = runtime.obs_snapshot.as_ref().is_some_and(|s| s.connected);

    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Link),
        "Integrations Overview",
        false,
        narrow,
        |ui, _| {
            ui.text("Summary of connected services across TwirChat desktop.")
                .text_size(12)
                .text_color(theme.text2);
            ui.row().w_fill().gap(10).children(|ui| {
                for (title, value) in [
                    ("Streaming Accounts", format!("{active_platforms} active")),
                    (
                        "Donation Providers",
                        format!("{connected_donations} connected"),
                    ),
                    (
                        "OBS WebSocket",
                        if obs_connected {
                            "Connected".to_string()
                        } else {
                            "Disconnected".to_string()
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
    let states = runtime.donation_states.clone();
    let mut connect_req: Option<(DonationProvider, String)> = None;
    let mut disconnect_req: Option<DonationProvider> = None;
    let mut share_req: Option<(DonationProvider, bool)> = None;
    let mut open_url_req: Option<String> = None;

    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Gift),
        "Donation Alerts",
        false,
        narrow,
        |ui, _| {
            ui.text("Connect donation alert providers to display real-time donations directly in your Home chat feed.")
                .text_size(12)
                .text_color(theme.text2);

            for provider in DonationProvider::ALL {
                let st = states.get(&provider).cloned().unwrap_or_default();
                let key_input = settings_ui.donation_key_inputs.entry(provider).or_default();
                let auth_hint = match provider {
                    DonationProvider::DonatePay => "API key",
                    _ => "Access token / API key",
                };

                ui.column()
                    .w_fill()
                    .p(12)
                    .gap(8)
                    .rounded(10)
                    .bg(theme.surface2)
                    .border(1, theme.border)
                    .children(|ui| {
                        ui.row().w_fill().gap(12).items_center().children(|ui| {
                            // 42x42 DonationBrandMark
                            ui.row()
                                .size(42, 42)
                                .rounded(10)
                                .bg(theme.surface)
                                .border(1, theme.border)
                                .center()
                                .overflow_hidden()
                                .children(|ui| {
                                    if let Some(bmp) = donation_brand_bitmap(provider) {
                                        ui.image(&bmp).size(34, 34);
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
                                    } else if st.connecting {
                                        Color::hex(0xF59E0B)
                                    } else if st.error.is_some() {
                                        Color::hex(0xEF4444)
                                    } else {
                                        Color::hex(0x4B5563)
                                    };
                                    ui.row().size(6, 6).rounded_full().bg(dot_c);
                                    let st_text = if st.connected {
                                        "Connected"
                                    } else if st.connecting {
                                        "Connecting..."
                                    } else {
                                        auth_hint
                                    };
                                    ui.text(st_text).text_size(11).text_color(theme.text2);
                                });
                            });

                            if st.connected || st.connecting {
                                if action_button(
                                    ui,
                                    &theme,
                                    if st.connecting {
                                        "Cancel"
                                    } else {
                                        "Disconnect"
                                    },
                                    ActionButtonVariant::Danger,
                                    false,
                                )
                                .clicked()
                                {
                                    disconnect_req = Some(provider);
                                }
                            } else if provider == DonationProvider::DonatePay
                                && action_button(
                                    ui,
                                    &theme,
                                    "Get API key",
                                    ActionButtonVariant::Ghost,
                                    false,
                                )
                                .clicked()
                            {
                                open_url_req = Some("https://donatepay.ru/page/api".to_string());
                            }
                        });

                        if !st.connected && !st.connecting {
                            ui.row().w_fill().gap(8).items_center().children(|ui| {
                                ui.row().fill().children(|ui| {
                                    form_input(
                                        ui,
                                        &theme,
                                        key_input,
                                        &format!("Paste {} {auth_hint}...", provider.label()),
                                    );
                                });
                                let disabled = key_input.trim().is_empty();
                                if action_button(
                                    ui,
                                    &theme,
                                    "Connect",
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

                        if st.connected {
                            let mut share = st.share_with_viewers;
                            ui.row()
                                .w_fill()
                                .justify_between()
                                .items_center()
                                .children(|ui| {
                                    ui.text("Share donations with viewers")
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
    let ov = &mut draft.app_settings.overlay;
    let url = build_overlay_url(ov.port, ov);

    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Monitor),
        "OBS Browser Source Overlay",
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
                    if action_button(ui, &theme, "Copy", ActionButtonVariant::Accent, false)
                        .clicked()
                    {
                        copy_url = Some(url.clone());
                    }
                });

            settings_row(
                ui,
                &theme,
                "Local server port",
                Some("HTTP & WebSocket port on 127.0.0.1"),
                narrow,
                |ui| {
                    if settings_small_input(
                        ui,
                        &theme,
                        &mut settings_ui.overlay_port_buf,
                        96.0,
                        "45820",
                    ) && let Ok(p) = settings_ui.overlay_port_buf.trim().parse::<u16>()
                        && p >= 1024
                    {
                        ov.port = p;
                    }
                },
            );
            hairline_h(ui, theme.border);

            settings_row(ui, &theme, "Background color", None, narrow, |ui| {
                ui.row().w(240).children(|ui| {
                    color_picker_widget(ui, &theme, &mut ov.background, OVERLAY_BG_PRESETS);
                });
            });
            hairline_h(ui, theme.border);

            settings_row(ui, &theme, "Text color", None, narrow, |ui| {
                ui.row().w(240).children(|ui| {
                    color_picker_widget(ui, &theme, &mut ov.text_color, OVERLAY_TEXT_PRESETS);
                });
            });
            hairline_h(ui, theme.border);

            settings_row(
                ui,
                &theme,
                "Font size",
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
                "Max visible messages",
                Some(&format!("{} messages (1–50)", ov.max_messages)),
                narrow,
                |ui| {
                    let mut mm = f32::from(ov.max_messages);
                    if slider_bar(ui, &theme, &mut mm, 1.0, 50.0, 160.0) {
                        ov.max_messages = mm.round() as u16;
                    }
                },
            );
            hairline_h(ui, theme.border);

            settings_row(ui, &theme, "Animation", None, narrow, |ui| {
                toggle_group(
                    ui,
                    &theme,
                    &mut ov.animation,
                    &[
                        (OverlayAnimation::Slide, "Slide"),
                        (OverlayAnimation::Fade, "Fade"),
                        (OverlayAnimation::None, "None"),
                    ],
                );
            });
            hairline_h(ui, theme.border);

            settings_row(ui, &theme, "Message alignment", None, narrow, |ui| {
                toggle_group(
                    ui,
                    &theme,
                    &mut ov.position,
                    &[
                        (OverlayPosition::Bottom, "Bottom"),
                        (OverlayPosition::Top, "Top"),
                    ],
                );
            });
            hairline_h(ui, theme.border);

            settings_row(ui, &theme, "Show platform icon", None, narrow, |ui| {
                switch_toggle(ui, &theme, &mut ov.show_platform_icon, false);
            });
            hairline_h(ui, theme.border);
            settings_row(ui, &theme, "Show avatars", None, narrow, |ui| {
                switch_toggle(ui, &theme, &mut ov.show_avatar, false);
            });
            hairline_h(ui, theme.border);
            settings_row(ui, &theme, "Show badges", None, narrow, |ui| {
                switch_toggle(ui, &theme, &mut ov.show_badges, false);
            });
        },
    );

    if let Some(u) = copy_url {
        ui.copy_text(&u);
        runtime.push_toast("Copied OBS overlay URL to clipboard".to_string(), false);
    }
}

// ============================================================
// Category 14: Shortcuts (Legacy + 4-Category / 73-Action Hotkeys)
// ============================================================

fn action_category_label(cat: ActionCategory) -> &'static str {
    match cat {
        ActionCategory::Window => "Window",
        ActionCategory::Split => "Split",
        ActionCategory::SplitInput => "Split Input",
        ActionCategory::PopupWindow => "Popup",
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
        if ui.key_pressed(Key::Escape) && !ui.input().command && !ui.input().shift {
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

    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Sliders),
        "Shortcuts & Action Hotkeys",
        dirty,
        narrow,
        |ui, _| {
            settings_row(
                ui,
                &theme,
                "Enable legacy navigation shortcuts",
                Some("Keep Ctrl+T, Ctrl+Tab, Alt+Left and Ctrl+L navigation bindings active"),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut ab.legacy_navigation, false);
                },
            );
            hairline_h(ui, theme.border);

            // 4 Legacy navigation hotkey editors
            for (field, label, current) in [
                (LegacyHotkeyField::NewTab, "New tab", &hotkeys.new_tab),
                (LegacyHotkeyField::NextTab, "Next tab", &hotkeys.next_tab),
                (
                    LegacyHotkeyField::PrevTab,
                    "Previous tab",
                    &hotkeys.prev_tab,
                ),
                (
                    LegacyHotkeyField::TabSelector,
                    "Quick tab switcher",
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
                                "Press key combo..."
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
                    ui.text(format!("Custom action hotkeys ({})", ab.bindings.len()))
                        .text_size(13)
                        .font_semibold()
                        .text_color(theme.text);
                    if action_button(
                        ui,
                        &theme,
                        if settings_ui.new_binding_form.open {
                            "Cancel"
                        } else {
                            "+ Add shortcut"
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
                                form_input(ui, &theme, &mut form.name, "Shortcut name");
                            });
                            switch_toggle(ui, &theme, &mut form.enabled, true);
                        });

                        // 4 Categories
                        if toggle_group(
                            ui,
                            &theme,
                            &mut form.category,
                            &[
                                (ActionCategory::Window, "Window"),
                                (ActionCategory::Split, "Split"),
                                (ActionCategory::SplitInput, "Split Input"),
                                (ActionCategory::PopupWindow, "Popup"),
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
                            ui.text("Key sequence (up to 4 chords, one per line)")
                                .text_size(11)
                                .text_color(theme.text2);
                            if action_button(
                                ui,
                                &theme,
                                if form.recording {
                                    "Finish recording"
                                } else {
                                    "Record keys"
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
                                    ui.text(
                                        "Listening for key chords... press any combo (Esc stops)",
                                    )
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
                            .placeholder("Optional arguments (one per line)")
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
                            "Save shortcut",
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
            for (idx, b) in ab.bindings.iter().enumerate() {
                ui.row()
                    .w_fill()
                    .px(10)
                    .py(8)
                    .rounded(7)
                    .bg(theme.surface2)
                    .border(1, theme.border)
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.column().fill().gap(2).children(|ui| {
                            ui.row().gap(6).items_center().children(|ui| {
                                ui.text(&b.name)
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(theme.text);
                                ui.text(format!(
                                    "{} · {:?}",
                                    action_category_label(b.category),
                                    b.action
                                ))
                                .text_size(11)
                                .text_color(theme.text2);
                                if !b.enabled {
                                    ui.text("(disabled)")
                                        .text_size(10)
                                        .text_color(theme.warning_text);
                                }
                            });
                            ui.text(b.keys.join(" -> "))
                                .text_size(11)
                                .mono()
                                .text_color(theme.link);
                        });
                        if action_button(ui, &theme, "Remove", ActionButtonVariant::Danger, false)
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

pub fn render_twitch_session_category(ui: &mut Ui<'_>, runtime: &mut AppRuntime, narrow: bool) {
    let theme = runtime.resolved_theme;
    let points_session = runtime.twitch_points_session.clone();
    let web_session = runtime.twitch_web_session.clone();

    let mut connect_points = false;
    let mut disconnect_points = false;
    let mut paste_web_token = false;
    let mut disconnect_web = false;

    settings_section_card(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::ChannelPoints),
        "Twitch Session",
        false,
        narrow,
        |ui, _| {
            // Channel Points Android TV Device Session
            let points_hint = match &points_session {
                Some(s) => format!("Connected as @{}", s.username),
                None => "Not connected (uses Android TV device code flow for Channel Points redemptions)".to_string(),
            };
            settings_row(
                ui,
                &theme,
                "Channel Points device session",
                Some(&points_hint),
                narrow,
                |ui| {
                    if points_session.is_some() {
                        if action_button(
                            ui,
                            &theme,
                            "Disconnect",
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
                        "Connect Channel Points",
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
                Some(s) => format!("Connected as @{}", s.username),
                None => {
                    "Not connected (copy auth-token cookie from twitch.tv and paste from clipboard)"
                        .to_string()
                }
            };
            settings_row(
                ui,
                &theme,
                "Manual Twitch Web OAuth session",
                Some(&web_hint),
                narrow,
                |ui| {
                    ui.row().gap(8).children(|ui| {
                        if action_button(
                            ui,
                            &theme,
                            "Paste token from clipboard",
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
                                "Disconnect",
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
            runtime.push_toast("Clipboard is empty".to_string(), true);
        }
    }
    if disconnect_web {
        runtime.disconnect_twitch_web_session();
    }
}
