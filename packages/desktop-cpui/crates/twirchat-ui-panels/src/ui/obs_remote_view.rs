use std::collections::{HashMap, HashSet};

use cpui::{Color, CursorIcon, Key, Scrollbar, Sizing, Ui};
use uuid::Uuid;

use crate::assets::UiIcon;
use crate::i18n::tr;
use crate::integrations::{ObsAudioInput, ObsReplayBufferState, ObsSceneItem};
use crate::model::Language;
use crate::runtime::{AppRuntime, ObsConnectionProfile};
use crate::ui::widgets::{
    ActionButtonVariant, action_button, form_input, form_input_autofocus, hairline_h,
    modal_backdrop_and_card, slider_bar, toggle_group, ui_icon,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObsConfirmAction {
    Stream(bool),
    Record(bool),
    SwitchProfile(String),
    SwitchCollection(String),
    RemoveProfile(String),
    SaveActiveProfile,
}

#[derive(Debug, Default, Clone)]
pub struct ObsProfileEditorState {
    pub open: bool,
    pub focus_name_next: bool,
    pub editing_id: Option<String>,
    pub name: String,
    pub url: String,
    pub password: String,
    pub show_password: bool,
    pub clear_password: bool,
    pub error: Option<String>,
}

#[derive(Debug)]
pub struct ObsUiState {
    pub selected_profile_id: Option<String>,
    pub profile_editor: ObsProfileEditorState,
    pub confirm_action: Option<ObsConfirmAction>,
    pub transition_duration_buf: String,
    pub scenes_thumbnails: bool,
    pub scenes_page: usize,
    pub scenes_editing: bool,
    pub scene_rename_bufs: HashMap<String, String>,
    pub sources_open: bool,
    pub sources_target_preview: bool,
    pub profiles_menu_open: bool,
    pub collections_menu_open: bool,
    pub hidden_inputs: HashSet<String>,
    pub db_inputs: HashMap<String, String>,
    pub switch_scene_name: Option<String>,
}

impl Default for ObsUiState {
    fn default() -> Self {
        Self {
            selected_profile_id: None,
            profile_editor: ObsProfileEditorState::default(),
            confirm_action: None,
            transition_duration_buf: "300".to_string(),
            scenes_thumbnails: false,
            scenes_page: 0,
            scenes_editing: false,
            scene_rename_bufs: HashMap::new(),
            sources_open: true,
            sources_target_preview: false,
            profiles_menu_open: false,
            collections_menu_open: false,
            hidden_inputs: HashSet::new(),
            db_inputs: HashMap::new(),
            switch_scene_name: None,
        }
    }
}

/// Parses an OBS WebSocket connection link (`obsws://host:port/password` or `ws://host:port`)
/// into `(ws_url, optional_password)`.
pub fn parse_obsws_url(raw: &str) -> Result<(String, Option<String>), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Clipboard does not contain an OBS link".to_string());
    }
    if let Some(rest) = trimmed
        .strip_prefix("obsws://")
        .or_else(|| trimmed.strip_prefix("OBSWS://"))
    {
        let (host_port, pw) = match rest.split_once('/') {
            Some((hp, p)) => (hp, Some(p)),
            None => (rest, None),
        };
        let host_port = host_port.trim();
        if host_port.is_empty() {
            return Err("Missing host in obsws:// link".to_string());
        }
        let ws_url = format!("ws://{host_port}");
        let password = pw.and_then(|p| {
            let decoded = urlencoding::decode(p)
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| p.to_string());
            (!decoded.is_empty()).then_some(decoded)
        });
        return Ok((ws_url, password));
    }
    if trimmed.starts_with("ws://") || trimmed.starts_with("wss://") {
        return Ok((trimmed.to_string(), None));
    }
    Err("Expected an obsws://host:port/password or ws://host:port URL".to_string())
}

/// Formats milliseconds as `HH:MM:SS` for OBS stream & recording duration timers.
pub fn format_obs_duration(ms: u64) -> String {
    let total_secs = ms / 1000;
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

/// Renders the full 1-to-1 `ObsRemoteController` view.
pub fn render_obs_remote_view(ui: &mut Ui<'_>, runtime: &mut AppRuntime, obs_ui: &mut ObsUiState) {
    let theme = runtime.resolved_theme;
    let lang = runtime.prefs.app_settings.language;
    let (win_w, _) = ui.window_size();
    let narrow = win_w < 900.0;

    // Default-select the first profile if none selected yet.
    if obs_ui.selected_profile_id.is_none()
        && let Some(first) = runtime.obs_profiles.first()
    {
        obs_ui.selected_profile_id = Some(first.id.clone());
    }

    // Trigger 1s live screenshot + snapshot poll while OBS Remote is visible & connected.
    let thumb_scenes: Vec<String> = if obs_ui.scenes_thumbnails
        && let Some(snap) = runtime.obs_snapshot.as_ref()
    {
        snap.scenes
            .iter()
            .filter(|s| obs_ui.scenes_editing || !s.name.to_lowercase().contains("(hidden)"))
            .skip(obs_ui.scenes_page * 6)
            .take(6)
            .map(|s| s.name.clone())
            .collect()
    } else {
        Vec::new()
    };
    runtime.poll_obs_live_data(thumb_scenes);

    let profiles = runtime.obs_profiles.clone();
    let connected_id = runtime.obs_connected_profile_id.clone();
    let connecting = runtime.obs_connecting;
    let obs_error = runtime.obs_error.clone();
    let snap = runtime.obs_snapshot.clone();
    let meters = runtime.obs_meters.clone();
    let prog_frame = runtime.obs_program_frame.clone();
    let prev_frame = runtime.obs_preview_frame.clone();
    let scene_thumbs = runtime.obs_scene_thumbs.clone();

    let mut actions = PendingObsActions::default();

    ui.column().fill().bg(theme.bg).overflow_hidden().children(|ui| {
        // 1. Header: title, live status, Add connection + profile switcher row
        ui.column()
            .w_fill()
            .p(16)
            .gap(10)
            .bg(theme.bg)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.column().gap(2).children(|ui| {
                            ui.text("OBS Remote")
                                .text_size(20)
                                .font_bold()
                                .text_color(theme.text);
                            let active_prof_name = connected_id
                                .as_deref()
                                .or(obs_ui.selected_profile_id.as_deref())
                                .and_then(|id| profiles.iter().find(|p| p.id == id))
                                .map(|p| p.name.as_str())
                                .unwrap_or(tr(lang, "No profile", "Нет профиля"));
                            let (status_txt, status_col) = if connecting {
                                (
                                    match lang {
                                        Language::En => format!("Connecting to {active_prof_name}..."),
                                        Language::Ru => format!("Подключение к {active_prof_name}..."),
                                    },
                                    theme.warning_text,
                                )
                            } else if let Some(s) = &snap
                                && s.connected
                            {
                                (
                                    match lang {
                                        Language::En => format!(
                                            "Connected · OBS {} · {active_prof_name}",
                                            if s.version.is_empty() { "v5" } else { &s.version }
                                        ),
                                        Language::Ru => format!(
                                            "Подключено · OBS {} · {active_prof_name}",
                                            if s.version.is_empty() { "v5" } else { &s.version }
                                        ),
                                    },
                                    theme.success_text,
                                )
                            } else {
                                (
                                    match lang {
                                        Language::En => format!("Disconnected · {active_prof_name}"),
                                        Language::Ru => format!("Отключено · {active_prof_name}"),
                                    },
                                    theme.text2,
                                )
                            };
                            ui.text(status_txt).text_size(11).text_color(status_col);
                        });

                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "+ Add connection", "+ Добавить подключение"),
                            ActionButtonVariant::Accent,
                            false,
                        )
                        .clicked()
                        {
                            obs_ui.profile_editor = ObsProfileEditorState {
                                open: true,
                                focus_name_next: true,
                                editing_id: None,
                                name: format!("OBS {}", profiles.len() + 1),
                                url: "ws://127.0.0.1:4455".to_string(),
                                password: String::new(),
                                show_password: false,
                                clear_password: false,
                                error: None,
                            };
                        }
                    });

                // Profile switcher + Connect/Disconnect/Edit/Remove
                if !profiles.is_empty() {
                    let selected_id = obs_ui.selected_profile_id.clone();
                    let is_this_connected = selected_id.is_some() && selected_id == connected_id;
                    ui.flow().w_fill().gap(6).items_center().children(|ui| {
                        for prof in &profiles {
                            let is_sel = selected_id.as_deref() == Some(prof.id.as_str());
                            let is_live_prof = connected_id.as_deref() == Some(prof.id.as_str());
                            let (_, r) = ui
                                .row()
                                .px(10)
                                .py(6)
                                .gap(6)
                                .rounded(6)
                                .bg(if is_sel {
                                    theme.accent.tint20
                                } else {
                                    theme.surface2
                                })
                                .border(
                                    1,
                                    if is_sel {
                                        theme.accent.primary
                                    } else {
                                        theme.border
                                    },
                                )
                                .items_center()
                                .children_with_response(|ui| {
                                    if is_live_prof {
                                        ui.row()
                                            .size(6, 6)
                                            .rounded_full()
                                            .bg(Color::hex(0x22C55E));
                                    }
                                    ui.text(&prof.name)
                                        .text_size(12)
                                        .font_medium()
                                        .text_color(if is_sel { theme.link } else { theme.text });
                                });
                            if r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if r.clicked() {
                                obs_ui.selected_profile_id = Some(prof.id.clone());
                            }
                        }

                        if let Some(sel_prof) = selected_id
                            .as_deref()
                            .and_then(|id| profiles.iter().find(|p| p.id == id))
                        {
                            if is_this_connected {
                                if action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Disconnect", "Отключить"),
                                    ActionButtonVariant::Danger,
                                    false,
                                )
                                .clicked()
                                {
                                    actions.disconnect = true;
                                }
                            } else if action_button(
                                ui,
                                &theme,
                                if connecting {
                                    tr(lang, "Connecting...", "Подключение...")
                                } else {
                                    tr(lang, "Connect", "Подключить")
                                },
                                ActionButtonVariant::Accent,
                                connecting,
                            )
                            .clicked()
                                && !connecting
                            {
                                actions.connect_profile = Some(sel_prof.clone());
                            }

                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Edit", "Изменить"),
                                ActionButtonVariant::Default,
                                false,
                            )
                            .clicked()
                            {
                                obs_ui.profile_editor = ObsProfileEditorState {
                                    open: true,
                                    focus_name_next: true,
                                    editing_id: Some(sel_prof.id.clone()),
                                    name: sel_prof.name.clone(),
                                    url: sel_prof.url.clone(),
                                    password: runtime.load_obs_profile_password(&sel_prof.id),
                                    show_password: false,
                                    clear_password: false,
                                    error: None,
                                };
                            }

                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Remove", "Удалить"),
                                ActionButtonVariant::Danger,
                                false,
                            )
                            .clicked()
                            {
                                obs_ui.confirm_action =
                                    Some(ObsConfirmAction::RemoveProfile(sel_prof.id.clone()));
                            }
                        }
                    });
                }

                if let Some(err) = &obs_error {
                    ui.row()
                        .w_fill()
                        .p(8)
                        .rounded(6)
                        .bg(theme.semantic.error.alpha(0.14))
                        .border(1, theme.semantic.error.alpha(0.35))
                        .children(|ui| {
                            ui.text(err).text_size(12).text_color(theme.danger_text);
                        });
                }
            });

        hairline_h(ui, theme.border);

        // 2. Scrollable Body
        ui.scroll()
            .fill()
            .scrollbar(Scrollbar::Auto)
            .children(|ui| {
                ui.column().w_fill().p(16).gap(18).children(|ui| {
                    if profiles.is_empty() {
                        ui.column()
                            .w_fill()
                            .p(28)
                            .gap(10)
                            .rounded(12)
                            .bg(theme.surface)
                            .border(1, theme.border)
                            .items_center()
                            .children(|ui| {
                                ui_icon(
                                    ui,
                                    &mut runtime.icon_cache,
                                    UiIcon::Monitor,
                                    28.0,
                                    theme.text2,
                                );
                                ui.text(tr(
                                    lang,
                                    "No OBS connections configured",
                                    "Подключения OBS не настроены",
                                ))
                                .text_size(15)
                                .font_semibold()
                                .text_color(theme.text);
                                ui.text(tr(
                                    lang,
                                    "Add an OBS WebSocket v5 connection or paste an obsws:// link from OBS Tools -> WebSocket Server Settings.",
                                    "Добавьте подключение OBS WebSocket v5 или вставьте ссылку obsws:// из меню Инструменты -> Настройки сервера WebSocket в OBS.",
                                ))
                                .text_size(12)
                                .text_color(theme.text2);
                            });
                        return;
                    }

                    let Some(s) = &snap else {
                        ui.column()
                            .w_fill()
                            .p(24)
                            .gap(6)
                            .rounded(12)
                            .bg(theme.surface)
                            .border(1, theme.border)
                            .items_center()
                            .children(|ui| {
                                ui.text(tr(
                                    lang,
                                    "Select a connection above and click Connect to control OBS Studio.",
                                    "Выберите подключение выше и нажмите «Подключить» для управления OBS Studio.",
                                ))
                                .text_size(13)
                                .text_color(theme.text2);
                            });
                        return;
                    };

                    // ── Transport & Output Controls Bar ─────────────────────
                    ui.flow().w_fill().gap(6).items_center().children(|ui| {
                        // Stream
                        if s.stream.active {
                            let lbl = match lang {
                                Language::En => format!(
                                    "Stop stream ({})",
                                    format_obs_duration(s.stream.duration_ms)
                                ),
                                Language::Ru => format!(
                                    "Остановить стрим ({})",
                                    format_obs_duration(s.stream.duration_ms)
                                ),
                            };
                            if action_button(ui, &theme, &lbl, ActionButtonVariant::Danger, false)
                                .clicked()
                            {
                                obs_ui.confirm_action = Some(ObsConfirmAction::Stream(false));
                            }
                        } else if action_button(
                            ui,
                            &theme,
                            tr(lang, "Go live", "Начать стрим"),
                            ActionButtonVariant::Accent,
                            false,
                        )
                        .clicked()
                        {
                            obs_ui.confirm_action = Some(ObsConfirmAction::Stream(true));
                        }

                        // Record
                        if s.record.active {
                            let lbl = match lang {
                                Language::En => format!(
                                    "Stop recording ({})",
                                    format_obs_duration(s.record.duration_ms)
                                ),
                                Language::Ru => format!(
                                    "Остановить запись ({})",
                                    format_obs_duration(s.record.duration_ms)
                                ),
                            };
                            if action_button(ui, &theme, &lbl, ActionButtonVariant::Danger, false)
                                .clicked()
                            {
                                obs_ui.confirm_action = Some(ObsConfirmAction::Record(false));
                            }
                            if action_button(
                                ui,
                                &theme,
                                if s.record.paused {
                                    tr(lang, "Resume recording", "Продолжить запись")
                                } else {
                                    tr(lang, "Pause recording", "Пауза записи")
                                },
                                ActionButtonVariant::Default,
                                false,
                            )
                            .clicked()
                            {
                                actions.record_pause = Some(!s.record.paused);
                            }
                        } else if action_button(
                            ui,
                            &theme,
                            tr(lang, "Start recording", "Начать запись"),
                            ActionButtonVariant::Default,
                            false,
                        )
                        .clicked()
                        {
                            obs_ui.confirm_action = Some(ObsConfirmAction::Record(true));
                        }

                        // Virtual Camera
                        let vcam_lbl = if !s.virtual_camera_available {
                            tr(
                                lang,
                                "Virtual Camera (Unavailable)",
                                "Вирт. камера (недоступна)",
                            )
                        } else if s.virtual_camera {
                            tr(lang, "Stop Virtual Camera", "Остановить вирт. камеру")
                        } else {
                            tr(lang, "Start Virtual Camera", "Включить вирт. камеру")
                        };
                        if action_button(
                            ui,
                            &theme,
                            vcam_lbl,
                            if s.virtual_camera {
                                ActionButtonVariant::Accent
                            } else {
                                ActionButtonVariant::Default
                            },
                            !s.virtual_camera_available,
                        )
                        .clicked()
                            && s.virtual_camera_available
                        {
                            actions.virtual_cam = Some(!s.virtual_camera);
                        }

                        // Replay Buffer + Save Replay
                        match s.replay_buffer {
                            ObsReplayBufferState::Unavailable => {
                                action_button(
                                    ui,
                                    &theme,
                                    tr(
                                        lang,
                                        "Replay Buffer (Unavailable)",
                                        "Буфер повторов (недоступен)",
                                    ),
                                    ActionButtonVariant::Default,
                                    true,
                                );
                            }
                            ObsReplayBufferState::Stopped => {
                                if action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Start Replay Buffer", "Включить буфер повторов"),
                                    ActionButtonVariant::Default,
                                    false,
                                )
                                .clicked()
                                {
                                    actions.replay_buffer = Some(true);
                                }
                            }
                            ObsReplayBufferState::Active => {
                                if action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Stop Replay Buffer", "Остановить буфер повторов"),
                                    ActionButtonVariant::Danger,
                                    false,
                                )
                                .clicked()
                                {
                                    actions.replay_buffer = Some(false);
                                }
                                if action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Save replay", "Сохранить повтор"),
                                    ActionButtonVariant::Accent,
                                    false,
                                )
                                .clicked()
                                {
                                    actions.save_replay = true;
                                }
                            }
                        }

                        // Studio Mode toggle
                        if action_button(
                            ui,
                            &theme,
                            if s.studio_mode {
                                tr(lang, "Studio Mode: ON", "Режим студии: ВКЛ")
                            } else {
                                tr(lang, "Studio Mode: OFF", "Режим студии: ВЫКЛ")
                            },
                            if s.studio_mode {
                                ActionButtonVariant::Accent
                            } else {
                                ActionButtonVariant::Default
                            },
                            false,
                        )
                        .clicked()
                        {
                            actions.studio_mode = Some(!s.studio_mode);
                        }
                    });

                    // ── Profile & Scene Collection Switchers ────────────────
                    ui.flow().w_fill().gap(10).items_start().children(|ui| {
                        ui.column().gap(4).children(|ui| {
                            if action_button(
                                ui,
                                &theme,
                                &match lang {
                                    Language::En => format!("Profile: {}", s.profile),
                                    Language::Ru => format!("Профиль: {}", s.profile),
                                },
                                ActionButtonVariant::Default,
                                s.profiles.is_empty(),
                            )
                            .clicked()
                            {
                                obs_ui.profiles_menu_open = !obs_ui.profiles_menu_open;
                            }
                            if obs_ui.profiles_menu_open {
                                ui.column()
                                    .p(4)
                                    .gap(2)
                                    .rounded(7)
                                    .bg(theme.surface)
                                    .border(1, theme.border)
                                    .children(|ui| {
                                        for p in &s.profiles {
                                            let is_cur = p == &s.profile;
                                            if action_button(
                                                ui,
                                                &theme,
                                                p,
                                                if is_cur {
                                                    ActionButtonVariant::Accent
                                                } else {
                                                    ActionButtonVariant::Ghost
                                                },
                                                false,
                                            )
                                            .clicked()
                                            {
                                                obs_ui.profiles_menu_open = false;
                                                if !is_cur {
                                                    obs_ui.confirm_action = Some(
                                                        ObsConfirmAction::SwitchProfile(p.clone()),
                                                    );
                                                }
                                            }
                                        }
                                    });
                            }
                        });

                        ui.column().gap(4).children(|ui| {
                            if action_button(
                                ui,
                                &theme,
                                &match lang {
                                    Language::En => format!("Scene Collection: {}", s.collection),
                                    Language::Ru => format!("Коллекция сцен: {}", s.collection),
                                },
                                ActionButtonVariant::Default,
                                s.collections.is_empty(),
                            )
                            .clicked()
                            {
                                obs_ui.collections_menu_open = !obs_ui.collections_menu_open;
                            }
                            if obs_ui.collections_menu_open {
                                ui.column()
                                    .p(4)
                                    .gap(2)
                                    .rounded(7)
                                    .bg(theme.surface)
                                    .border(1, theme.border)
                                    .children(|ui| {
                                        for c in &s.collections {
                                            let is_cur = c == &s.collection;
                                            if action_button(
                                                ui,
                                                &theme,
                                                c,
                                                if is_cur {
                                                    ActionButtonVariant::Accent
                                                } else {
                                                    ActionButtonVariant::Ghost
                                                },
                                                false,
                                            )
                                            .clicked()
                                            {
                                                obs_ui.collections_menu_open = false;
                                                if !is_cur {
                                                    obs_ui.confirm_action = Some(
                                                        ObsConfirmAction::SwitchCollection(
                                                            c.clone(),
                                                        ),
                                                    );
                                                }
                                            }
                                        }
                                    });
                            }
                        });
                    });

                    // ── Main Two-Column Workspace (Preview/Stats + Scenes/Sources) ──
                    if narrow {
                        ui.column().w_fill().gap(16).children(|ui| {
                            render_preview_and_stats_column(
                                ui,
                                &theme,
                                lang,
                                s,
                                obs_ui,
                                prog_frame.as_ref(),
                                prev_frame.as_ref(),
                                &mut actions,
                            );
                            render_scenes_and_sources_column(
                                ui,
                                &theme,
                                lang,
                                s,
                                obs_ui,
                                &scene_thumbs,
                                &mut actions,
                                true,
                            );
                        });
                    } else {
                        ui.row().w_fill().gap(16).items_start().children(|ui| {
                            render_preview_and_stats_column(
                                ui,
                                &theme,
                                lang,
                                s,
                                obs_ui,
                                prog_frame.as_ref(),
                                prev_frame.as_ref(),
                                &mut actions,
                            );
                            render_scenes_and_sources_column(
                                ui,
                                &theme,
                                lang,
                                s,
                                obs_ui,
                                &scene_thumbs,
                                &mut actions,
                                false,
                            );
                        });
                    }

                    // ── Bottom: Audio Mixer + Stereo Peak Meters + Panic ────
                    render_audio_mixer_section(ui, &theme, lang, s, obs_ui, &meters, &mut actions);
                });
            });
    });

    // 3. Modals (Profile Editor + Confirmation Modal)
    render_obs_profile_editor_modal(ui, runtime, obs_ui);
    render_obs_confirm_modal(ui, runtime, obs_ui, &mut actions);

    // 4. Execute deferred OBS actions
    apply_pending_obs_actions(runtime, obs_ui, actions);
}

#[allow(clippy::too_many_arguments)]
fn render_preview_and_stats_column(
    ui: &mut Ui<'_>,
    theme: &crate::theme::ResolvedTheme,
    lang: Language,
    snap: &crate::integrations::ObsRemoteSnapshot,
    obs_ui: &mut ObsUiState,
    prog_frame: Option<&(String, cpui::Bitmap)>,
    prev_frame: Option<&(String, cpui::Bitmap)>,
    actions: &mut PendingObsActions,
) {
    ui.column().fill().gap(12).children(|ui| {
        // Live 16:9 Program (& Studio Mode Preview) frames
        ui.row().w_fill().gap(12).children(|ui| {
            if snap.studio_mode {
                render_preview_frame_box(
                    ui,
                    theme,
                    lang,
                    tr(lang, "Preview", "Предпросмотр"),
                    Color::hex(0x22C55E),
                    &snap.preview_scene,
                    prev_frame,
                );
            }
            render_preview_frame_box(
                ui,
                theme,
                lang,
                tr(lang, "Program", "Эфир"),
                Color::hex(0xEF4444),
                &snap.program_scene,
                prog_frame,
            );
        });

        // Studio Mode Transitions Bar
        if snap.studio_mode && !snap.transitions.is_empty() {
            ui.column()
                .w_fill()
                .p(12)
                .gap(8)
                .rounded(10)
                .bg(theme.surface)
                .border(1, theme.border)
                .children(|ui| {
                    ui.row().w_fill().gap(10).items_center().children(|ui| {
                        ui.text(tr(lang, "Transitions", "Переходы"))
                            .text_size(12)
                            .font_bold()
                            .text_color(theme.text);
                        ui.text(tr(lang, "Duration (ms):", "Длительность (мс):"))
                            .text_size(11)
                            .text_color(theme.text2);
                        ui.row().w(72).children(|ui| {
                            form_input(ui, theme, &mut obs_ui.transition_duration_buf, "300");
                        });
                    });
                    ui.flow().w_fill().gap(6).children(|ui| {
                        for tr in &snap.transitions {
                            let is_cur = tr.name == snap.transition;
                            if action_button(
                                ui,
                                theme,
                                &tr.name,
                                if is_cur {
                                    ActionButtonVariant::Accent
                                } else {
                                    ActionButtonVariant::Default
                                },
                                false,
                            )
                            .clicked()
                            {
                                let ms = obs_ui
                                    .transition_duration_buf
                                    .trim()
                                    .parse::<u64>()
                                    .ok()
                                    .map(|v| v.clamp(50, 20_000));
                                actions.trigger_transition = Some((tr.name.clone(), ms));
                            }
                        }
                    });
                });
        }

        // OBS Stats & Stream Stats cards
        ui.row().w_fill().gap(10).children(|ui| {
            if let Some(st) = &snap.stats {
                let disk_gib = st.available_disk_space / 1024.0;
                ui.column()
                    .fill()
                    .p(12)
                    .gap(4)
                    .rounded(10)
                    .bg(theme.surface)
                    .border(1, theme.border)
                    .children(|ui| {
                        ui.text(tr(lang, "OBS Stats", "Статистика OBS"))
                            .text_size(11)
                            .font_bold()
                            .text_color(theme.text2);
                        ui.text(format!(
                            "FPS: {:.1} · CPU: {:.1}% · {}: {:.1}ms",
                            st.active_fps,
                            st.cpu_usage,
                            tr(lang, "Render", "Рендер"),
                            st.average_frame_render_time
                        ))
                        .text_size(12)
                        .text_color(theme.text);
                        ui.text(match lang {
                            Language::En => format!(
                                "Skipped: {} render / {} output · Free disk: {:.1} GiB",
                                st.render_skipped_frames, st.output_skipped_frames, disk_gib
                            ),
                            Language::Ru => format!(
                                "Пропуски: {} рендер / {} вывод · Диск: {:.1} ГБ",
                                st.render_skipped_frames, st.output_skipped_frames, disk_gib
                            ),
                        })
                        .text_size(11)
                        .text_color(theme.text2);
                    });
            }

            ui.column()
                .fill()
                .p(12)
                .gap(4)
                .rounded(10)
                .bg(theme.surface)
                .border(1, theme.border)
                .children(|ui| {
                    ui.text(tr(lang, "Stream Output", "Вывод стрима"))
                        .text_size(11)
                        .font_bold()
                        .text_color(theme.text2);
                    if snap.stream.active {
                        let drop_pct = if snap.stream.frames > 0 {
                            (snap.stream.skipped_frames as f64 / snap.stream.frames as f64) * 100.0
                        } else {
                            0.0
                        };
                        ui.text(format!(
                            "{} {} · {:.0} kbps",
                            tr(lang, "LIVE", "В ЭФИРЕ"),
                            format_obs_duration(snap.stream.duration_ms),
                            snap.stream.bitrate_kbps
                        ))
                        .text_size(12)
                        .font_semibold()
                        .text_color(theme.success_text);
                        ui.text(match lang {
                            Language::En => format!(
                                "Dropped: {:.2}% · Congestion: {:.0}%",
                                drop_pct,
                                snap.stream.congestion * 100.0
                            ),
                            Language::Ru => format!(
                                "Потери: {:.2}% · Загрузка сети: {:.0}%",
                                drop_pct,
                                snap.stream.congestion * 100.0
                            ),
                        })
                        .text_size(11)
                        .text_color(theme.text2);
                    } else {
                        ui.text(tr(lang, "Stream is offline", "Стрим не в сети"))
                            .text_size(12)
                            .text_color(theme.text2);
                    }
                });
        });
    });
}

#[doc(hidden)]
pub fn render_preview_frame_box(
    ui: &mut Ui<'_>,
    theme: &crate::theme::ResolvedTheme,
    lang: Language,
    heading: &str,
    accent: Color,
    scene_name: &str,
    frame: Option<&(String, cpui::Bitmap)>,
) -> cpui::Rect {
    let (_, card_resp) = ui
        .column()
        .fill()
        .gap(4)
        .rounded(8)
        .bg(theme.surface)
        .border(1, theme.border)
        .children_with_response(|ui| {
            ui.row()
                .w_fill()
                .px(10)
                .py(6)
                .gap(6)
                .items_center()
                .children(|ui| {
                    ui.row().size(7, 7).rounded_full().bg(accent);
                    ui.text(heading)
                        .text_size(11)
                        .font_bold()
                        .text_color(accent);
                    ui.text(scene_name)
                        .text_size(11)
                        .text_color(theme.text2)
                        .truncate();
                });

            ui.row()
                .w_fill()
                .aspect_ratio(16.0 / 9.0)
                .bg(Color::hex(0x101014))
                .center()
                .overflow_hidden()
                .children(|ui| {
                    if let Some((_, bmp)) = frame {
                        ui.image(bmp).size(Sizing::FILL, Sizing::FILL);
                    } else {
                        ui.text(tr(
                            lang,
                            "Waiting for OBS frame...",
                            "Ожидание кадра OBS...",
                        ))
                        .text_size(12)
                        .text_color(theme.text2);
                    }
                });
        });
    card_resp.rect()
}

#[allow(clippy::too_many_arguments)]
fn render_scenes_and_sources_column(
    ui: &mut Ui<'_>,
    theme: &crate::theme::ResolvedTheme,
    lang: Language,
    snap: &crate::integrations::ObsRemoteSnapshot,
    obs_ui: &mut ObsUiState,
    thumbs: &HashMap<String, cpui::Bitmap>,
    actions: &mut PendingObsActions,
    full_width: bool,
) {
    let mut col = ui.column().gap(12);
    if full_width {
        col = col.w_fill();
    } else {
        col = col.w(290);
    }

    col.children(|ui| {
        // Scenes panel
        let visible_scenes: Vec<&crate::integrations::ObsScene> = snap
            .scenes
            .iter()
            .filter(|s| obs_ui.scenes_editing || !s.name.to_lowercase().contains("(hidden)"))
            .collect();

        ui.column()
            .w_fill()
            .p(12)
            .gap(8)
            .rounded(10)
            .bg(theme.surface)
            .border(1, theme.border)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text(tr(lang, "Scenes", "Сцены"))
                            .text_size(13)
                            .font_bold()
                            .text_color(theme.text);
                        ui.row().gap(4).children(|ui| {
                            if action_button(
                                ui,
                                theme,
                                if obs_ui.scenes_thumbnails {
                                    tr(lang, "List", "Список")
                                } else {
                                    tr(lang, "Thumbs", "Превью")
                                },
                                ActionButtonVariant::Ghost,
                                false,
                            )
                            .clicked()
                            {
                                obs_ui.scenes_thumbnails = !obs_ui.scenes_thumbnails;
                            }
                            if action_button(
                                ui,
                                theme,
                                if obs_ui.scenes_editing {
                                    tr(lang, "Done", "Готово")
                                } else {
                                    tr(lang, "Edit", "Изм.")
                                },
                                ActionButtonVariant::Ghost,
                                false,
                            )
                            .clicked()
                            {
                                obs_ui.scenes_editing = !obs_ui.scenes_editing;
                                if obs_ui.scenes_editing {
                                    obs_ui.scene_rename_bufs.clear();
                                    for s in &snap.scenes {
                                        obs_ui
                                            .scene_rename_bufs
                                            .insert(s.name.clone(), s.name.clone());
                                    }
                                }
                            }
                        });
                    });

                if obs_ui.scenes_thumbnails && !obs_ui.scenes_editing {
                    let page_size = 6usize;
                    let total_pages = visible_scenes.len().div_ceil(page_size).max(1);
                    if obs_ui.scenes_page >= total_pages {
                        obs_ui.scenes_page = total_pages - 1;
                    }
                    let slice = visible_scenes
                        .iter()
                        .skip(obs_ui.scenes_page * page_size)
                        .take(page_size);
                    ui.grid_cols(2).w_fill().gap(6).children(|ui| {
                        for sc in slice {
                            let is_prog = sc.name == snap.program_scene;
                            let is_prev = snap.studio_mode && sc.name == snap.preview_scene;
                            let border = if is_prog {
                                Color::hex(0xEF4444)
                            } else if is_prev {
                                Color::hex(0x22C55E)
                            } else {
                                theme.border
                            };
                            let (_, r) = ui
                                .column()
                                .w_fill()
                                .rounded(6)
                                .bg(theme.surface2)
                                .border(1, border)
                                .children_with_response(|ui| {
                                    ui.row()
                                        .w_fill()
                                        .aspect_ratio(16.0 / 9.0)
                                        .bg(Color::hex(0x101014))
                                        .center()
                                        .children(|ui| {
                                            if let Some(bmp) = thumbs.get(&sc.name) {
                                                ui.image(bmp).size(Sizing::FILL, Sizing::FILL);
                                            }
                                        });
                                    ui.row().px(6).py(4).children(|ui| {
                                        ui.text(&sc.name)
                                            .text_size(11)
                                            .text_color(theme.text)
                                            .truncate();
                                    });
                                });
                            if r.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if r.clicked() {
                                if snap.studio_mode {
                                    actions.set_preview_scene = Some(sc.name.clone());
                                } else {
                                    actions.set_program_scene = Some(sc.name.clone());
                                }
                            }
                        }
                    });
                    if total_pages > 1 {
                        ui.row()
                            .w_fill()
                            .justify_between()
                            .items_center()
                            .children(|ui| {
                                if action_button(
                                    ui,
                                    theme,
                                    tr(lang, "Prev", "Назад"),
                                    ActionButtonVariant::Ghost,
                                    obs_ui.scenes_page == 0,
                                )
                                .clicked()
                                    && obs_ui.scenes_page > 0
                                {
                                    obs_ui.scenes_page -= 1;
                                }
                                ui.text(format!("{}/{}", obs_ui.scenes_page + 1, total_pages))
                                    .text_size(11)
                                    .text_color(theme.text2);
                                if action_button(
                                    ui,
                                    theme,
                                    tr(lang, "Next", "Вперёд"),
                                    ActionButtonVariant::Ghost,
                                    obs_ui.scenes_page + 1 >= total_pages,
                                )
                                .clicked()
                                    && obs_ui.scenes_page + 1 < total_pages
                                {
                                    obs_ui.scenes_page += 1;
                                }
                            });
                    }
                } else {
                    ui.scroll()
                        .w_fill()
                        .max_h(230)
                        .scrollbar(Scrollbar::Auto)
                        .children(|ui| {
                            ui.column().w_fill().gap(4).children(|ui| {
                                for sc in &visible_scenes {
                                    if obs_ui.scenes_editing {
                                        let buf = obs_ui
                                            .scene_rename_bufs
                                            .entry(sc.name.clone())
                                            .or_insert_with(|| sc.name.clone());
                                        ui.row().w_fill().gap(4).items_center().children(|ui| {
                                            ui.row().fill().children(|ui| {
                                                form_input(
                                                    ui,
                                                    theme,
                                                    buf,
                                                    tr(lang, "Scene name", "Имя сцены"),
                                                );
                                            });
                                            if buf.trim() != sc.name
                                                && !buf.trim().is_empty()
                                                && action_button(
                                                    ui,
                                                    theme,
                                                    tr(lang, "Save", "Сохр."),
                                                    ActionButtonVariant::Accent,
                                                    false,
                                                )
                                                .clicked()
                                            {
                                                actions.rename_scene =
                                                    Some((sc.name.clone(), buf.trim().to_string()));
                                            }
                                        });
                                    } else {
                                        let is_prog = sc.name == snap.program_scene;
                                        let is_prev =
                                            snap.studio_mode && sc.name == snap.preview_scene;
                                        let (_, r) = ui
                                            .row()
                                            .w_fill()
                                            .px(10)
                                            .py(7)
                                            .gap(6)
                                            .rounded(6)
                                            .bg(if is_prog {
                                                Color::hex(0xEF4444).alpha(0.16)
                                            } else if is_prev {
                                                Color::hex(0x22C55E).alpha(0.16)
                                            } else {
                                                theme.surface2
                                            })
                                            .border(
                                                1,
                                                if is_prog {
                                                    Color::hex(0xEF4444).alpha(0.45)
                                                } else if is_prev {
                                                    Color::hex(0x22C55E).alpha(0.45)
                                                } else {
                                                    theme.border
                                                },
                                            )
                                            .items_center()
                                            .children_with_response(|ui| {
                                                ui.text(&sc.name)
                                                    .text_size(12)
                                                    .font_medium()
                                                    .text_color(theme.text)
                                                    .truncate();
                                            });
                                        if r.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if r.clicked() {
                                            if snap.studio_mode {
                                                actions.set_preview_scene = Some(sc.name.clone());
                                            } else {
                                                actions.set_program_scene = Some(sc.name.clone());
                                            }
                                        }
                                    }
                                }
                            });
                        });
                }
            });

        // Sources recursive visibility tree
        let target_scene_name = if snap.studio_mode && obs_ui.sources_target_preview {
            &snap.preview_scene
        } else {
            &snap.program_scene
        };
        let target_scene = snap.scenes.iter().find(|s| &s.name == target_scene_name);

        ui.column()
            .w_fill()
            .p(12)
            .gap(8)
            .rounded(10)
            .bg(theme.surface)
            .border(1, theme.border)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text(tr(lang, "Sources", "Источники"))
                            .text_size(13)
                            .font_bold()
                            .text_color(theme.text);
                        if action_button(
                            ui,
                            theme,
                            if obs_ui.sources_open {
                                tr(lang, "Hide", "Скрыть")
                            } else {
                                tr(lang, "Show", "Показать")
                            },
                            ActionButtonVariant::Ghost,
                            false,
                        )
                        .clicked()
                        {
                            obs_ui.sources_open = !obs_ui.sources_open;
                        }
                    });
                if obs_ui.sources_open {
                    if snap.studio_mode {
                        toggle_group(
                            ui,
                            theme,
                            &mut obs_ui.sources_target_preview,
                            &[
                                (false, tr(lang, "Program", "Эфир")),
                                (true, tr(lang, "Preview", "Предпросмотр")),
                            ],
                        );
                    }
                    if let Some(sc) = target_scene {
                        if sc.items.is_empty() {
                            ui.text(tr(lang, "No sources in scene", "В сцене нет источников"))
                                .text_size(11)
                                .text_color(theme.text2);
                        } else {
                            ui.scroll()
                                .w_fill()
                                .max_h(220)
                                .scrollbar(Scrollbar::Auto)
                                .children(|ui| {
                                    ui.column().w_fill().gap(3).children(|ui| {
                                        render_scene_items_tree(ui, theme, &sc.items, 0, actions);
                                    });
                                });
                        }
                    }
                }
            });

        // Quick Source Switcher (scenes containing "(switch)")
        let switch_scenes: Vec<&crate::integrations::ObsScene> = snap
            .scenes
            .iter()
            .filter(|s| s.name.to_lowercase().contains("(switch)"))
            .collect();
        if !switch_scenes.is_empty() {
            let active_sw = obs_ui
                .switch_scene_name
                .as_deref()
                .and_then(|n| switch_scenes.iter().find(|s| s.name == n).copied())
                .unwrap_or(switch_scenes[0]);
            ui.column()
                .w_fill()
                .p(12)
                .gap(8)
                .rounded(10)
                .bg(theme.surface)
                .border(1, theme.border)
                .children(|ui| {
                    ui.text(format!("Quick Switch · {}", active_sw.name))
                        .text_size(12)
                        .font_bold()
                        .text_color(theme.text);
                    ui.flow().w_fill().gap(6).children(|ui| {
                        for item in &active_sw.items {
                            if action_button(
                                ui,
                                theme,
                                &item.name,
                                if item.enabled {
                                    ActionButtonVariant::Accent
                                } else {
                                    ActionButtonVariant::Default
                                },
                                false,
                            )
                            .clicked()
                            {
                                // Exclusive source switch: enable clicked, disable siblings
                                for sib in &active_sw.items {
                                    let want = sib.id == item.id;
                                    if sib.enabled != want {
                                        actions.toggle_scene_items.push((
                                            sib.scene.clone(),
                                            sib.id,
                                            want,
                                        ));
                                    }
                                }
                            }
                        }
                    });
                });
        }
    });
}

fn render_scene_items_tree(
    ui: &mut Ui<'_>,
    theme: &crate::theme::ResolvedTheme,
    items: &[ObsSceneItem],
    depth: usize,
    actions: &mut PendingObsActions,
) {
    let indent = (depth as f32) * 12.0;
    for item in items {
        let (_, r) = ui
            .row()
            .w_fill()
            .pl(6.0 + indent)
            .pr(6)
            .py(4)
            .gap(6)
            .rounded(5)
            .hover(|s| s.bg(theme.fill_hover))
            .items_center()
            .children_with_response(|ui| {
                ui.text(if item.enabled { "●" } else { "○" })
                    .text_size(11)
                    .text_color(if item.enabled {
                        theme.success_text
                    } else {
                        theme.text2
                    });
                ui.text(&item.name)
                    .text_size(12)
                    .text_color(if item.enabled {
                        theme.text
                    } else {
                        theme.text2
                    })
                    .truncate();
            });
        if r.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        if r.clicked() {
            actions
                .toggle_scene_items
                .push((item.scene.clone(), item.id, !item.enabled));
        }
        if !item.children.is_empty() {
            render_scene_items_tree(ui, theme, &item.children, depth + 1, actions);
        }
    }
}

fn render_audio_mixer_section(
    ui: &mut Ui<'_>,
    theme: &crate::theme::ResolvedTheme,
    lang: Language,
    snap: &crate::integrations::ObsRemoteSnapshot,
    obs_ui: &mut ObsUiState,
    meters: &HashMap<String, Vec<f32>>,
    actions: &mut PendingObsActions,
) {
    ui.column()
        .w_fill()
        .p(14)
        .gap(12)
        .rounded(12)
        .bg(theme.surface)
        .border(1, theme.border)
        .children(|ui| {
            // Mixer header + Estimated Mix Meter + Restore Hidden + Panic/Undo Panic
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .gap(10)
                .children(|ui| {
                    ui.row().gap(14).items_center().children(|ui| {
                        ui.text(tr(lang, "Audio Mixer", "Аудиомикшер"))
                            .text_size(14)
                            .font_bold()
                            .text_color(theme.text);

                        // Estimated stereo mix peak across all unmuted inputs
                        let (mut mix_l, mut mix_r) = (0.0f32, 0.0f32);
                        for inp in &snap.inputs {
                            if inp.muted {
                                continue;
                            }
                            if let Some(chs) = meters.get(&inp.name) {
                                let l = chs.first().copied().unwrap_or(0.0);
                                let r = chs.get(1).copied().unwrap_or(l);
                                mix_l = mix_l.max(l);
                                mix_r = mix_r.max(r);
                            }
                        }
                        render_stereo_peak_meter(ui, theme, mix_l, mix_r, 180.0);
                    });

                    ui.row().gap(6).children(|ui| {
                        if !obs_ui.hidden_inputs.is_empty()
                            && action_button(
                                ui,
                                theme,
                                &match lang {
                                    Language::En => {
                                        format!("Restore {} hidden", obs_ui.hidden_inputs.len())
                                    }
                                    Language::Ru => {
                                        format!("Показать скрытые ({})", obs_ui.hidden_inputs.len())
                                    }
                                },
                                ActionButtonVariant::Default,
                                false,
                            )
                            .clicked()
                        {
                            obs_ui.hidden_inputs.clear();
                        }

                        if snap.panic_active {
                            if action_button(
                                ui,
                                theme,
                                tr(lang, "Undo panic", "Вернуть звук"),
                                ActionButtonVariant::Accent,
                                false,
                            )
                            .clicked()
                            {
                                actions.undo_panic = true;
                            }
                        } else if action_button(
                            ui,
                            theme,
                            tr(lang, "Panic (mute all)", "Паника (заглушить всё)"),
                            ActionButtonVariant::Danger,
                            snap.inputs.is_empty(),
                        )
                        .clicked()
                            && !snap.inputs.is_empty()
                        {
                            actions.panic_mute = true;
                        }
                    });
                });

            // Wrapping grid of 270px audio channel cards
            let visible_inputs: Vec<&ObsAudioInput> = snap
                .inputs
                .iter()
                .filter(|i| !obs_ui.hidden_inputs.contains(&i.name))
                .collect();

            if visible_inputs.is_empty() {
                ui.text(tr(
                    lang,
                    "No visible OBS audio inputs.",
                    "Нет видимых аудиовходов OBS.",
                ))
                .text_size(12)
                .text_color(theme.text2);
            } else {
                ui.flow().w_fill().gap(10).children(|ui| {
                    for inp in visible_inputs {
                        let chs = meters.get(&inp.name);
                        let peak_l = chs.and_then(|v| v.first().copied()).unwrap_or(0.0);
                        let peak_r = chs.and_then(|v| v.get(1).copied()).unwrap_or(peak_l);
                        let db_buf = obs_ui
                            .db_inputs
                            .entry(inp.name.clone())
                            .or_insert_with(|| format!("{:.1}", inp.volume_db));

                        ui.key(inp.name.as_str(), |ui| {
                            ui.column()
                                .w(270)
                                .p(10)
                                .gap(6)
                                .rounded(7)
                                .bg(theme.surface2)
                                .border(1, theme.border)
                                .children(|ui| {
                                    ui.row().w_fill().justify_between().items_center().children(
                                        |ui| {
                                            ui.text(&inp.name)
                                                .text_size(12)
                                                .font_bold()
                                                .text_color(theme.text)
                                                .truncate();
                                            ui.text(format!("{:.1} dB", inp.volume_db))
                                                .text_size(11)
                                                .mono()
                                                .text_color(if inp.muted {
                                                    theme.danger_text
                                                } else {
                                                    theme.text2
                                                });
                                        },
                                    );

                                    let mon_short = match inp.monitoring.as_str() {
                                        "OBS_MONITORING_TYPE_MONITOR_ONLY" => {
                                            tr(lang, "Monitor only", "Только мониторинг")
                                        }
                                        "OBS_MONITORING_TYPE_MONITOR_AND_OUTPUT" => {
                                            tr(lang, "Monitor & output", "Мониторинг и вывод")
                                        }
                                        _ => tr(lang, "Monitor off", "Мониторинг выкл."),
                                    };
                                    ui.text(format!(
                                        "{} · {}",
                                        if inp.active {
                                            tr(lang, "Active", "Активен")
                                        } else {
                                            tr(lang, "Inactive", "Неактивен")
                                        },
                                        mon_short
                                    ))
                                    .text_size(10)
                                    .text_color(theme.text2);

                                    // 250px live stereo peak meter
                                    render_stereo_peak_meter(
                                        ui,
                                        theme,
                                        if inp.muted { 0.0 } else { peak_l },
                                        if inp.muted { 0.0 } else { peak_r },
                                        248.0,
                                    );

                                    // dB Fader slider (-100..=26 dB, 0.5 dB step)
                                    let mut db_val = inp.volume_db.clamp(-100.0, 26.0);
                                    if slider_bar(ui, theme, &mut db_val, -100.0, 26.0, 248.0) {
                                        let snapped = (db_val * 2.0).round() / 2.0;
                                        *db_buf = format!("{snapped:.1}");
                                        actions.set_volume = Some((inp.name.clone(), snapped));
                                    }

                                    // Numeric dB input + Set
                                    ui.row().w_fill().gap(6).items_center().children(|ui| {
                                        ui.row().w(86).children(|ui| {
                                            form_input(ui, theme, db_buf, "0.0");
                                        });
                                        if action_button(
                                            ui,
                                            theme,
                                            tr(lang, "Set", "Задать"),
                                            ActionButtonVariant::Default,
                                            false,
                                        )
                                        .clicked()
                                            && let Ok(parsed) = db_buf.trim().parse::<f32>()
                                        {
                                            actions.set_volume = Some((
                                                inp.name.clone(),
                                                parsed.clamp(-100.0, 26.0),
                                            ));
                                        }
                                    });

                                    // Action row: Mute/Unmute, Monitor, 0 dB, Hide
                                    ui.flow().w_fill().gap(4).children(|ui| {
                                        if action_button(
                                            ui,
                                            theme,
                                            if inp.muted {
                                                tr(lang, "Unmute", "Вкл. звук")
                                            } else {
                                                tr(lang, "Mute", "Заглушить")
                                            },
                                            if inp.muted {
                                                ActionButtonVariant::Danger
                                            } else {
                                                ActionButtonVariant::Default
                                            },
                                            false,
                                        )
                                        .clicked()
                                        {
                                            actions.set_mute = Some((inp.name.clone(), !inp.muted));
                                        }
                                        if action_button(
                                            ui,
                                            theme,
                                            tr(lang, "Monitor", "Монитор"),
                                            ActionButtonVariant::Default,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            let next_mon = match inp.monitoring.as_str() {
                                                "OBS_MONITORING_TYPE_NONE" => {
                                                    "OBS_MONITORING_TYPE_MONITOR_ONLY"
                                                }
                                                "OBS_MONITORING_TYPE_MONITOR_ONLY" => {
                                                    "OBS_MONITORING_TYPE_MONITOR_AND_OUTPUT"
                                                }
                                                _ => "OBS_MONITORING_TYPE_NONE",
                                            };
                                            actions.set_monitoring =
                                                Some((inp.name.clone(), next_mon.to_string()));
                                        }
                                        if action_button(
                                            ui,
                                            theme,
                                            "0 dB",
                                            ActionButtonVariant::Ghost,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            *db_buf = "0.0".to_string();
                                            actions.set_volume = Some((inp.name.clone(), 0.0));
                                        }
                                        if action_button(
                                            ui,
                                            theme,
                                            tr(lang, "Hide", "Скрыть"),
                                            ActionButtonVariant::Ghost,
                                            false,
                                        )
                                        .clicked()
                                        {
                                            obs_ui.hidden_inputs.insert(inp.name.clone());
                                        }
                                    });
                                });
                        });
                    }
                });
            }
        });
}

fn render_stereo_peak_meter(
    ui: &mut Ui<'_>,
    theme: &crate::theme::ResolvedTheme,
    left: f32,
    right: f32,
    width: f32,
) {
    ui.column().w(width).gap(2).children(|ui| {
        for level in [left, right] {
            let clamped = level.clamp(0.0, 1.0);
            let fill_w = (width * clamped).round();
            let bar_color = if clamped > 0.85 {
                Color::hex(0xEF4444)
            } else if clamped > 0.65 {
                Color::hex(0xF59E0B)
            } else {
                Color::hex(0x22C55E)
            };
            ui.row()
                .w(width)
                .h(7)
                .rounded(3)
                .bg(theme.bg)
                .overflow_hidden()
                .children(|ui| {
                    if fill_w > 0.5 {
                        ui.row().w(fill_w).h(7).bg(bar_color);
                    }
                });
        }
    });
}

fn render_obs_profile_editor_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    obs_ui: &mut ObsUiState,
) {
    if !obs_ui.profile_editor.open {
        return;
    }
    let theme = runtime.resolved_theme;
    let lang = runtime.prefs.app_settings.language;
    let is_edit = obs_ui.profile_editor.editing_id.is_some();
    let title = if is_edit {
        tr(lang, "Edit OBS Connection", "Изменить подключение OBS")
    } else {
        tr(lang, "Add OBS Connection", "Добавить подключение OBS")
    };

    let mut paste_link = false;
    let mut paste_pw = false;
    let mut save = false;
    let mut cancel = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        460.0,
        title,
        &mut runtime.icon_cache,
        |ui, _| {
            let ed = &mut obs_ui.profile_editor;
            ui.column().w_fill().p(16).gap(10).children(|ui| {
                ui.text(tr(lang, "Profile name", "Название профиля"))
                    .text_size(12)
                    .text_color(theme.text2);
                form_input_autofocus(
                    ui,
                    &theme,
                    &mut ed.name,
                    "Streaming PC",
                    &mut ed.focus_name_next,
                );

                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text(tr(lang, "WebSocket URL", "URL WebSocket"))
                            .text_size(12)
                            .text_color(theme.text2);
                        if action_button(
                            ui,
                            &theme,
                            tr(lang, "Paste OBS link", "Вставить ссылку OBS"),
                            ActionButtonVariant::Ghost,
                            false,
                        )
                        .clicked()
                        {
                            paste_link = true;
                        }
                    });
                form_input(ui, &theme, &mut ed.url, "ws://127.0.0.1:4455");

                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.text(tr(
                            lang,
                            "Password (stored AES-256-GCM encrypted)",
                            "Пароль (хранится зашифрованным AES-256-GCM)",
                        ))
                        .text_size(12)
                        .text_color(theme.text2);
                        ui.row().gap(4).children(|ui| {
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Paste", "Вставить"),
                                ActionButtonVariant::Ghost,
                                false,
                            )
                            .clicked()
                            {
                                paste_pw = true;
                            }
                            if action_button(
                                ui,
                                &theme,
                                if ed.show_password {
                                    tr(lang, "Hide", "Скрыть")
                                } else {
                                    tr(lang, "Show", "Показать")
                                },
                                ActionButtonVariant::Ghost,
                                false,
                            )
                            .clicked()
                            {
                                ed.show_password = !ed.show_password;
                            }
                            if !ed.password.is_empty()
                                && action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Clear", "Очистить"),
                                    ActionButtonVariant::Danger,
                                    false,
                                )
                                .clicked()
                            {
                                ed.password.clear();
                                ed.clear_password = true;
                            }
                        });
                    });
                if ed.show_password {
                    form_input(
                        ui,
                        &theme,
                        &mut ed.password,
                        tr(lang, "Optional OBS password", "Пароль OBS (необязательно)"),
                    );
                } else {
                    let masked = if ed.password.is_empty() {
                        tr(
                            lang,
                            "No password set (click Show or Paste)",
                            "Пароль не задан (нажмите «Показать» или «Вставить»)",
                        )
                        .to_string()
                    } else {
                        "*".repeat(ed.password.len().clamp(8, 24))
                    };
                    ui.row()
                        .w_fill()
                        .px(10)
                        .py(7)
                        .rounded(6)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .children(|ui| {
                            ui.text(masked).text_size(12).text_color(theme.text2);
                        });
                }

                if let Some(err) = &ed.error {
                    ui.text(err).text_size(12).text_color(theme.danger_text);
                }

                ui.row().w_fill().pt(6).gap(8).justify_end().children(|ui| {
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Cancel", "Отмена"),
                        ActionButtonVariant::Ghost,
                        false,
                    )
                    .clicked()
                    {
                        cancel = true;
                    }
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Save", "Сохранить"),
                        ActionButtonVariant::Accent,
                        false,
                    )
                    .clicked()
                    {
                        save = true;
                    }
                });
            });
        },
    );

    if paste_link {
        if let Some(clip) = ui.clipboard_text() {
            match parse_obsws_url(&clip) {
                Ok((url, pw)) => {
                    obs_ui.profile_editor.url = url;
                    if let Some(p) = pw {
                        obs_ui.profile_editor.password = p;
                        obs_ui.profile_editor.clear_password = false;
                    }
                    obs_ui.profile_editor.error = None;
                }
                Err(err) => obs_ui.profile_editor.error = Some(err),
            }
        } else {
            obs_ui.profile_editor.error = Some("Clipboard is empty".to_string());
        }
    }
    if paste_pw && let Some(clip) = ui.clipboard_text() {
        obs_ui.profile_editor.password = clip.trim().to_string();
        obs_ui.profile_editor.clear_password = false;
    }

    if save {
        let name = obs_ui.profile_editor.name.trim().to_string();
        let url = obs_ui.profile_editor.url.trim().to_string();
        if name.is_empty() {
            obs_ui.profile_editor.error = Some("Profile name is required".to_string());
        } else if !url.starts_with("ws://") && !url.starts_with("wss://") {
            obs_ui.profile_editor.error =
                Some("WebSocket URL must start with ws:// or wss://".to_string());
        } else {
            let editing_active = obs_ui.profile_editor.editing_id.is_some()
                && obs_ui.profile_editor.editing_id == runtime.obs_connected_profile_id;
            if editing_active {
                obs_ui.confirm_action = Some(ObsConfirmAction::SaveActiveProfile);
            } else {
                commit_obs_profile_editor(runtime, obs_ui);
            }
        }
    } else if cancel || dismissed {
        obs_ui.profile_editor.open = false;
    }
}

fn commit_obs_profile_editor(runtime: &mut AppRuntime, obs_ui: &mut ObsUiState) {
    let ed = &mut obs_ui.profile_editor;
    let id = ed
        .editing_id
        .clone()
        .unwrap_or_else(|| format!("obs-{}", Uuid::new_v4()));
    let has_password = !ed.password.is_empty();
    let profile = ObsConnectionProfile {
        id: id.clone(),
        name: ed.name.trim().to_string(),
        url: ed.url.trim().to_string(),
        has_password,
    };
    runtime.save_obs_profile_password(&id, &ed.password);
    if let Some(existing) = runtime.obs_profiles.iter_mut().find(|p| p.id == id) {
        *existing = profile;
    } else {
        runtime.obs_profiles.push(profile);
    }
    runtime.save_obs_profiles();
    obs_ui.selected_profile_id = Some(id);
    ed.open = false;
}

fn render_obs_confirm_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    obs_ui: &mut ObsUiState,
    actions: &mut PendingObsActions,
) {
    let Some(confirm) = obs_ui.confirm_action.clone() else {
        return;
    };
    let theme = runtime.resolved_theme;
    let lang = runtime.prefs.app_settings.language;
    let (title, body, confirm_label, danger) = match &confirm {
        ObsConfirmAction::Stream(true) => (
            tr(lang, "Start Stream", "Запустить стрим"),
            tr(
                lang,
                "Start streaming live in OBS Studio now?",
                "Запустить прямую трансляцию в OBS Studio сейчас?",
            )
            .to_string(),
            tr(lang, "Go live", "Начать стрим"),
            false,
        ),
        ObsConfirmAction::Stream(false) => (
            tr(lang, "Stop Stream", "Остановить стрим"),
            tr(
                lang,
                "Are you sure you want to stop the live stream in OBS Studio?",
                "Вы уверены, что хотите остановить трансляцию в OBS Studio?",
            )
            .to_string(),
            tr(lang, "Stop stream", "Остановить стрим"),
            true,
        ),
        ObsConfirmAction::Record(true) => (
            tr(lang, "Start Recording", "Начать запись"),
            tr(
                lang,
                "Start recording in OBS Studio now?",
                "Начать запись в OBS Studio сейчас?",
            )
            .to_string(),
            tr(lang, "Start recording", "Начать запись"),
            false,
        ),
        ObsConfirmAction::Record(false) => (
            tr(lang, "Stop Recording", "Остановить запись"),
            tr(
                lang,
                "Stop the active OBS Studio recording?",
                "Остановить текущую запись в OBS Studio?",
            )
            .to_string(),
            tr(lang, "Stop recording", "Остановить запись"),
            true,
        ),
        ObsConfirmAction::SwitchProfile(p) => (
            tr(lang, "Switch OBS Profile", "Сменить профиль OBS"),
            match lang {
                Language::En => format!("Switch OBS profile to \"{p}\"?"),
                Language::Ru => format!("Переключить профиль OBS на «{p}»?"),
            },
            tr(lang, "Switch profile", "Переключить"),
            false,
        ),
        ObsConfirmAction::SwitchCollection(c) => (
            tr(lang, "Switch Scene Collection", "Сменить коллекцию сцен"),
            match lang {
                Language::En => format!("Switch OBS scene collection to \"{c}\"?"),
                Language::Ru => format!("Переключить коллекцию сцен OBS на «{c}»?"),
            },
            tr(lang, "Switch collection", "Переключить"),
            false,
        ),
        ObsConfirmAction::RemoveProfile(_) => (
            tr(
                lang,
                "Remove Connection Profile",
                "Удалить профиль подключения",
            ),
            tr(
                lang,
                "Remove this OBS connection profile and its stored encrypted password?",
                "Удалить этот профиль подключения OBS и сохранённый зашифрованный пароль?",
            )
            .to_string(),
            tr(lang, "Remove", "Удалить"),
            true,
        ),
        ObsConfirmAction::SaveActiveProfile => (
            tr(
                lang,
                "Update Active Connection",
                "Обновить активное подключение",
            ),
            tr(
                lang,
                "Saving changes to the active OBS connection will reconnect. Continue?",
                "Сохранение изменений активного подключения переподключит OBS. Продолжить?",
            )
            .to_string(),
            tr(lang, "Save & reconnect", "Сохранить и переподключить"),
            false,
        ),
    };

    let mut accepted = ui.take_key(Key::Enter);
    let mut cancelled = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        420.0,
        title,
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(16).gap(12).children(|ui| {
                ui.text(&body).text_size(13).text_color(theme.text);
                ui.row().w_fill().pt(4).gap(8).justify_end().children(|ui| {
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Cancel", "Отмена"),
                        ActionButtonVariant::Ghost,
                        false,
                    )
                    .clicked()
                    {
                        cancelled = true;
                    }
                    if action_button(
                        ui,
                        &theme,
                        confirm_label,
                        if danger {
                            ActionButtonVariant::Danger
                        } else {
                            ActionButtonVariant::Accent
                        },
                        false,
                    )
                    .clicked()
                    {
                        accepted = true;
                    }
                });
            });
        },
    );

    if accepted {
        obs_ui.confirm_action = None;
        match confirm {
            ObsConfirmAction::Stream(active) => actions.set_stream = Some(active),
            ObsConfirmAction::Record(active) => actions.set_record = Some(active),
            ObsConfirmAction::SwitchProfile(p) => actions.switch_profile = Some(p),
            ObsConfirmAction::SwitchCollection(c) => actions.switch_collection = Some(c),
            ObsConfirmAction::RemoveProfile(id) => actions.remove_profile = Some(id),
            ObsConfirmAction::SaveActiveProfile => {
                commit_obs_profile_editor(runtime, obs_ui);
                if let Some(id) = obs_ui.selected_profile_id.clone()
                    && let Some(prof) = runtime.obs_profiles.iter().find(|p| p.id == id).cloned()
                {
                    actions.connect_profile = Some(prof);
                }
            }
        }
    } else if cancelled || dismissed {
        obs_ui.confirm_action = None;
    }
}

#[derive(Default)]
struct PendingObsActions {
    connect_profile: Option<ObsConnectionProfile>,
    disconnect: bool,
    remove_profile: Option<String>,
    set_stream: Option<bool>,
    set_record: Option<bool>,
    record_pause: Option<bool>,
    virtual_cam: Option<bool>,
    replay_buffer: Option<bool>,
    save_replay: bool,
    studio_mode: Option<bool>,
    switch_profile: Option<String>,
    switch_collection: Option<String>,
    set_program_scene: Option<String>,
    set_preview_scene: Option<String>,
    rename_scene: Option<(String, String)>,
    trigger_transition: Option<(String, Option<u64>)>,
    toggle_scene_items: Vec<(String, i64, bool)>,
    set_mute: Option<(String, bool)>,
    set_volume: Option<(String, f32)>,
    set_monitoring: Option<(String, String)>,
    panic_mute: bool,
    undo_panic: bool,
}

fn apply_pending_obs_actions(
    runtime: &mut AppRuntime,
    obs_ui: &mut ObsUiState,
    actions: PendingObsActions,
) {
    if let Some(prof) = actions.connect_profile {
        let pw = runtime.load_obs_profile_password(&prof.id);
        runtime.connect_obs_profile(prof.id, prof.url, pw);
    }
    if actions.disconnect {
        runtime.disconnect_obs();
    }
    if let Some(id) = actions.remove_profile {
        runtime.delete_obs_profile(&id);
        if obs_ui.selected_profile_id.as_deref() == Some(id.as_str()) {
            obs_ui.selected_profile_id = runtime.obs_profiles.first().map(|p| p.id.clone());
        }
    }
    if let Some(active) = actions.set_stream {
        runtime.spawn_obs_task("stream", move |c| {
            Box::pin(async move { c.set_stream(active).await })
        });
    }
    if let Some(active) = actions.set_record {
        runtime.spawn_obs_task("record", move |c| {
            Box::pin(async move { c.set_record(if active { "start" } else { "stop" }).await })
        });
    }
    if let Some(paused) = actions.record_pause {
        runtime.spawn_obs_task("record pause", move |c| {
            Box::pin(async move { c.set_record(if paused { "pause" } else { "resume" }).await })
        });
    }
    if let Some(active) = actions.virtual_cam {
        runtime.spawn_obs_task("virtual camera", move |c| {
            Box::pin(async move { c.set_virtual_camera(active).await })
        });
    }
    if let Some(active) = actions.replay_buffer {
        runtime.spawn_obs_task("replay buffer", move |c| {
            Box::pin(async move { c.set_replay_buffer(active).await })
        });
    }
    if actions.save_replay {
        runtime.spawn_obs_task("save replay", move |c| {
            Box::pin(async move { c.save_replay_buffer().await })
        });
    }
    if let Some(enabled) = actions.studio_mode {
        runtime.spawn_obs_task("studio mode", move |c| {
            Box::pin(async move { c.set_studio_mode(enabled).await })
        });
    }
    if let Some(p) = actions.switch_profile {
        runtime.spawn_obs_task("switch profile", move |c| {
            Box::pin(async move { c.set_profile(&p).await })
        });
    }
    if let Some(col) = actions.switch_collection {
        runtime.spawn_obs_task("switch collection", move |c| {
            Box::pin(async move { c.set_scene_collection(&col).await })
        });
    }
    if let Some(scene) = actions.set_program_scene {
        runtime.spawn_obs_task("program scene", move |c| {
            Box::pin(async move { c.set_program_scene(&scene).await })
        });
    }
    if let Some(scene) = actions.set_preview_scene {
        runtime.spawn_obs_task("preview scene", move |c| {
            Box::pin(async move { c.set_preview_scene(&scene).await })
        });
    }
    if let Some((old, new_name)) = actions.rename_scene {
        runtime.spawn_obs_task("rename scene", move |c| {
            Box::pin(async move {
                c.request(
                    "SetSceneName",
                    Some(serde_json::json!({ "sceneName": old, "newSceneName": new_name })),
                )
                .await
                .map(|_| ())
            })
        });
    }
    if let Some((name, ms)) = actions.trigger_transition {
        runtime.spawn_obs_task("transition", move |c| {
            Box::pin(async move { c.trigger_transition(Some(&name), ms).await })
        });
    }
    for (scene, item_id, enabled) in actions.toggle_scene_items {
        runtime.spawn_obs_task("scene item", move |c| {
            Box::pin(async move { c.set_scene_item_enabled(&scene, item_id, enabled).await })
        });
    }
    if let Some((name, muted)) = actions.set_mute {
        runtime.spawn_obs_task("mute", move |c| {
            Box::pin(async move { c.set_input_mute(&name, muted).await })
        });
    }
    if let Some((name, db)) = actions.set_volume {
        runtime.spawn_obs_task("volume", move |c| {
            Box::pin(async move { c.set_input_volume_db(&name, db).await })
        });
    }
    if let Some((name, mode)) = actions.set_monitoring {
        runtime.spawn_obs_task("monitoring", move |c| {
            Box::pin(async move { c.set_input_monitoring(&name, &mode).await })
        });
    }
    if actions.panic_mute {
        runtime.spawn_obs_task("panic mute", move |c| {
            Box::pin(async move { c.panic_mute().await })
        });
    }
    if actions.undo_panic {
        runtime.spawn_obs_task("undo panic", move |c| {
            Box::pin(async move { c.undo_panic_mute().await })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsws_url_parser_extracts_ws_url_and_password() {
        let (url, pw) = parse_obsws_url("obsws://192.168.1.10:4455/my%20secret").unwrap();
        assert_eq!(url, "ws://192.168.1.10:4455");
        assert_eq!(pw.as_deref(), Some("my secret"));

        let (url2, pw2) = parse_obsws_url("ws://localhost:4455").unwrap();
        assert_eq!(url2, "ws://localhost:4455");
        assert_eq!(pw2, None);

        assert!(parse_obsws_url("https://example.com").is_err());
    }

    #[test]
    fn obs_duration_formats_hh_mm_ss() {
        assert_eq!(format_obs_duration(0), "00:00:00");
        assert_eq!(format_obs_duration(3_661_000), "01:01:01");
    }
}
