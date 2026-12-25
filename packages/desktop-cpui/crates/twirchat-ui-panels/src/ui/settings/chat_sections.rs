use chrono::Utc;
use cpui::{CursorIcon, Ui};
use uuid::Uuid;

use crate::assets::UiIcon;
use crate::domain::{CompiledFilter, CompiledRulesEngine, FilterContext};
use crate::i18n::tr;
use crate::integrations::{export_sharex_sxcu, import_sharex_sxcu};
use crate::model::{
    ChatLogChannel, ChatLogRotation, ChatRules, HighlightRule, HighlightTarget, IgnoreAction,
    IgnoreRule, IgnoreTarget, ImageUploaderProvider, Language, Platform, SavedFilter,
    TimestampFormat, UsernameDisplayMode,
};
use crate::runtime::AppRuntime;
use crate::theme::color::parse_color;
use crate::ui::settings::{
    RulesSubTab, SettingsUiState, settings_row, settings_section_card_with_desc,
    settings_small_input,
};
use crate::ui::state::ModalKind;
use crate::ui::widgets::{
    ActionButtonVariant, action_button, color_picker_widget, form_input, format_timestamp,
    hairline_h, switch_toggle, toggle_group,
};

const HIGHLIGHT_COLOR_PRESETS: &[&str] = &[
    "#a78bfa28",
    "#ef444428",
    "#f59e0b28",
    "#22c55e28",
    "#3b82f628",
    "#ec489928",
    "#06b6d428",
    "rgba(167, 139, 250, 0.15)",
];

const FILTER_PRESETS: &[(&str, &str)] = &[
    ("First message", "flags.first_message"),
    ("Sub message", "flags.sub_message"),
    ("Reward", "flags.reward_message"),
    ("Whisper", "flags.whisper"),
    ("Announcement", "flags.announcement"),
    ("Restricted", "flags.restricted"),
    ("Watch streak", "flags.watch_streak"),
    ("Follow", "flags.follow_message"),
];

/// Category 3: Chat (all 11 sections).
pub fn render_chat_category(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    active_modal: &mut ModalKind,
    dirty: bool,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    let now_ms = Utc::now().timestamp_millis();

    // Collect up to 1000 retained messages for live highlight/filter preview matching.
    let sample_messages: Vec<crate::model::NormalizedChatMessage> = runtime
        .channel_messages
        .values()
        .flat_map(|dq| dq.iter().map(|r| r.message.clone()))
        .take(1000)
        .collect();
    let live_accounts = runtime.accounts.clone();
    let twir_connected = runtime.twir_upload_connected;
    let file_log_status = runtime.file_logger.status();
    let default_log_dir = runtime.config.chat_logs_dir.to_string_lossy().into_owned();
    let pending_log_count = runtime.batch_writer.pending_len() + file_log_status.queued;

    let mut do_test_sound: Option<Option<String>> = None;
    let mut do_flush_logs = false;
    let mut do_connect_twir = false;
    let mut do_disconnect_twir = false;
    let mut do_import_sharex = false;
    let mut do_export_sharex = false;
    let mut open_chat_appearance = false;

    let _ = settings_ui.ensure_draft(&runtime.prefs);
    let draft = settings_ui.draft.as_mut().expect("draft ready");
    let lang = draft.app_settings.language;

    // Quick banner to open the live Chat Appearance dialog
    ui.row()
        .w_fill()
        .px(16)
        .py(12)
        .gap(12)
        .rounded(12)
        .bg(theme.surface)
        .border(1, theme.border)
        .justify_between()
        .items_center()
        .children(|ui| {
            ui.column().fill().gap(2).children(|ui| {
                ui.text(tr(lang, "Chat appearance", "Оформление чата"))
                    .text_size(14)
                    .font_semibold()
                    .text_color(theme.text);
                ui.text(tr(
                    lang,
                    "Font size, avatars, badges, layout, and pane header buttons with live preview",
                    "Размер шрифта, аватары, значки, макет и кнопки панели с живым предпросмотром",
                ))
                .text_size(11)
                .text_color(theme.text2);
            });
            if action_button(
                ui,
                &theme,
                tr(lang, "Open chat appearance…", "Открыть оформление чата…"),
                ActionButtonVariant::Accent,
                false,
            )
            .clicked()
            {
                open_chat_appearance = true;
            }
        });
    if open_chat_appearance {
        *active_modal = ModalKind::ChatAppearance;
    }

    // ── Section 1: Local R9K Similarity ─────────────────────────────────────
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Copy),
        tr(lang, "Local R9K Similarity", "Похожие сообщения"),
        Some(tr(
            lang,
            "Control duplicate and near-identical messages",
            "Управляйте повторами и почти одинаковыми сообщениями",
        )),
        lang,
        dirty,
        narrow,
        |ui, _| {
            let sim = &mut draft.message_similarity;
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Enable similarity detection",
                    "Проверять входящие сообщения на схожесть",
                ),
                Some(tr(
                    lang,
                    "Detect repetitive spam messages locally across recent chat lines",
                    "Локально находить повторяющиеся сообщения в чате",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut sim.enabled, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Hide similar messages",
                    "Скрывать сообщения, отмеченные как похожие",
                ),
                Some(tr(
                    lang,
                    "Completely drop detected duplicate messages instead of dimming",
                    "Полностью скрывать повторы вместо приглушения",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut sim.hide_similar, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Same user only",
                    "Сравнивать только сообщения одного пользователя",
                ),
                Some(tr(
                    lang,
                    "Only compare messages sent by the same author",
                    "Сравнивать повторы только в пределах одного автора",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut sim.same_user_only, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(lang, "Exclude own messages", "Исключить мои сообщения"),
                Some(tr(
                    lang,
                    "Never mark your own sent messages as duplicates",
                    "Не помечать ваши собственные сообщения как повторы",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut sim.exclude_own, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(lang, "Dim similar messages", "Приглушать похожие сообщения"),
                Some(tr(
                    lang,
                    "Render visible duplicate messages with reduced contrast",
                    "Отображать видимые повторы с пониженным контрастом",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut sim.gray_similar, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Allow similar messages to trigger highlights",
                    "Разрешать похожим сообщениям запускать подсветку",
                ),
                Some(tr(
                    lang,
                    "Still fire highlight/mention notifications on duplicate messages",
                    "Сохранять срабатывание правил подсветки для видимых повторов",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut sim.shown_similar_trigger_highlights, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(lang, "Similarity threshold (%)", "Порог схожести (%)"),
                Some(tr(
                    lang,
                    "Percentage similarity required (50–100)",
                    "Минимальный процент схожести (50–100)",
                )),
                narrow,
                |ui| {
                    if settings_small_input(
                        ui,
                        &theme,
                        &mut settings_ui.sim_threshold_buf,
                        90.0,
                        "90",
                    ) && let Ok(pct) = settings_ui.sim_threshold_buf.trim().parse::<f64>()
                    {
                        sim.threshold = (pct.clamp(10.0, 100.0)) / 100.0;
                    }
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(lang, "Preceding messages window", "Предыдущие сообщения"),
                Some(tr(
                    lang,
                    "How many prior messages to compare against",
                    "Сколько предыдущих сообщений учитывать при сравнении",
                )),
                narrow,
                |ui| {
                    if settings_small_input(
                        ui,
                        &theme,
                        &mut settings_ui.sim_max_msgs_buf,
                        90.0,
                        "3",
                    ) && let Ok(v) = settings_ui.sim_max_msgs_buf.trim().parse::<usize>()
                    {
                        sim.max_messages = v.clamp(1, 50);
                    }
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Maximum age (seconds)",
                    "Максимальный возраст (секунды)",
                ),
                Some(tr(
                    lang,
                    "Only compare messages within this many seconds",
                    "Сравнивать только сообщения за указанный интервал",
                )),
                narrow,
                |ui| {
                    if settings_small_input(ui, &theme, &mut settings_ui.sim_delay_buf, 90.0, "5")
                        && let Ok(v) = settings_ui.sim_delay_buf.trim().parse::<u32>()
                    {
                        sim.delay_seconds = v.clamp(1, 3600);
                    }
                },
            );
        },
    );

    // ── Section 2: Timestamps ───────────────────────────────────────────────
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Clock),
        tr(lang, "Timestamps", "Время сообщений"),
        Some(tr(
            lang,
            "Configure how message timestamps are displayed",
            "Настройте отображение времени в чате",
        )),
        lang,
        false,
        narrow,
        |ui, _| {
            let app = &mut draft.app_settings;
            settings_row(
                ui,
                &theme,
                tr(lang, "Show timestamps", "Показывать время"),
                Some(tr(
                    lang,
                    "Display local message arrival time before each message",
                    "Показывать время рядом с каждым сообщением",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut app.show_timestamp, false);
                },
            );
            hairline_h(ui, theme.border);
            let live_preview = format_timestamp(now_ms, app.timestamp_format);
            let ts_hint = match lang {
                Language::En => format!("Live preview: {live_preview}"),
                Language::Ru => format!("Пример: {live_preview}"),
            };
            settings_row(
                ui,
                &theme,
                tr(lang, "Timestamp format", "Формат времени"),
                Some(&ts_hint),
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut app.timestamp_format,
                        &[
                            (TimestampFormat::HhMmSs24, "HH:MM:SS"),
                            (TimestampFormat::HhMm24, "HH:MM"),
                            (TimestampFormat::HhMmSsMillis24, "HH:MM:SS.sss"),
                            (TimestampFormat::HhMm12, "hh:MM A"),
                            (TimestampFormat::HhMmSs12, "hh:MM:SS A"),
                        ],
                    );
                },
            );
        },
    );

    // ── Section 3: Usernames ────────────────────────────────────────────────
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Users),
        tr(lang, "Usernames", "Ники в чате"),
        Some(tr(
            lang,
            "Choose how localized display names appear in chat",
            "Выберите, как отображать локализованные ники в чате",
        )),
        lang,
        false,
        narrow,
        |ui, _| {
            let app = &mut draft.app_settings;
            settings_row(
                ui,
                &theme,
                tr(lang, "Username display mode", "Локализованные ники"),
                Some(tr(
                    lang,
                    "How localized CJK / international display names appear alongside logins",
                    "Применяется, если у пользователя задан локализованный ник",
                )),
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut app.username_display_mode,
                        &[
                            (
                                UsernameDisplayMode::LocalizedAndUsername,
                                tr(lang, "Localized (login)", "Локализованный (логин)"),
                            ),
                            (
                                UsernameDisplayMode::Localized,
                                tr(lang, "Localized", "Только локализованный"),
                            ),
                            (
                                UsernameDisplayMode::Username,
                                tr(lang, "Username", "Только логин"),
                            ),
                        ],
                    );
                },
            );
        },
    );

    // ── Section 4: Replies ──────────────────────────────────────────────────
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Reply),
        tr(lang, "Replies", "Ответы"),
        Some(tr(
            lang,
            "Choose how to start replying to a message",
            "Выберите, как начинать ответ на сообщение",
        )),
        lang,
        false,
        narrow,
        |ui, _| {
            settings_row(
                ui,
                &theme,
                tr(lang, "Reply on double-click", "Ответ двойным кликом"),
                Some(tr(
                    lang,
                    "Double-click any chat message to start replying to it",
                    "Двойной клик по сообщению начинает ответ",
                )),
                narrow,
                |ui| {
                    switch_toggle(
                        ui,
                        &theme,
                        &mut draft.app_settings.reply_on_double_click,
                        false,
                    );
                },
            );
        },
    );

    // ── Section 5: Twitch Join / Part ───────────────────────────────────────
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Users),
        tr(lang, "Twitch Chat Events", "События чата Twitch"),
        None,
        lang,
        false,
        narrow,
        |ui, _| {
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Show Twitch join / part notices",
                    "Показывать вход и выход пользователей из чата",
                ),
                Some(tr(
                    lang,
                    "Display system connection status notices when joining or leaving channels",
                    "Отображать системные уведомления о подключении и отключении",
                )),
                narrow,
                |ui| {
                    switch_toggle(
                        ui,
                        &theme,
                        &mut draft.app_settings.show_twitch_join_part,
                        false,
                    );
                },
            );
        },
    );

    // ── Section 6: Pause Preferences ────────────────────────────────────────
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Pause),
        tr(lang, "Pause Preferences", "Пауза чата"),
        Some(tr(
            lang,
            "Pause scrolling while reading or clicking links",
            "Останавливайте чат, пока читаете или открываете ссылки",
        )),
        lang,
        false,
        narrow,
        |ui, _| {
            let pause = &mut draft.chat_pause;
            let mut hover_mode: i8 = if pause.hover_seconds < 0 {
                1
            } else if pause.hover_seconds > 0 {
                2
            } else {
                0
            };
            settings_row(
                ui,
                &theme,
                tr(lang, "Pause on mouse hover", "Пауза при движении мыши"),
                Some(tr(
                    lang,
                    "Freeze incoming chat scrolling while hovering over messages",
                    "Останавливать прокрутку чата при наведении курсора",
                )),
                narrow,
                |ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        if toggle_group(
                            ui,
                            &theme,
                            &mut hover_mode,
                            &[
                                (0, tr(lang, "Off", "Отключено")),
                                (1, tr(lang, "While inside", "При наведении")),
                                (2, tr(lang, "Timed (s)", "По таймеру (с)")),
                            ],
                        ) {
                            pause.hover_seconds = match hover_mode {
                                1 => -1,
                                2 => settings_ui
                                    .pause_seconds_buf
                                    .trim()
                                    .parse::<i32>()
                                    .unwrap_or(5)
                                    .clamp(1, 120),
                                _ => 0,
                            };
                        }
                        if hover_mode == 2
                            && settings_small_input(
                                ui,
                                &theme,
                                &mut settings_ui.pause_seconds_buf,
                                64.0,
                                "5",
                            )
                            && let Ok(secs) = settings_ui.pause_seconds_buf.trim().parse::<i32>()
                        {
                            pause.hover_seconds = secs.clamp(1, 120);
                        }
                    });
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Pause while holding modifier keys",
                    "Пауза при удержании этих клавиш",
                ),
                Some(tr(
                    lang,
                    "Combine any modifiers to hold chat still while reading",
                    "Выберите модификаторы для временной остановки чата",
                )),
                narrow,
                |ui| {
                    ui.flow().gap(10).children(|ui| {
                        for (label, flag) in [
                            ("Ctrl", &mut pause.pause_on_ctrl),
                            ("Alt", &mut pause.pause_on_alt),
                            ("Shift", &mut pause.pause_on_shift),
                            ("Cmd / Super", &mut pause.pause_on_meta),
                        ] {
                            ui.row().gap(6).items_center().children(|ui| {
                                switch_toggle(ui, &theme, flag, true);
                                ui.text(label).text_size(12).text_color(theme.text);
                            });
                        }
                    });
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Require double-click on links",
                    "Открывать ссылки двойным щелчком",
                ),
                Some(tr(
                    lang,
                    "First click pauses scrolling; second click opens link in browser",
                    "Первый клик приостанавливает чат, второй открывает ссылку",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut pause.double_click_links, false);
                },
            );
        },
    );

    // ── Section 7: Notifications ────────────────────────────────────────────
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Bell),
        tr(lang, "Notifications", "Уведомления"),
        Some(tr(
            lang,
            "Sounds and desktop alerts for highlights and mentions",
            "Звуки и уведомления для правил подсветки",
        )),
        lang,
        false,
        narrow,
        |ui, _| {
            let notif = &mut draft.notifications;
            for (label, hint, flag) in [
                (
                    tr(lang, "Enable notifications", "Включить уведомления"),
                    tr(
                        lang,
                        "Master switch for sound and OS desktop notifications",
                        "Общий переключатель звуковых и системных уведомлений",
                    ),
                    &mut notif.enabled,
                ),
                (
                    tr(
                        lang,
                        "Notify on mentions",
                        "Уведомлять об упоминаниях и ответах",
                    ),
                    tr(
                        lang,
                        "Trigger alerts when a message mentions your username or matches a mention rule",
                        "Срабатывает при упоминании вашего ника или ответах вам",
                    ),
                    &mut notif.mentions_enabled,
                ),
                (
                    tr(lang, "Sound alerts", "Воспроизводить звуки уведомлений"),
                    tr(
                        lang,
                        "Play an audio ping when a notification fires",
                        "Проигрывать звуковой сигнал при уведомлении",
                    ),
                    &mut notif.sound_enabled,
                ),
                (
                    tr(
                        lang,
                        "Desktop notifications",
                        "Показывать уведомления на рабочем столе",
                    ),
                    tr(
                        lang,
                        "Dispatch native OS desktop alerts via notify-send",
                        "Отправлять системные уведомления ОС",
                    ),
                    &mut notif.desktop_enabled,
                ),
                (
                    tr(lang, "Background only", "Только когда приложение не видно"),
                    tr(
                        lang,
                        "Suppress notifications while the TwirChat window is focused",
                        "Не показывать уведомления, пока окно TwirChat активно",
                    ),
                    &mut notif.background_only,
                ),
                (
                    tr(
                        lang,
                        "Exclude bot badges",
                        "Исключить аккаунты со значком бота",
                    ),
                    tr(
                        lang,
                        "Ignore messages from accounts wearing Twitch bot badges",
                        "Игнорировать сообщения от аккаунтов со значком бота Twitch",
                    ),
                    &mut notif.exclude_bot_badges,
                ),
            ] {
                settings_row(ui, &theme, label, Some(hint), narrow, |ui| {
                    switch_toggle(ui, &theme, flag, false);
                });
                hairline_h(ui, theme.border);
            }

            // Custom sound path + Test sound
            let mut sound_buf = notif.sound_path.clone().unwrap_or_default();
            settings_row(
                ui,
                &theme,
                tr(lang, "Custom sound file", "Свой звуковой файл"),
                Some(tr(
                    lang,
                    "Optional .ogg/.wav/.mp3 path (blank = OS default sound)",
                    "Оставьте пустым, чтобы использовать системный звук",
                )),
                narrow,
                |ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        ui.row().w(220).children(|ui| {
                            if form_input(ui, &theme, &mut sound_buf, "/path/to/ping.ogg").changed()
                            {
                                let t = sound_buf.trim().to_string();
                                notif.sound_path = (!t.is_empty()).then_some(t);
                            }
                        });
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "Test sound", "Проверить звук"),
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                        {
                            do_test_sound = Some(notif.sound_path.clone());
                        }
                    });
                },
            );
            hairline_h(ui, theme.border);

            // Excluded users
            ui.column().w_fill().py(6).gap(4).children(|ui| {
                ui.text(tr(
                    lang,
                    "Excluded users (one username per line)",
                    "Исключённые пользователи (по одному на строку)",
                ))
                .text_size(13)
                .font_medium()
                .text_color(theme.text);
                if ui
                    .textarea(&mut settings_ui.excluded_users_buf)
                    .placeholder("nightbot\nstreamelements\nmoobot")
                    .multiline(3)
                    .max_rows(5)
                    .w_fill()
                    .changed()
                {
                    notif.excluded_users = settings_ui
                        .excluded_users_buf
                        .lines()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect();
                }
            });

            // Muted channels
            ui.column().w_fill().py(6).gap(4).children(|ui| {
                ui.text(tr(
                    lang,
                    "Muted channels (platform:channel or channel, one per line)",
                    "Каналы без уведомлений (по одному на строку)",
                ))
                .text_size(13)
                .font_medium()
                .text_color(theme.text);
                if ui
                    .textarea(&mut settings_ui.muted_channels_buf)
                    .placeholder("twitch:xqc\nkick:trainwreckstv")
                    .multiline(3)
                    .max_rows(5)
                    .w_fill()
                    .changed()
                {
                    notif.muted_channels = settings_ui
                        .muted_channels_buf
                        .lines()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect();
                }
            });
        },
    );

    // ── Section 8: Highlights / Ignores / Saved Filters ─────────────────────
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::List),
        tr(
            lang,
            "Highlights, Ignores & Saved Filters",
            "Подсветка, игнор и фильтры",
        ),
        Some(tr(
            lang,
            "Highlight messages, hide unwanted ones, and save per-pane filters",
            "Управляйте тем, что видно в каждом чате, и какие сообщения требуют внимания",
        )),
        lang,
        false,
        narrow,
        |ui, _| {
            render_rules_editor(
                ui,
                &theme,
                &mut draft.chat_rules,
                &mut settings_ui.rules_tab,
                &mut settings_ui.expanded_rule_id,
                &sample_messages,
                &live_accounts,
                lang,
                narrow,
            );
        },
    );

    // ── Section 9: History & File Logging ───────────────────────────────────
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Calendar),
        tr(lang, "History & File Logging", "История и логи"),
        None,
        lang,
        false,
        narrow,
        |ui, _| {
            let log = &mut draft.chat_logging;
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Fetch recent Twitch history on join",
                    "Загружать историю Twitch при входе",
                ),
                Some(tr(
                    lang,
                    "Preload recent messages via Twitch/IVR history when opening a channel",
                    "Загружать последние сообщения через сервисы истории при открытии канала",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut log.twitch_history_enabled, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Maximum stored messages",
                    "Хранить не более сообщений истории",
                ),
                Some(tr(
                    lang,
                    "SQLite chat history retention cap (default 100,000)",
                    "Лимит локальной истории в SQLite (по умолчанию 100 000)",
                )),
                narrow,
                |ui| {
                    if settings_small_input(
                        ui,
                        &theme,
                        &mut settings_ui.log_max_msgs_buf,
                        110.0,
                        "100000",
                    ) && let Ok(v) = settings_ui.log_max_msgs_buf.trim().parse::<usize>()
                    {
                        log.max_messages = v.clamp(100, 5_000_000);
                    }
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(lang, "Maximum age (days)", "Хранить историю (дней)"),
                Some(tr(
                    lang,
                    "0 = keep forever",
                    "0 — без ограничения по возрасту",
                )),
                narrow,
                |ui| {
                    if settings_small_input(ui, &theme, &mut settings_ui.log_max_age_buf, 90.0, "0")
                        && let Ok(v) = settings_ui.log_max_age_buf.trim().parse::<u32>()
                    {
                        log.max_age_days = v;
                    }
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Enable plain-text file logging",
                    "Записывать логи чата в файлы",
                ),
                Some(tr(
                    lang,
                    "Write incoming chat messages to rotating log files on disk",
                    "Сохранять входящие сообщения в текстовые файлы на диске",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut log.enabled, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(lang, "Log directory", "Папка для логов"),
                Some(tr(
                    lang,
                    "Leave empty to use default profile chat-logs folder",
                    "Оставьте пустым для стандартной папки chat-logs в профиле",
                )),
                narrow,
                |ui| {
                    ui.row().w(260).children(|ui| {
                        form_input(ui, &theme, &mut log.directory, &default_log_dir);
                    });
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Include timestamps in log files",
                    "Добавлять отметки времени",
                ),
                None,
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut log.timestamps, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(lang, "Log rotation", "Начинать новый лог"),
                None,
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut log.rotation,
                        &[
                            (ChatLogRotation::Daily, tr(lang, "Daily", "Каждый день")),
                            (
                                ChatLogRotation::Session,
                                tr(lang, "Per session", "Каждый сеанс"),
                            ),
                        ],
                    );
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Max log file size (MiB)",
                    "Максимальный размер файла (МиБ)",
                ),
                Some(tr(
                    lang,
                    "Rotate log file once size exceeds this limit (default 32 MiB)",
                    "Большие логи ротируются автоматически (по умолчанию 32 МиБ)",
                )),
                narrow,
                |ui| {
                    if settings_small_input(
                        ui,
                        &theme,
                        &mut settings_ui.log_max_mib_buf,
                        90.0,
                        "32",
                    ) && let Ok(mib) = settings_ui.log_max_mib_buf.trim().parse::<u64>()
                    {
                        log.max_file_bytes = mib.clamp(1, 4096) * 1024 * 1024;
                    }
                },
            );
            hairline_h(ui, theme.border);

            // Channel filter overrides
            ui.column().w_fill().py(6).gap(6).children(|ui| {
                ui.text(tr(
                    lang,
                    "Channel logging overrides (empty = log all channels)",
                    "Записывать только эти каналы (пусто — все каналы)",
                ))
                .text_size(12)
                .font_semibold()
                .text_color(theme.text2);
                let mut remove_idx: Option<usize> = None;
                for (i, ch) in log.channels.iter().enumerate() {
                    ui.row()
                        .w_fill()
                        .px(10)
                        .py(6)
                        .rounded(6)
                        .bg(theme.surface2)
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.text(format!(
                                "{} / #{}",
                                ch.platform.display_name(),
                                ch.channel_id
                            ))
                            .text_size(12)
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
                                remove_idx = Some(i);
                            }
                        });
                }
                if let Some(i) = remove_idx {
                    log.channels.remove(i);
                }

                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut settings_ui.new_log_platform,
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
                            &mut settings_ui.new_log_channel,
                            tr(lang, "channel login", "имя или ID канала"),
                        );
                    });
                    let disabled = settings_ui.new_log_channel.trim().is_empty();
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
                            .new_log_platform
                            .normalize_channel_slug(&settings_ui.new_log_channel);
                        if !slug.is_empty() {
                            log.channels.push(ChatLogChannel {
                                platform: settings_ui.new_log_platform,
                                channel_id: slug,
                            });
                            settings_ui.new_log_channel.clear();
                        }
                    }
                });
            });
            hairline_h(ui, theme.border);
            ui.row()
                .w_fill()
                .pt(6)
                .justify_between()
                .items_center()
                .children(|ui| {
                    ui.column().fill().gap(2).children(|ui| {
                        ui.text(match lang {
                            Language::En => format!("Pending queued messages: {pending_log_count}"),
                            Language::Ru => format!("Ожидает сохранения: {pending_log_count}"),
                        })
                        .text_size(12)
                        .text_color(theme.text2);
                        if let Some(err) = &file_log_status.last_error {
                            ui.text(err).text_size(11).text_color(theme.danger_text);
                        }
                    });
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Flush pending logs", "Сбросить ожидающие логи"),
                        ActionButtonVariant::Default,
                        false,
                    )
                    .clicked()
                    {
                        do_flush_logs = true;
                    }
                });
        },
    );

    // ── Section 10: Image Uploader ──────────────────────────────────────────
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::ExternalLink),
        tr(lang, "Image Uploader", "Загрузка изображений"),
        None,
        lang,
        false,
        narrow,
        |ui, _| {
            let up = &mut draft.image_uploader;
            settings_row(
                ui,
                &theme,
                tr(lang, "Uploader provider", "Сервис загрузки"),
                Some(tr(
                    lang,
                    "Use built-in Twir OAuth uploader or any custom ShareX HTTP endpoint",
                    "Встроенный загрузчик Twir или свой ShareX HTTP-сервер",
                )),
                narrow,
                |ui| {
                    toggle_group(
                        ui,
                        &theme,
                        &mut up.provider,
                        &[
                            (ImageUploaderProvider::Twir, "Twir"),
                            (
                                ImageUploaderProvider::Custom,
                                tr(lang, "Custom HTTP", "Свой HTTP"),
                            ),
                        ],
                    );
                },
            );
            hairline_h(ui, theme.border);

            if up.provider == ImageUploaderProvider::Twir {
                settings_row(
                    ui,
                    &theme,
                    tr(lang, "Twir OAuth session", "Сессия Twir"),
                    Some(if twir_connected {
                        tr(
                            lang,
                            "Connected to Twir uploader",
                            "Twir подключён для загрузки изображений",
                        )
                    } else {
                        tr(
                            lang,
                            "Sign in with Twir to upload clipboard screenshots directly",
                            "Войдите, чтобы загружать изображения через Twir",
                        )
                    }),
                    narrow,
                    |ui| {
                        ui.row().gap(8).children(|ui| {
                            if twir_connected {
                                if action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Reconnect", "Подключить заново"),
                                    ActionButtonVariant::Default,
                                    false,
                                )
                                .clicked()
                                {
                                    do_connect_twir = true;
                                }
                                if action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Disconnect", "Отключить"),
                                    ActionButtonVariant::Danger,
                                    false,
                                )
                                .clicked()
                                {
                                    do_disconnect_twir = true;
                                }
                            } else if action_button(
                                ui,
                                &theme,
                                tr(lang, "Connect Twir", "Войти через Twir"),
                                ActionButtonVariant::Accent,
                                false,
                            )
                            .clicked()
                            {
                                do_connect_twir = true;
                            }
                        });
                    },
                );
                hairline_h(ui, theme.border);
            }

            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Upload images from clipboard (Ctrl+V)",
                    "Загружать изображения из буфера обмена",
                ),
                Some(tr(
                    lang,
                    "Automatically intercept pasted images in the chat composer",
                    "Перехватывать вставку изображений (Ctrl+V) в поле ввода",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut up.enabled, false);
                },
            );
            hairline_h(ui, theme.border);
            settings_row(
                ui,
                &theme,
                tr(lang, "Ask before uploading", "Спрашивать перед загрузкой"),
                Some(tr(
                    lang,
                    "Show preview and confirmation before sending image data",
                    "Показывать предпросмотр и подтверждение перед загрузкой",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut up.confirm, false);
                },
            );

            if up.provider == ImageUploaderProvider::Custom {
                hairline_h(ui, theme.border);
                ui.column().w_fill().py(6).gap(8).children(|ui| {
                    ui.text(tr(lang, "Request URL", "URL запроса"))
                        .text_size(12)
                        .text_color(theme.text2);
                    form_input(
                        ui,
                        &theme,
                        &mut up.request_url,
                        "https://api.example.com/upload",
                    );

                    ui.text(tr(lang, "Multipart form field", "Поле формы"))
                        .text_size(12)
                        .text_color(theme.text2);
                    form_input(ui, &theme, &mut up.form_field, "file");

                    ui.row()
                        .w_fill()
                        .justify_between()
                        .items_center()
                        .children(|ui| {
                            ui.text(tr(
                                lang,
                                "HTTP Headers (Key: Value per line)",
                                "Дополнительные заголовки (Имя: значение)",
                            ))
                            .text_size(12)
                            .text_color(theme.text2);
                            if action_button(
                                ui,
                                &theme,
                                if settings_ui.show_uploader_headers {
                                    tr(lang, "Hide headers", "Скрыть заголовки")
                                } else {
                                    tr(lang, "Show headers", "Показать заголовки")
                                },
                                ActionButtonVariant::Ghost,
                                false,
                            )
                            .clicked()
                            {
                                settings_ui.show_uploader_headers =
                                    !settings_ui.show_uploader_headers;
                            }
                        });
                    if settings_ui.show_uploader_headers {
                        ui.textarea(&mut up.headers)
                            .placeholder("Authorization: Bearer ...")
                            .multiline(3)
                            .max_rows(5)
                            .w_fill();
                    }

                    ui.text(tr(
                        lang,
                        "Image link template (e.g. {data.url})",
                        "Ссылка на изображение (например, {data.url})",
                    ))
                    .text_size(12)
                    .text_color(theme.text2);
                    form_input(ui, &theme, &mut up.image_link, "{data.url}");

                    ui.text(tr(
                        lang,
                        "Deletion link template (optional)",
                        "Ссылка для удаления (необязательно)",
                    ))
                    .text_size(12)
                    .text_color(theme.text2);
                    form_input(ui, &theme, &mut up.deletion_link, "{data.deleteUrl}");

                    ui.row().gap(8).pt(4).children(|ui| {
                        if action_button(
                            ui,
                            &theme,
                            tr(
                                lang,
                                "Import ShareX (.sxcu) from clipboard",
                                "Импортировать .sxcu из буфера",
                            ),
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                        {
                            do_import_sharex = true;
                        }
                        if action_button(
                            ui,
                            &theme,
                            tr(
                                lang,
                                "Export .sxcu to clipboard",
                                "Экспортировать .sxcu в буфер",
                            ),
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                        {
                            do_export_sharex = true;
                        }
                    });
                });
            }
        },
    );

    // ── Section 11: Self-Ping ───────────────────────────────────────────────
    settings_section_card_with_desc(
        ui,
        &mut runtime.icon_cache,
        &theme,
        Some(UiIcon::Pin),
        tr(lang, "Self-Ping Highlight", "Подсветка упоминаний"),
        Some(tr(
            lang,
            "Highlight messages containing your username",
            "Подсвечивать сообщения с вашим никнеймом",
        )),
        lang,
        false,
        narrow,
        |ui, _| {
            let sp = &mut draft.app_settings.self_ping;
            settings_row(
                ui,
                &theme,
                tr(
                    lang,
                    "Highlight messages mentioning you",
                    "Включить подсветку",
                ),
                Some(tr(
                    lang,
                    "Tint chat rows containing your @username with a custom highlight color",
                    "Подсвечивать сообщения с упоминанием вас выбранным цветом",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, &theme, &mut sp.enabled, false);
                },
            );
            hairline_h(ui, theme.border);
            ui.column().w_fill().py(6).gap(8).children(|ui| {
                ui.text(tr(lang, "Self-ping highlight color", "Цвет подсветки"))
                    .text_size(12)
                    .text_color(theme.text2);
                ui.row().w(260).children(|ui| {
                    color_picker_widget(ui, &theme, &mut sp.color, HIGHLIGHT_COLOR_PRESETS);
                });

                // Live @YourName preview
                let preview_bg = if sp.enabled {
                    parse_color(&sp.color).unwrap_or(theme.accent.tint15)
                } else {
                    theme.bg
                };
                ui.row()
                    .w_fill()
                    .p(10)
                    .gap(6)
                    .rounded(8)
                    .bg(preview_bg)
                    .border(1, theme.border)
                    .items_center()
                    .children(|ui| {
                        ui.text("21:42").text_size(11).text_color(theme.text2);
                        ui.text(tr(lang, "streamer:", "ИмяСтримера:"))
                            .text_size(13)
                            .font_semibold()
                            .text_color(theme.accent.primary);
                        ui.text(tr(lang, "Hey", "Привет"))
                            .text_size(13)
                            .text_color(theme.text);
                        ui.row()
                            .px(5)
                            .py(1)
                            .rounded(4)
                            .bg(theme.accent.tint20)
                            .children(|ui| {
                                ui.text("@YourName")
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(theme.link);
                            });
                        ui.text(tr(lang, "welcome to the stream!", "что думаешь?"))
                            .text_size(13)
                            .text_color(theme.text);
                    });
            });
        },
    );

    // Execute side-effect actions
    if let Some(path) = do_test_sound {
        runtime.test_notification_sound(path);
    }
    if do_flush_logs {
        runtime.flush_chat_logs();
    }
    if do_connect_twir {
        runtime.connect_twir_uploader();
    }
    if do_disconnect_twir {
        runtime.disconnect_twir_uploader();
        if let Some(d) = settings_ui.draft.as_mut() {
            d.image_uploader.provider = ImageUploaderProvider::Custom;
        }
    }
    if do_import_sharex {
        if let Some(clip) = ui.clipboard_text() {
            if let Some(d) = settings_ui.draft.as_mut() {
                match import_sharex_sxcu(&clip, d.image_uploader.confirm) {
                    Ok(imported) => {
                        d.image_uploader = imported;
                        runtime.push_toast(
                            "Imported ShareX .sxcu configuration into draft".to_string(),
                            false,
                        );
                    }
                    Err(err) => {
                        runtime.push_toast(format!("ShareX import error: {err}"), true);
                    }
                }
            }
        } else {
            runtime.push_toast("Clipboard is empty".to_string(), true);
        }
    }
    if do_export_sharex && let Some(d) = settings_ui.draft.as_ref() {
        match export_sharex_sxcu(&d.image_uploader) {
            Ok(json) => {
                ui.copy_text(&json);
                runtime.push_toast("Copied ShareX .sxcu JSON to clipboard".to_string(), false);
            }
            Err(err) => runtime.push_toast(format!("ShareX export error: {err}"), true),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_rules_editor(
    ui: &mut Ui<'_>,
    theme: &crate::theme::ResolvedTheme,
    rules: &mut ChatRules,
    active_tab: &mut RulesSubTab,
    expanded_id: &mut Option<String>,
    sample_messages: &[crate::model::NormalizedChatMessage],
    accounts: &[crate::model::Account],
    lang: Language,
    narrow: bool,
) {
    let hl_label = format!(
        "{} ({})",
        tr(lang, "Highlights", "Подсветка"),
        rules.highlights.len()
    );
    let ig_label = format!(
        "{} ({})",
        tr(lang, "Ignores", "Игнорируемые"),
        rules.ignores.len()
    );
    let fl_label = format!(
        "{} ({})",
        tr(lang, "Filters", "Фильтры"),
        rules.filters.len()
    );

    ui.row()
        .w_fill()
        .justify_between()
        .items_center()
        .gap(8)
        .children(|ui| {
            toggle_group(
                ui,
                theme,
                active_tab,
                &[
                    (RulesSubTab::Highlights, hl_label.as_str()),
                    (RulesSubTab::Ignores, ig_label.as_str()),
                    (RulesSubTab::Filters, fl_label.as_str()),
                ],
            );

            match *active_tab {
                RulesSubTab::Highlights => {
                    if action_button(
                        ui,
                        theme,
                        tr(lang, "+ Add highlight", "+ Добавить подсветку"),
                        ActionButtonVariant::Accent,
                        false,
                    )
                    .clicked()
                    {
                        let id = format!("hl-{}", Uuid::new_v4());
                        rules.highlights.push(HighlightRule {
                            id: id.clone(),
                            name: Some(tr(lang, "New highlight", "Новая подсветка").to_string()),
                            pattern: String::new(),
                            enabled: true,
                            regex: false,
                            case_sensitive: false,
                            whole_word: true,
                            target: HighlightTarget::Message,
                            color: "#a78bfa28".to_string(),
                            mentions: true,
                            sound: false,
                            flash: false,
                        });
                        *expanded_id = Some(id);
                    }
                }
                RulesSubTab::Ignores => {
                    if action_button(
                        ui,
                        theme,
                        tr(lang, "+ Add ignore", "+ Добавить в игнор"),
                        ActionButtonVariant::Accent,
                        false,
                    )
                    .clicked()
                    {
                        let id = format!("ig-{}", Uuid::new_v4());
                        rules.ignores.push(IgnoreRule {
                            id: id.clone(),
                            name: Some(tr(lang, "New ignore", "Новый игнор").to_string()),
                            pattern: String::new(),
                            enabled: true,
                            regex: false,
                            case_sensitive: false,
                            whole_word: true,
                            target: IgnoreTarget::Message,
                            platform: None,
                            user_id: None,
                            placeholder: false,
                            replacement: None,
                            action: Some(IgnoreAction::Hide),
                        });
                        *expanded_id = Some(id);
                    }
                }
                RulesSubTab::Filters => {
                    if action_button(
                        ui,
                        theme,
                        tr(lang, "+ Add filter", "+ Добавить фильтр"),
                        ActionButtonVariant::Accent,
                        false,
                    )
                    .clicked()
                    {
                        let id = format!("flt-{}", Uuid::new_v4());
                        rules.filters.push(SavedFilter {
                            id: id.clone(),
                            name: tr(lang, "New filter", "Новый фильтр").to_string(),
                            expression: "flags.highlighted".to_string(),
                        });
                        *expanded_id = Some(id);
                    }
                }
            }
        });

    match *active_tab {
        RulesSubTab::Highlights => {
            settings_row(
                ui,
                theme,
                tr(lang, "Highlight own messages", "Подсвечивать мои сообщения"),
                None,
                narrow,
                |ui| {
                    switch_toggle(ui, theme, &mut rules.highlight_own_messages, true);
                },
            );
            settings_row(
                ui,
                theme,
                tr(
                    lang,
                    "Highlight replies to you",
                    "Подсвечивать ответы на мои сообщения",
                ),
                None,
                narrow,
                |ui| {
                    switch_toggle(ui, theme, &mut rules.highlight_replies, true);
                },
            );
            settings_row(
                ui,
                theme,
                tr(
                    lang,
                    "Platform / provider highlights (first message, redeemed)",
                    "Показывать подсветку платформы (первое сообщение, награды)",
                ),
                None,
                narrow,
                |ui| {
                    switch_toggle(ui, theme, &mut rules.provider_highlights, true);
                },
            );
            hairline_h(ui, theme.border);

            let mut swap_indices: Option<(usize, usize)> = None;
            let mut delete_idx: Option<usize> = None;
            let len = rules.highlights.len();
            if len == 0 {
                ui.text(tr(
                    lang,
                    "No highlight rules configured yet.",
                    "Правила подсветки пока не добавлены.",
                ))
                .text_size(12)
                .text_color(theme.text2);
            }
            for (idx, rule) in rules.highlights.iter_mut().enumerate() {
                let rule_id = rule.id.clone();
                let is_open = expanded_id.as_deref() == Some(rule_id.as_str());
                let preview_color = parse_color(&rule.color).unwrap_or(theme.accent.tint15);
                let title = rule
                    .name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(if rule.pattern.is_empty() {
                        tr(lang, "(untitled highlight)", "(подсветка без названия)")
                    } else {
                        rule.pattern.as_str()
                    })
                    .to_string();

                ui.key(rule_id.as_str(), |ui| {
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
                                .gap(6)
                                .children(|ui| {
                                    ui.row().gap(8).items_center().fill().children(|ui| {
                                        ui.row()
                                            .size(14, 14)
                                            .rounded(4)
                                            .bg(preview_color)
                                            .border(1, theme.hairline);
                                        switch_toggle(ui, theme, &mut rule.enabled, true);
                                        ui.text(&title)
                                            .text_size(13)
                                            .font_semibold()
                                            .text_color(theme.text)
                                            .truncate();
                                    });
                                    ui.row().gap(4).children(|ui| {
                                        if idx > 0
                                            && action_button(
                                                ui,
                                                theme,
                                                tr(lang, "Up", "Вверх"),
                                                ActionButtonVariant::Ghost,
                                                false,
                                            )
                                            .clicked()
                                        {
                                            swap_indices = Some((idx, idx - 1));
                                        }
                                        if idx + 1 < len
                                            && action_button(
                                                ui,
                                                theme,
                                                tr(lang, "Down", "Вниз"),
                                                ActionButtonVariant::Ghost,
                                                false,
                                            )
                                            .clicked()
                                        {
                                            swap_indices = Some((idx, idx + 1));
                                        }
                                        if action_button(
                                            ui,
                                            theme,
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
                                            *expanded_id =
                                                if is_open { None } else { Some(rule_id.clone()) };
                                        }
                                        if action_button(
                                            ui,
                                            theme,
                                            tr(lang, "Delete", "Удалить"),
                                            ActionButtonVariant::Danger,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            delete_idx = Some(idx);
                                        }
                                    });
                                });

                            if is_open {
                                let mut name_buf = rule.name.clone().unwrap_or_default();
                                if form_input(
                                    ui,
                                    theme,
                                    &mut name_buf,
                                    tr(
                                        lang,
                                        "Rule name (optional)",
                                        "Название правила (необязательно)",
                                    ),
                                )
                                .changed()
                                {
                                    let t = name_buf.trim().to_string();
                                    rule.name = (!t.is_empty()).then_some(t);
                                }
                                ui.row().w_fill().gap(8).items_center().children(|ui| {
                                    ui.text(tr(lang, "Target", "Цель"))
                                        .text_size(12)
                                        .text_color(theme.text2);
                                    toggle_group(
                                        ui,
                                        theme,
                                        &mut rule.target,
                                        &[
                                            (
                                                HighlightTarget::Message,
                                                tr(lang, "Message", "Сообщение"),
                                            ),
                                            (
                                                HighlightTarget::User,
                                                tr(lang, "User", "Пользователь"),
                                            ),
                                            (HighlightTarget::Badge, tr(lang, "Badge", "Значок")),
                                            (HighlightTarget::Filter, tr(lang, "Filter", "Фильтр")),
                                        ],
                                    );
                                });
                                form_input(
                                    ui,
                                    theme,
                                    &mut rule.pattern,
                                    if rule.target == HighlightTarget::Filter {
                                        tr(
                                            lang,
                                            "Filter expression, e.g. flags.first_message",
                                            "Выражение фильтра, напр. flags.first_message",
                                        )
                                    } else {
                                        tr(
                                            lang,
                                            "Pattern or regex...",
                                            "Шаблон или регулярное выражение...",
                                        )
                                    },
                                );
                                if rule.target == HighlightTarget::Filter {
                                    ui.flow().w_fill().gap(4).children(|ui| {
                                        for &(lbl, expr) in FILTER_PRESETS {
                                            let localized_lbl = match expr {
                                                "flags.first_message" => {
                                                    tr(lang, "First message", "Первое сообщение")
                                                }
                                                "flags.sub_message" => {
                                                    tr(lang, "Sub message", "Подписка")
                                                }
                                                "flags.reward_message" => {
                                                    tr(lang, "Reward", "Награда")
                                                }
                                                "flags.whisper" => tr(lang, "Whisper", "Шёпот"),
                                                "flags.announcement" => {
                                                    tr(lang, "Announcement", "Объявление")
                                                }
                                                "flags.restricted" => {
                                                    tr(lang, "Restricted", "Ограниченный")
                                                }
                                                "flags.watch_streak" => {
                                                    tr(lang, "Watch streak", "Серия просмотров")
                                                }
                                                "flags.follow_message" => {
                                                    tr(lang, "Follow", "Фоллов")
                                                }
                                                _ => lbl,
                                            };
                                            let (_, chip_r) = ui
                                                .row()
                                                .px(7)
                                                .py(3)
                                                .rounded(999)
                                                .bg(theme.fill)
                                                .border(1, theme.border)
                                                .hover(|s| s.bg(theme.accent.tint15))
                                                .children_with_response(|ui| {
                                                    ui.text(localized_lbl)
                                                        .text_size(10)
                                                        .text_color(theme.text2);
                                                });
                                            if chip_r.hovered() {
                                                ui.set_cursor(CursorIcon::Pointer);
                                            }
                                            if chip_r.clicked() {
                                                rule.pattern = expr.to_string();
                                            }
                                        }
                                    });
                                } else {
                                    ui.flow().w_fill().gap(12).children(|ui| {
                                        for (lbl, flag) in [
                                            (tr(lang, "Regex", "Рег. выражение"), &mut rule.regex),
                                            (
                                                tr(lang, "Case sensitive", "Учитывать регистр"),
                                                &mut rule.case_sensitive,
                                            ),
                                            (
                                                tr(lang, "Whole word", "Слово целиком"),
                                                &mut rule.whole_word,
                                            ),
                                        ] {
                                            ui.row().gap(5).items_center().children(|ui| {
                                                switch_toggle(ui, theme, flag, true);
                                                ui.text(lbl).text_size(12).text_color(theme.text);
                                            });
                                        }
                                    });
                                }

                                ui.flow().w_fill().gap(12).children(|ui| {
                                    for (lbl, flag) in [
                                        (
                                            tr(lang, "Add to mentions", "В упоминания"),
                                            &mut rule.mentions,
                                        ),
                                        (tr(lang, "Play sound", "Звук"), &mut rule.sound),
                                        (
                                            tr(lang, "Flash header", "Подсветить вкладку"),
                                            &mut rule.flash,
                                        ),
                                    ] {
                                        ui.row().gap(5).items_center().children(|ui| {
                                            switch_toggle(ui, theme, flag, true);
                                            ui.text(lbl).text_size(12).text_color(theme.text);
                                        });
                                    }
                                });

                                color_picker_widget(
                                    ui,
                                    theme,
                                    &mut rule.color,
                                    HIGHLIGHT_COLOR_PRESETS,
                                );

                                // Live match preview count against retained messages
                                let probe = ChatRules {
                                    highlights: vec![rule.clone()],
                                    ..ChatRules::default()
                                };
                                match CompiledRulesEngine::compile(&probe, accounts) {
                                    Ok(engine) => {
                                        let ctx = FilterContext::default();
                                        let hits = sample_messages
                                            .iter()
                                            .filter(|m| engine.classify(m, &ctx).highlighted)
                                            .count();
                                        ui.text(match lang {
                                            Language::En => format!(
                                                "Matches {hits} of {} retained messages",
                                                sample_messages.len()
                                            ),
                                            Language::Ru => format!(
                                                "Совпадений: {hits} из {} сообщений в буфере",
                                                sample_messages.len()
                                            ),
                                        })
                                        .text_size(11)
                                        .text_color(theme.success_text);
                                    }
                                    Err(err) => {
                                        ui.text(match lang {
                                            Language::En => format!("Rule error: {err}"),
                                            Language::Ru => format!("Ошибка правила: {err}"),
                                        })
                                        .text_size(11)
                                        .text_color(theme.danger_text);
                                    }
                                }
                            }
                        });
                });
            }
            if let Some((a, b)) = swap_indices {
                rules.highlights.swap(a, b);
            }
            if let Some(i) = delete_idx {
                rules.highlights.remove(i);
            }
        }
        RulesSubTab::Ignores => {
            let mut swap_indices: Option<(usize, usize)> = None;
            let mut delete_idx: Option<usize> = None;
            let len = rules.ignores.len();
            if len == 0 {
                ui.text(tr(
                    lang,
                    "No ignore rules configured yet.",
                    "Правила игнорирования пока не добавлены.",
                ))
                .text_size(12)
                .text_color(theme.text2);
            }
            for (idx, rule) in rules.ignores.iter_mut().enumerate() {
                let rule_id = rule.id.clone();
                let is_open = expanded_id.as_deref() == Some(rule_id.as_str());
                let title = rule
                    .name
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(if rule.pattern.is_empty() {
                        tr(lang, "(untitled ignore)", "(игнор без названия)")
                    } else {
                        rule.pattern.as_str()
                    })
                    .to_string();

                ui.key(rule_id.as_str(), |ui| {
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
                                    ui.row().gap(8).items_center().fill().children(|ui| {
                                        switch_toggle(ui, theme, &mut rule.enabled, true);
                                        ui.text(&title)
                                            .text_size(13)
                                            .font_semibold()
                                            .text_color(theme.text)
                                            .truncate();
                                    });
                                    ui.row().gap(4).children(|ui| {
                                        if idx > 0
                                            && action_button(
                                                ui,
                                                theme,
                                                tr(lang, "Up", "Вверх"),
                                                ActionButtonVariant::Ghost,
                                                false,
                                            )
                                            .clicked()
                                        {
                                            swap_indices = Some((idx, idx - 1));
                                        }
                                        if idx + 1 < len
                                            && action_button(
                                                ui,
                                                theme,
                                                tr(lang, "Down", "Вниз"),
                                                ActionButtonVariant::Ghost,
                                                false,
                                            )
                                            .clicked()
                                        {
                                            swap_indices = Some((idx, idx + 1));
                                        }
                                        if action_button(
                                            ui,
                                            theme,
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
                                            *expanded_id =
                                                if is_open { None } else { Some(rule_id.clone()) };
                                        }
                                        if action_button(
                                            ui,
                                            theme,
                                            tr(lang, "Delete", "Удалить"),
                                            ActionButtonVariant::Danger,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            delete_idx = Some(idx);
                                        }
                                    });
                                });

                            if is_open {
                                let mut name_buf = rule.name.clone().unwrap_or_default();
                                if form_input(
                                    ui,
                                    theme,
                                    &mut name_buf,
                                    tr(
                                        lang,
                                        "Rule name (optional)",
                                        "Название правила (необязательно)",
                                    ),
                                )
                                .changed()
                                {
                                    let t = name_buf.trim().to_string();
                                    rule.name = (!t.is_empty()).then_some(t);
                                }
                                form_input(
                                    ui,
                                    theme,
                                    &mut rule.pattern,
                                    tr(
                                        lang,
                                        "Pattern or username...",
                                        "Шаблон или имя пользователя...",
                                    ),
                                );
                                ui.row().gap(8).items_center().children(|ui| {
                                    ui.text(tr(lang, "Target", "Цель"))
                                        .text_size(12)
                                        .text_color(theme.text2);
                                    toggle_group(
                                        ui,
                                        theme,
                                        &mut rule.target,
                                        &[
                                            (
                                                IgnoreTarget::Message,
                                                tr(lang, "Message", "Сообщение"),
                                            ),
                                            (IgnoreTarget::User, tr(lang, "User", "Пользователь")),
                                        ],
                                    );
                                });
                                let mut action = rule.action.unwrap_or(IgnoreAction::Hide);
                                ui.row().gap(8).items_center().children(|ui| {
                                    ui.text(tr(lang, "Action", "Действие"))
                                        .text_size(12)
                                        .text_color(theme.text2);
                                    if toggle_group(
                                        ui,
                                        theme,
                                        &mut action,
                                        &[
                                            (IgnoreAction::Hide, tr(lang, "Hide", "Скрыть")),
                                            (
                                                IgnoreAction::Replace,
                                                tr(lang, "Replace", "Заменить"),
                                            ),
                                            (
                                                IgnoreAction::SuppressHighlights,
                                                tr(lang, "Suppress highlights", "Без подсветки"),
                                            ),
                                        ],
                                    ) {
                                        rule.action = Some(action);
                                    }
                                });
                                if action == IgnoreAction::Replace {
                                    let mut rep = rule.replacement.clone().unwrap_or_default();
                                    if form_input(
                                        ui,
                                        theme,
                                        &mut rep,
                                        tr(lang, "Replacement text...", "Текст замены..."),
                                    )
                                    .changed()
                                    {
                                        rule.replacement = Some(rep);
                                    }
                                } else if action == IgnoreAction::Hide {
                                    ui.row().gap(6).items_center().children(|ui| {
                                        switch_toggle(ui, theme, &mut rule.placeholder, true);
                                        ui.text(tr(
                                            lang,
                                            "Show ignored placeholder line",
                                            "Показывать заглушку скрытого сообщения",
                                        ))
                                        .text_size(12)
                                        .text_color(theme.text);
                                    });
                                }
                                ui.flow().gap(12).children(|ui| {
                                    for (lbl, flag) in [
                                        (tr(lang, "Regex", "Рег. выражение"), &mut rule.regex),
                                        (
                                            tr(lang, "Case sensitive", "Учитывать регистр"),
                                            &mut rule.case_sensitive,
                                        ),
                                        (
                                            tr(lang, "Whole word", "Слово целиком"),
                                            &mut rule.whole_word,
                                        ),
                                    ] {
                                        ui.row().gap(5).items_center().children(|ui| {
                                            switch_toggle(ui, theme, flag, true);
                                            ui.text(lbl).text_size(12).text_color(theme.text);
                                        });
                                    }
                                });
                            }
                        });
                });
            }
            if let Some((a, b)) = swap_indices {
                rules.ignores.swap(a, b);
            }
            if let Some(i) = delete_idx {
                rules.ignores.remove(i);
            }
        }
        RulesSubTab::Filters => {
            settings_row(
                ui,
                theme,
                tr(lang, "Filter own messages", "Фильтровать свои сообщения"),
                Some(tr(
                    lang,
                    "Apply active pane filters to your own sent messages",
                    "Применять активные фильтры панели к вашим собственным сообщениям",
                )),
                narrow,
                |ui| {
                    switch_toggle(ui, theme, &mut rules.filter_own_messages, true);
                },
            );
            hairline_h(ui, theme.border);

            let mut delete_idx: Option<usize> = None;
            if rules.filters.is_empty() {
                ui.text(tr(
                    lang,
                    "No saved filters configured yet.",
                    "Сохранённые фильтры пока не добавлены.",
                ))
                .text_size(12)
                .text_color(theme.text2);
            }
            for (idx, flt) in rules.filters.iter_mut().enumerate() {
                let fid = flt.id.clone();
                let is_open = expanded_id.as_deref() == Some(fid.as_str());
                ui.key(fid.as_str(), |ui| {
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
                                    ui.text(&flt.name)
                                        .text_size(13)
                                        .font_semibold()
                                        .text_color(theme.text)
                                        .truncate();
                                    ui.row().gap(4).children(|ui| {
                                        if action_button(
                                            ui,
                                            theme,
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
                                            *expanded_id = if is_open {
                                                None
                                            } else {
                                                Some(fid.clone())
                                            };
                                        }
                                        if action_button(
                                            ui,
                                            theme,
                                            tr(lang, "Delete", "Удалить"),
                                            ActionButtonVariant::Danger,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            delete_idx = Some(idx);
                                        }
                                    });
                                });

                            if is_open {
                                form_input(
                                    ui,
                                    theme,
                                    &mut flt.name,
                                    tr(lang, "Filter name", "Название фильтра"),
                                );
                                ui.textarea(&mut flt.expression)
                                    .placeholder(
                                        r#"author.badges contains "moderator" || flags.highlighted"#,
                                    )
                                    .multiline(3)
                                    .max_rows(5)
                                    .w_fill();
                                ui.row().gap(6).children(|ui| {
                                    for (lbl, expr) in [
                                        (
                                            tr(lang, "Mods & VIPs", "Модераторы и VIP"),
                                            r#"author.badges contains "moderator" || author.badges contains "vip""#,
                                        ),
                                        (
                                            tr(lang, "Highlighted only", "Только подсвеченные"),
                                            "flags.highlighted",
                                        ),
                                    ] {
                                        if action_button(
                                            ui,
                                            theme,
                                            lbl,
                                            ActionButtonVariant::Ghost,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            flt.expression = expr.to_string();
                                        }
                                    }
                                });
                                match CompiledFilter::compile(&flt.expression) {
                                    Ok(compiled) => {
                                        let ctx = FilterContext::default();
                                        let matched: Vec<&crate::model::NormalizedChatMessage> =
                                            sample_messages
                                                .iter()
                                                .filter(|m| compiled.matches(m, &ctx))
                                                .collect();
                                        ui.text(match lang {
                                            Language::En => format!(
                                                "Matches {} of {} retained messages",
                                                matched.len(),
                                                sample_messages.len()
                                            ),
                                            Language::Ru => format!(
                                                "Совпадений: {} из {} сообщений в буфере",
                                                matched.len(),
                                                sample_messages.len()
                                            ),
                                        })
                                        .text_size(11)
                                        .text_color(theme.success_text);
                                        for m in matched.iter().rev().take(3) {
                                            ui.text(format!(
                                                "{}: {}",
                                                m.author.display_name,
                                                m.text.chars().take(80).collect::<String>()
                                            ))
                                            .text_size(11)
                                            .text_color(theme.text2)
                                            .truncate();
                                        }
                                    }
                                    Err(err) => {
                                        ui.text(match lang {
                                            Language::En => format!("Filter syntax error: {err}"),
                                            Language::Ru => {
                                                format!("Ошибка синтаксиса фильтра: {err}")
                                            }
                                        })
                                        .text_size(11)
                                        .text_color(theme.danger_text);
                                    }
                                }
                            }
                        });
                });
            }
            if let Some(i) = delete_idx {
                rules.filters.remove(i);
            }
        }
    }
}
