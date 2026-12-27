pub mod appearance_modals;
pub mod chat_sections;
pub mod general_import;
pub mod other_sections;

use std::collections::{HashMap, HashSet};

use cpui::{Color, CursorIcon, Key, KeyCode, Scrollbar, Shortcut, Ui};

use crate::assets::UiIcon;
use crate::assets::fonts::RegisteredFonts;
use crate::i18n::{tr, unsaved_leave_prompt, unsaved_sections_status};
use crate::integrations::DonationProvider;
use crate::model::{ActionCategory, ActionKind, Language, Platform, ThemeSelection};
use crate::runtime::AppRuntime;
use crate::store::{
    AllPreferences, ChatterinoImportCategory, ChatterinoImportMode, DetectedChatterinoSource,
    ParsedChatterinoProfile,
};
use crate::theme::ResolvedTheme;
use crate::theme::color::{normalize_palette_background, normalize_palette_color};
use crate::ui::state::{ActiveMainView, ModalKind};
use crate::ui::widgets::{
    ActionButtonVariant, action_button, form_input, hairline_h, icon_button,
    modal_backdrop_and_card, ui_icon,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsCategory {
    General,
    Import,
    Chat,
    Emotes,
    Privacy,
    Translation,
    Moderation,
    Commands,
    Twir,
    Plugins,
    Integrations,
    Donations,
    Overlay,
    Shortcuts,
    TwitchSession,
}

impl SettingsCategory {
    pub const ALL: [SettingsCategory; 15] = [
        SettingsCategory::General,
        SettingsCategory::Import,
        SettingsCategory::Chat,
        SettingsCategory::Emotes,
        SettingsCategory::Privacy,
        SettingsCategory::Translation,
        SettingsCategory::Moderation,
        SettingsCategory::Commands,
        SettingsCategory::Twir,
        SettingsCategory::Plugins,
        SettingsCategory::Integrations,
        SettingsCategory::Donations,
        SettingsCategory::Overlay,
        SettingsCategory::Shortcuts,
        SettingsCategory::TwitchSession,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            SettingsCategory::General => "General",
            SettingsCategory::Import => "Import",
            SettingsCategory::Chat => "Chat",
            SettingsCategory::Emotes => "Emotes",
            SettingsCategory::Privacy => "Privacy",
            SettingsCategory::Translation => "Translation",
            SettingsCategory::Moderation => "Moderation",
            SettingsCategory::Commands => "Commands",
            SettingsCategory::Twir => "Twir",
            SettingsCategory::Plugins => "Plugins",
            SettingsCategory::Integrations => "Integrations",
            SettingsCategory::Donations => "Donations",
            SettingsCategory::Overlay => "OBS Overlay",
            SettingsCategory::Shortcuts => "Shortcuts",
            SettingsCategory::TwitchSession => "Twitch Session",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            SettingsCategory::General => "Theme, fonts, language & updates",
            SettingsCategory::Import => "Chatterino & forks migration",
            SettingsCategory::Chat => "Rules, logs, R9K, uploader & alerts",
            SettingsCategory::Emotes => "Providers, badges, paints & favorites",
            SettingsCategory::Privacy => "Streamer mode & privacy guards",
            SettingsCategory::Translation => "Providers, Morse & channel overrides",
            SettingsCategory::Moderation => "Inline buttons, rail & presets",
            SettingsCategory::Commands => "Slash commands, bots & players",
            SettingsCategory::Twir => "Bot autocomplete & Now Playing",
            SettingsCategory::Plugins => "Subprocess plugins & manifests",
            SettingsCategory::Integrations => "External service connections",
            SettingsCategory::Donations => "DonationAlerts, DonatePay, DonateX, Streamlabs",
            SettingsCategory::Overlay => "Local OBS browser source chat",
            SettingsCategory::Shortcuts => "Legacy & custom action hotkeys",
            SettingsCategory::TwitchSession => "Channel Points & web OAuth token",
        }
    }

    pub const fn label_for(self, lang: Language) -> &'static str {
        match lang {
            Language::En => self.label(),
            Language::Ru => match self {
                SettingsCategory::General => "Общие",
                SettingsCategory::Import => "Импорт",
                SettingsCategory::Chat => "Чат",
                SettingsCategory::Emotes => "Эмоуты",
                SettingsCategory::Privacy => "Приватность",
                SettingsCategory::Translation => "Перевод",
                SettingsCategory::Moderation => "Модерация",
                SettingsCategory::Commands => "Команды",
                SettingsCategory::Twir => "Twir",
                SettingsCategory::Plugins => "Плагины",
                SettingsCategory::Integrations => "Интеграции",
                SettingsCategory::Donations => "Донаты",
                SettingsCategory::Overlay => "Оверлей OBS",
                SettingsCategory::Shortcuts => "Сочетания клавиш",
                SettingsCategory::TwitchSession => "Сессия Twitch",
            },
        }
    }

    pub const fn description_for(self, lang: Language) -> &'static str {
        match lang {
            Language::En => self.description(),
            Language::Ru => match self {
                SettingsCategory::General => "Внешний вид и обновления",
                SettingsCategory::Import => "Chatterino, Leafyrino и форки",
                SettingsCategory::Chat => "Уведомления, правила и история",
                SettingsCategory::Emotes => "Провайдеры и косметика",
                SettingsCategory::Privacy => "Режим стримера и скрытие данных",
                SettingsCategory::Translation => "Языки и провайдеры",
                SettingsCategory::Moderation => "Тайм-ауты и причины",
                SettingsCategory::Commands => "Свои команды и действия",
                SettingsCategory::Twir => "Подсказки команд и текущий трек",
                SettingsCategory::Plugins => "Локальные и удалённые расширения",
                SettingsCategory::Integrations => "Сторонние сервисы и подключения",
                SettingsCategory::Donations => "Оповещения о донатах в чате",
                SettingsCategory::Overlay => "Внешний вид источника браузера",
                SettingsCategory::Shortcuts => "Горячие клавиши",
                SettingsCategory::TwitchSession => "Дополнительная веб-сессия",
            },
        }
    }

    pub const fn section_count(self) -> usize {
        match self {
            SettingsCategory::General => 3,
            SettingsCategory::Chat => 11,
            SettingsCategory::Commands => 3,
            _ => 1,
        }
    }

    /// Bilingual EN/RU search keywords for live filtering.
    pub const fn search_keywords(self) -> &'static str {
        match self {
            SettingsCategory::General => {
                "general appearance theme dark light custom palette color font size inter manrope language english russian updates version tray close minimize background общие внешний вид тема палитра шрифт язык обновления трей свернуть закрыть"
            }
            SettingsCategory::Import => {
                "import migration chatterino chatterino7 dankerino leafyrino moltorino homies settings json импорт миграция чаттерино"
            }
            SettingsCategory::Chat => {
                "chat r9k similarity timestamps format usernames replies join part pause hover links notifications sound muted highlights ignores filters regex logging history file image uploader sharex sxcu twir self ping чат повторы время имена ответы пауза уведомления звук хайлайты игнор фильтры логи история загрузка картинок пинг"
            }
            SettingsCategory::Emotes => {
                "emotes twitch seventv 7tv bttv ffz precedence scale size resolution quality 1x 2x 4x zero width modifiers personal badges paints emoji ffzap dankchat chatsen homies twir presence favorites смайлы эмоуты бейджи краски избранное размер качество масштаб"
            }
            SettingsCategory::Privacy => {
                "privacy streamer mode auto hide avatars thumbnails mod actions restricted mute mentions whispers blocked terms viewer count live приватность режим стримера скрыть"
            }
            SettingsCategory::Translation => {
                "translation translate google microsoft deepl libretranslate azure api key language morse incoming outgoing overrides перевод переводчик языки морзе"
            }
            SettingsCategory::Moderation => {
                "moderation rail buttons ban timeout warn delete unban presets reasons user card модерация бан мут таймаут причины"
            }
            SettingsCategory::Commands => {
                "commands custom slash template jeetbot fossabot nightbot streamlabs streamelements potat supibot player mpv streamlink команды боты плеер стримлинк стримлабс стримэлементс"
            }
            SettingsCategory::Twir => "twir integration bot now playing music song твир музыка бот",
            SettingsCategory::Plugins => {
                "plugins manifest install enable disable retry subprocess плагины расширение"
            }
            SettingsCategory::Integrations => {
                "integrations third party services интеграции сервисы"
            }
            SettingsCategory::Donations => {
                "donations donationalerts donatepay donatex memealerts streamlabs api key socket token share viewers донаты пожертвования стримлабс"
            }
            SettingsCategory::Overlay => {
                "obs overlay browser source url port background text color font size max messages animation position slide fade оверлей браузер обс"
            }
            SettingsCategory::Shortcuts => {
                "shortcuts hotkeys keybinds legacy navigation tab switcher action bindings chord record горячие клавиши хоткеи бинды"
            }
            SettingsCategory::TwitchSession => {
                "twitch session channel points android tv device code web oauth token твич сессия баллы канала токен"
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RulesSubTab {
    #[default]
    Highlights,
    Ignores,
    Filters,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontPickerTarget {
    #[default]
    AppFont,
    ChatFont,
    ChatAppearanceChatFont,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FontFilter {
    #[default]
    All,
    Bundled,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyHotkeyField {
    NewTab,
    NextTab,
    PrevTab,
    TabSelector,
}

#[derive(Debug, Clone)]
pub struct NewActionBindingForm {
    pub open: bool,
    pub name: String,
    pub enabled: bool,
    pub category: ActionCategory,
    pub action: ActionKind,
    pub keys_text: String,
    pub arguments_text: String,
    pub recording: bool,
}

impl Default for NewActionBindingForm {
    fn default() -> Self {
        Self {
            open: false,
            name: String::new(),
            enabled: true,
            category: ActionCategory::Window,
            action: ActionKind::NewTab,
            keys_text: String::new(),
            arguments_text: String::new(),
            recording: false,
        }
    }
}

#[derive(Debug)]
pub struct ChatterinoImportUiState {
    pub paste_mode: bool,
    pub detected_sources: Vec<DetectedChatterinoSource>,
    pub scanned_once: bool,
    pub path_input: String,
    pub json_input: String,
    pub mode: ChatterinoImportMode,
    pub parsed: Option<ParsedChatterinoProfile>,
    pub selected: HashSet<ChatterinoImportCategory>,
    pub error: Option<String>,
    pub status_message: Option<String>,
}

impl Default for ChatterinoImportUiState {
    fn default() -> Self {
        Self {
            paste_mode: false,
            detected_sources: Vec::new(),
            scanned_once: false,
            path_input: String::new(),
            json_input: String::new(),
            mode: ChatterinoImportMode::Merge,
            parsed: None,
            selected: HashSet::new(),
            error: None,
            status_message: None,
        }
    }
}

pub struct SettingsUiState {
    pub active_category: SettingsCategory,
    pub search_query: String,
    /// Draft copy of `AllPreferences` edited in SettingsPanel before Save/Discard.
    pub draft: Option<AllPreferences>,
    /// Target main view requested while Settings has unsaved draft edits (triggers leave dialog).
    pub pending_leave_view: Option<ActiveMainView>,

    // Chat category sub-state
    pub rules_tab: RulesSubTab,
    pub expanded_rule_id: Option<String>,
    pub show_uploader_headers: bool,
    pub new_log_platform: Platform,
    pub new_log_channel: String,
    pub excluded_users_buf: String,
    pub muted_channels_buf: String,
    pub sim_threshold_buf: String,
    pub sim_max_msgs_buf: String,
    pub sim_delay_buf: String,
    pub pause_seconds_buf: String,
    pub log_max_msgs_buf: String,
    pub log_max_age_buf: String,
    pub log_max_mib_buf: String,
    pub sync_buffers_needed: bool,

    // Translation sub-state
    pub new_tr_platform: Platform,
    pub new_tr_channel: String,
    pub show_lang_suggestions: bool,
    pub lang_search: String,

    // Moderation sub-state
    pub mod_reasons_buf: String,
    pub expanded_mod_btn_id: Option<String>,

    // Commands & Players sub-state
    pub expanded_cmd_id: Option<String>,
    pub custom_player_args_buf: String,
    pub streamlink_args_buf: String,

    // Plugins & Donations sub-state
    pub plugin_source_input: String,
    pub plugin_last_clear_nonce: u64,
    pub donation_key_inputs: HashMap<DonationProvider, String>,

    // Overlay sub-state
    pub overlay_port_buf: String,

    // Shortcuts sub-state
    pub recording_legacy_hotkey: Option<LegacyHotkeyField>,
    pub new_binding_form: NewActionBindingForm,

    // Chatterino Importer sub-state
    pub chatterino: ChatterinoImportUiState,

    // FontPickerModal sub-state
    pub font_picker_target: FontPickerTarget,
    pub font_picker_search: String,
    pub font_picker_filter: FontFilter,
    pub font_picker_highlighted: Option<String>,
    pub font_picker_selected_index: usize,
    pub font_picker_focus_search: bool,
    pub font_picker_return_to_appearance: bool,
}

impl Default for SettingsUiState {
    fn default() -> Self {
        Self {
            active_category: SettingsCategory::General,
            search_query: String::new(),
            draft: None,
            pending_leave_view: None,
            rules_tab: RulesSubTab::Highlights,
            expanded_rule_id: None,
            show_uploader_headers: false,
            new_log_platform: Platform::Twitch,
            new_log_channel: String::new(),
            excluded_users_buf: String::new(),
            muted_channels_buf: String::new(),
            sim_threshold_buf: "90".to_string(),
            sim_max_msgs_buf: "3".to_string(),
            sim_delay_buf: "5".to_string(),
            pause_seconds_buf: "5".to_string(),
            log_max_msgs_buf: "100000".to_string(),
            log_max_age_buf: "0".to_string(),
            log_max_mib_buf: "32".to_string(),
            sync_buffers_needed: true,
            new_tr_platform: Platform::Twitch,
            new_tr_channel: String::new(),
            show_lang_suggestions: false,
            lang_search: String::new(),
            mod_reasons_buf: String::new(),
            expanded_mod_btn_id: None,
            expanded_cmd_id: None,
            custom_player_args_buf: String::new(),
            streamlink_args_buf: "best".to_string(),
            plugin_source_input: String::new(),
            plugin_last_clear_nonce: 0,
            donation_key_inputs: HashMap::new(),
            overlay_port_buf: "45823".to_string(),
            recording_legacy_hotkey: None,
            new_binding_form: NewActionBindingForm::default(),
            chatterino: ChatterinoImportUiState::default(),
            font_picker_target: FontPickerTarget::AppFont,
            font_picker_search: String::new(),
            font_picker_filter: FontFilter::All,
            font_picker_highlighted: None,
            font_picker_selected_index: 0,
            font_picker_focus_search: false,
            font_picker_return_to_appearance: false,
        }
    }
}

impl SettingsUiState {
    pub fn ensure_draft(&mut self, live: &AllPreferences) -> &mut AllPreferences {
        if self.draft.is_none() {
            self.draft = Some(live.clone());
            self.sync_buffers_needed = true;
        }
        if self.sync_buffers_needed {
            self.sync_buffers_needed = false;
            if let Some(d) = self.draft.as_ref() {
                self.excluded_users_buf = d.notifications.excluded_users.join("\n");
                self.muted_channels_buf = d.notifications.muted_channels.join("\n");
                self.sim_threshold_buf = format!(
                    "{}",
                    (d.message_similarity.threshold * 100.0).round() as i64
                );
                self.sim_max_msgs_buf = d.message_similarity.max_messages.to_string();
                self.sim_delay_buf = d.message_similarity.delay_seconds.to_string();
                self.pause_seconds_buf = if d.chat_pause.hover_seconds > 0 {
                    d.chat_pause.hover_seconds.to_string()
                } else {
                    "5".to_string()
                };
                self.log_max_msgs_buf = d.chat_logging.max_messages.to_string();
                self.log_max_age_buf = d.chat_logging.max_age_days.to_string();
                self.log_max_mib_buf = (d.chat_logging.max_file_bytes / (1024 * 1024))
                    .max(1)
                    .to_string();
                self.mod_reasons_buf = d.moderation_settings.reasons.join("\n");
                self.custom_player_args_buf = d.player_settings.custom.arguments.join("\n");
                self.streamlink_args_buf = d.player_settings.streamlink.arguments.join("\n");
                self.overlay_port_buf = d.app_settings.overlay.port.to_string();
            }
        }
        self.draft.as_mut().expect("draft initialized")
    }

    pub fn discard_draft(&mut self, live: &AllPreferences) {
        self.draft = Some(live.clone());
        self.sync_buffers_needed = true;
        self.recording_legacy_hotkey = None;
        self.new_binding_form.recording = false;
    }

    pub fn dirty_categories(&self, live: &AllPreferences) -> Vec<SettingsCategory> {
        let Some(d) = self.draft.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let general_dirty = d.app_settings.language != live.app_settings.language
            || d.app_settings.show_obs_remote_button != live.app_settings.show_obs_remote_button
            || d.app_settings.tab_style != live.app_settings.tab_style
            || d.app_settings.extend_wrapped_tabs != live.app_settings.extend_wrapped_tabs
            || d.app_settings.theme != live.app_settings.theme
            || d.app_settings.theme_mode != live.app_settings.theme_mode
            || d.app_settings.custom_palette != live.app_settings.custom_palette
            || d.app_settings.font_family != live.app_settings.font_family
            || d.app_settings.app_font_size != live.app_settings.app_font_size
            || d.app_settings.chat_font_family != live.app_settings.chat_font_family
            || d.app_settings.auto_check_updates != live.app_settings.auto_check_updates
            || d.app_settings.close_to_tray != live.app_settings.close_to_tray
            || d.app_settings.start_minimized != live.app_settings.start_minimized;
        if general_dirty {
            out.push(SettingsCategory::General);
        }

        let chat_dirty = d.message_similarity != live.message_similarity
            || d.app_settings.show_timestamp != live.app_settings.show_timestamp
            || d.app_settings.timestamp_format != live.app_settings.timestamp_format
            || d.app_settings.username_display_mode != live.app_settings.username_display_mode
            || d.app_settings.reply_on_double_click != live.app_settings.reply_on_double_click
            || d.app_settings.show_twitch_join_part != live.app_settings.show_twitch_join_part
            || d.chat_pause != live.chat_pause
            || d.notifications != live.notifications
            || d.chat_rules != live.chat_rules
            || d.chat_logging != live.chat_logging
            || d.image_uploader != live.image_uploader
            || d.app_settings.self_ping != live.app_settings.self_ping;
        if chat_dirty {
            out.push(SettingsCategory::Chat);
        }

        if d.emote_preferences != live.emote_preferences
            || d.app_settings.emote_scale != live.app_settings.emote_scale
        {
            out.push(SettingsCategory::Emotes);
        }
        if d.streamer_mode != live.streamer_mode {
            out.push(SettingsCategory::Privacy);
        }
        if d.translation != live.translation {
            out.push(SettingsCategory::Translation);
        }

        let mod_dirty = d.app_settings.show_moderation_rail
            != live.app_settings.show_moderation_rail
            || d.app_settings.show_moderation_buttons != live.app_settings.show_moderation_buttons
            || d.app_settings.moderation_buttons != live.app_settings.moderation_buttons
            || d.moderation_settings != live.moderation_settings;
        if mod_dirty {
            out.push(SettingsCategory::Moderation);
        }

        let cmds_dirty = d.custom_commands != live.custom_commands
            || d.app_settings.jeetbot_integration_enabled
                != live.app_settings.jeetbot_integration_enabled
            || d.app_settings.fossabot_integration_enabled
                != live.app_settings.fossabot_integration_enabled
            || d.app_settings.nightbot_integration_enabled
                != live.app_settings.nightbot_integration_enabled
            || d.app_settings.streamlabs_integration_enabled
                != live.app_settings.streamlabs_integration_enabled
            || d.app_settings.stream_elements_integration_enabled
                != live.app_settings.stream_elements_integration_enabled
            || d.app_settings.potat_integration_enabled
                != live.app_settings.potat_integration_enabled
            || d.app_settings.supibot_integration_enabled
                != live.app_settings.supibot_integration_enabled
            || d.player_settings != live.player_settings;
        if cmds_dirty {
            out.push(SettingsCategory::Commands);
        }

        if d.app_settings.twir_integration_enabled != live.app_settings.twir_integration_enabled
            || d.app_settings.twir_now_playing_enabled != live.app_settings.twir_now_playing_enabled
        {
            out.push(SettingsCategory::Twir);
        }
        if d.app_settings.overlay != live.app_settings.overlay {
            out.push(SettingsCategory::Overlay);
        }
        if d.action_bindings != live.action_bindings
            || d.app_settings.hotkeys != live.app_settings.hotkeys
        {
            out.push(SettingsCategory::Shortcuts);
        }
        out
    }

    pub fn has_unsaved_changes(&self, live: &AllPreferences) -> bool {
        !self.dirty_categories(live).is_empty()
    }

    pub fn validation_error(&self) -> Option<String> {
        let d = self.draft.as_ref()?;
        if d.app_settings.theme == ThemeSelection::Custom {
            let Some(pal) = d.app_settings.custom_palette.as_ref() else {
                return Some("Custom theme palette is missing".to_string());
            };
            if normalize_palette_background(&pal.background).is_none() {
                return Some("Invalid custom palette background hex color".to_string());
            }
            for (name, val) in [
                ("surface", pal.surface.as_str()),
                ("text", pal.text.as_str()),
                ("muted", pal.muted.as_str()),
                ("accent", pal.accent.as_str()),
            ] {
                if normalize_palette_color(val).is_none() {
                    return Some(format!("Invalid custom palette {name} hex color"));
                }
            }
            for (name, opt) in [
                ("link", pal.link.as_deref()),
                ("systemText", pal.system_text.as_deref()),
                ("tabBackground", pal.tab_background.as_deref()),
                ("activeTabBackground", pal.active_tab_background.as_deref()),
                (
                    "chatHeaderBackground",
                    pal.chat_header_background.as_deref(),
                ),
                ("chatInputBackground", pal.chat_input_background.as_deref()),
            ] {
                if let Some(v) = opt.filter(|s| !s.trim().is_empty())
                    && normalize_palette_background(v).is_none()
                {
                    return Some(format!("Invalid custom palette {name} color"));
                }
            }
        }
        None
    }

    pub fn open_font_picker(&mut self, target: FontPickerTarget, current_value: &str) {
        self.font_picker_target = target;
        self.font_picker_search.clear();
        self.font_picker_filter = FontFilter::All;
        self.font_picker_highlighted = Some(current_value.to_string());
        self.font_picker_selected_index = 0;
        self.font_picker_focus_search = true;
        self.font_picker_return_to_appearance = target == FontPickerTarget::ChatAppearanceChatFont;
    }
}

/// Filters all 15 categories using bilingual EN/RU word-prefix & phrase matching.
pub fn filter_settings_categories(query: &str) -> Vec<SettingsCategory> {
    let trimmed = query.trim().to_lowercase();
    if trimmed.is_empty() {
        return SettingsCategory::ALL.to_vec();
    }
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    SettingsCategory::ALL
        .iter()
        .copied()
        .filter(|cat| {
            let hay = format!(
                "{} {} {} {} {}",
                cat.label().to_lowercase(),
                cat.description().to_lowercase(),
                cat.label_for(Language::Ru).to_lowercase(),
                cat.description_for(Language::Ru).to_lowercase(),
                cat.search_keywords()
            );
            hay.contains(&trimmed) || words.iter().all(|w| hay.contains(w))
        })
        .collect()
}

/// Formats a `cpui::Shortcut` pressed by the user into GPUIX lowercase chord syntax (e.g. `ctrl+shift+k`).
pub fn format_captured_shortcut(shortcut: &Shortcut) -> Option<String> {
    let key_part = match shortcut.key {
        KeyCode::Char(c) => {
            if c.is_control() {
                return None;
            }
            if c == ' ' {
                "space".to_string()
            } else {
                c.to_ascii_lowercase().to_string()
            }
        }
        KeyCode::Named(k) => match k {
            Key::Escape => "escape".to_string(),
            Key::Enter => "enter".to_string(),
            Key::Tab => "tab".to_string(),
            Key::Space => "space".to_string(),
            Key::Backspace => "backspace".to_string(),
            Key::Delete => "delete".to_string(),
            Key::Insert => "insert".to_string(),
            Key::Home => "home".to_string(),
            Key::End => "end".to_string(),
            Key::PageUp => "pageup".to_string(),
            Key::PageDown => "pagedown".to_string(),
            Key::Left => "arrowleft".to_string(),
            Key::Right => "arrowright".to_string(),
            Key::Up => "arrowup".to_string(),
            Key::Down => "arrowdown".to_string(),
            Key::F1 => "f1".to_string(),
            Key::F2 => "f2".to_string(),
            Key::F3 => "f3".to_string(),
            Key::F4 => "f4".to_string(),
            Key::F5 => "f5".to_string(),
            Key::F6 => "f6".to_string(),
            Key::F7 => "f7".to_string(),
            Key::F8 => "f8".to_string(),
            Key::F9 => "f9".to_string(),
            Key::F10 => "f10".to_string(),
            Key::F11 => "f11".to_string(),
            Key::F12 => "f12".to_string(),
            _ => return None,
        },
    };
    let mut parts = Vec::new();
    if shortcut.mods.ctrl {
        parts.push("ctrl");
    }
    if shortcut.mods.cmd {
        parts.push("meta");
    }
    if shortcut.mods.alt {
        parts.push("alt");
    }
    if shortcut.mods.shift {
        parts.push("shift");
    }
    parts.push(&key_part);
    Some(parts.join("+"))
}

/// Switches `main_view`, opening `SettingsLeaveDialog` instead if leaving Settings with unsaved draft changes.
pub fn request_main_view_switch(
    runtime: &mut AppRuntime,
    main_view: &mut ActiveMainView,
    settings_ui: &mut SettingsUiState,
    target: ActiveMainView,
) {
    if *main_view == target {
        return;
    }
    if *main_view == ActiveMainView::Settings {
        if settings_ui.has_unsaved_changes(&runtime.prefs) {
            settings_ui.pending_leave_view = Some(target);
            return;
        }
        // Clean leave clears draft so live preview reverts and re-entry always seeds fresh.
        settings_ui.draft = None;
        runtime.theme_dirty = true;
    }
    *main_view = target;
}

/// Commits the current settings draft to `AppRuntime` and SQLite.
pub fn commit_settings_draft(
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
) -> Result<(), String> {
    if let Some(err) = settings_ui.validation_error() {
        return Err(err);
    }
    if let Some(draft) = settings_ui.draft.clone() {
        runtime.prefs = draft;
        runtime.save_all_preferences()?;
        settings_ui.draft = Some(runtime.prefs.clone());
        settings_ui.sync_buffers_needed = true;
        runtime.theme_dirty = true;
    }
    Ok(())
}

/// Renders the `SettingsLeaveDialog` guard modal when navigating away from Settings with unsaved edits.
pub fn render_settings_leave_dialog(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    main_view: &mut ActiveMainView,
    settings_ui: &mut SettingsUiState,
) {
    let Some(target) = settings_ui.pending_leave_view else {
        return;
    };
    let theme = runtime.resolved_theme;
    let lang = settings_ui
        .draft
        .as_ref()
        .map_or(runtime.prefs.app_settings.language, |d| {
            d.app_settings.language
        });
    let dirty_count = settings_ui.dirty_categories(&runtime.prefs).len();
    let val_err = settings_ui.validation_error();
    let mut stay = false;
    let mut discard = false;
    let mut save_and_leave = false;

    let dismissed = modal_backdrop_and_card(
        ui,
        &theme,
        460.0,
        tr(lang, "Unsaved Settings Changes", "Несохранённые изменения"),
        &mut runtime.icon_cache,
        |ui, _| {
            ui.column().w_fill().p(16).gap(12).children(|ui| {
                ui.text(unsaved_leave_prompt(lang, dirty_count))
                    .text_size(13)
                    .text_color(theme.text);

                if let Some(err) = &val_err {
                    ui.text(err).text_size(12).text_color(theme.danger_text);
                }

                ui.row().w_fill().mt(4).gap(8).justify_end().children(|ui| {
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Stay", "Остаться"),
                        ActionButtonVariant::Ghost,
                        false,
                    )
                    .clicked()
                    {
                        stay = true;
                    }
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Discard & leave", "Не сохранять и выйти"),
                        ActionButtonVariant::Danger,
                        false,
                    )
                    .clicked()
                    {
                        discard = true;
                    }
                    if action_button(
                        ui,
                        &theme,
                        tr(lang, "Save & leave", "Сохранить и выйти"),
                        ActionButtonVariant::Accent,
                        val_err.is_some(),
                    )
                    .clicked()
                        && val_err.is_none()
                    {
                        save_and_leave = true;
                    }
                });
            });
        },
    );

    if save_and_leave {
        match commit_settings_draft(runtime, settings_ui) {
            Ok(()) => {
                settings_ui.draft = None;
                settings_ui.pending_leave_view = None;
                runtime.theme_dirty = true;
                *main_view = target;
            }
            Err(err) => runtime.push_toast(err, true),
        }
    } else if discard {
        settings_ui.discard_draft(&runtime.prefs);
        settings_ui.draft = None;
        settings_ui.pending_leave_view = None;
        runtime.theme_dirty = true;
        *main_view = target;
    } else if stay || dismissed {
        settings_ui.pending_leave_view = None;
    }
}

/// Renders the complete 15-category `SettingsPanel` view.
pub fn render_settings_view(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    active_modal: &mut ModalKind,
    registered_fonts: &RegisteredFonts,
) {
    // Ensure draft is initialized from live runtime preferences.
    let lang = settings_ui
        .ensure_draft(&runtime.prefs)
        .app_settings
        .language;

    let theme = runtime.resolved_theme;
    let (win_w, _) = ui.window_size();
    let narrow = win_w < 900.0;

    let dirty_cats = settings_ui.dirty_categories(&runtime.prefs);
    let dirty_count = dirty_cats.len();
    let validation_err = settings_ui.validation_error();
    let matching_cats = filter_settings_categories(&settings_ui.search_query);
    let has_search = !settings_ui.search_query.trim().is_empty();
    if !matching_cats.is_empty() && !matching_cats.contains(&settings_ui.active_category) {
        settings_ui.active_category = matching_cats[0];
    }

    let mut do_save = false;
    let mut do_discard = false;

    ui.column().fill().bg(theme.bg).overflow_hidden().children(|ui| {
        // 1. Sticky Header
        ui.column()
            .w_fill()
            .px(if narrow { 16.0 } else { 24.0 })
            .pt(if narrow { 16.0 } else { 24.0 })
            .pb(16)
            .gap(12)
            .bg(theme.bg)
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .gap(12)
                    .children(|ui| {
                        ui.column().gap(3).children(|ui| {
                            ui.text(tr(lang, "Settings", "Настройки"))
                                .text_size(20)
                                .font_bold()
                                .text_color(theme.text);
                            ui.text(tr(
                                lang,
                                "Search for a setting or pick a category. Save everything with one button.",
                                "Найдите нужный параметр или выберите категорию. Всё сохраняется одной кнопкой.",
                            ))
                            .text_size(12)
                            .text_color(theme.text2);
                        });

                        ui.row().gap(8).items_center().children(|ui| {
                            if dirty_count > 0
                                && action_button(
                                    ui,
                                    &theme,
                                    tr(lang, "Discard", "Отменить"),
                                    ActionButtonVariant::Default,
                                    false,
                                )
                                .clicked()
                            {
                                do_discard = true;
                            }
                            let save_disabled = dirty_count == 0 || validation_err.is_some();
                            if action_button(
                                ui,
                                &theme,
                                tr(lang, "Save changes", "Сохранить изменения"),
                                ActionButtonVariant::Accent,
                                save_disabled,
                            )
                            .clicked()
                                && !save_disabled
                            {
                                do_save = true;
                            }
                        });
                    });

                // Status line
                let (status_text, status_color) = if let Some(err) = &validation_err {
                    (err.clone(), theme.danger_text)
                } else if dirty_count > 0 {
                    (
                        unsaved_sections_status(lang, dirty_count),
                        theme.accent.primary,
                    )
                } else {
                    (
                        tr(lang, "All changes saved", "Все изменения сохранены").to_string(),
                        theme.text2,
                    )
                };
                ui.text(status_text).text_size(11).text_color(status_color);

                // Live bilingual EN/RU search bar
                ui.row()
                    .w_fill()
                    .px(12)
                    .py(6)
                    .gap(8)
                    .rounded(18)
                    .bg(theme.surface2)
                    .border(1, theme.border)
                    .focus_within(|s| s.border(1, theme.accent.primary))
                    .items_center()
                    .children(|ui| {
                        ui_icon(ui, &mut runtime.icon_cache, UiIcon::Search, 15.0, theme.text2);
                        ui.text_input(&mut settings_ui.search_query)
                            .placeholder(tr(
                                lang,
                                "Search settings…",
                                "Поиск настроек…",
                            ))
                            .small()
                            .unframed()
                            .w_fill();
                        if !settings_ui.search_query.is_empty() {
                            let clear_r = icon_button(
                                ui,
                                &mut runtime.icon_cache,
                                &theme,
                                UiIcon::Close,
                                22.0,
                                13.0,
                                11.0,
                                false,
                                false,
                                Some(tr(lang, "Clear search", "Очистить поиск")),
                            );
                            if clear_r.clicked() {
                                settings_ui.search_query.clear();
                            }
                        }
                    });
            });

        hairline_h(ui, theme.border);

        // 2. Body: responsive left SettingsCategoryNav (190px) + right scrollable content (max_w 760)
        if narrow {
            ui.column().fill().overflow_hidden().children(|ui| {
                // Horizontal wrap nav bar on narrow windows
                ui.flow()
                    .w_fill()
                    .p(10)
                    .gap(4)
                    .children(|ui| {
                        for &cat in &matching_cats {
                            let active = settings_ui.active_category == cat;
                            let dirty = dirty_cats.contains(&cat);
                            render_category_nav_item(
                                ui,
                                &theme,
                                cat,
                                lang,
                                active,
                                dirty,
                                has_search,
                                true,
                                |c| {
                                    settings_ui.active_category = c;
                                },
                            );
                        }
                    });
                hairline_h(ui, theme.border);
                render_settings_content_pane(
                    ui,
                    runtime,
                    settings_ui,
                    active_modal,
                    registered_fonts,
                    &matching_cats,
                    &dirty_cats,
                    lang,
                    true,
                );
            });
        } else {
            ui.row().fill().overflow_hidden().items_stretch().children(|ui| {
                // Left 190px SettingsCategoryNav
                ui.scroll()
                    .w(190)
                    .h_fill()
                    .scrollbar(Scrollbar::Auto)
                    .children(|ui| {
                        ui.column().w_fill().p(16).gap(4).children(|ui| {
                            for &cat in &matching_cats {
                                let active = settings_ui.active_category == cat;
                                let dirty = dirty_cats.contains(&cat);
                                render_category_nav_item(
                                    ui,
                                    &theme,
                                    cat,
                                    lang,
                                    active,
                                    dirty,
                                    has_search,
                                    false,
                                    |c| {
                                        settings_ui.active_category = c;
                                    },
                                );
                            }
                        });
                    });

                ui.column().w(1).h_fill().bg(theme.border);

                // Right scrollable content
                render_settings_content_pane(
                    ui,
                    runtime,
                    settings_ui,
                    active_modal,
                    registered_fonts,
                    &matching_cats,
                    &dirty_cats,
                    lang,
                    false,
                );
            });
        }
    });

    if do_discard {
        settings_ui.discard_draft(&runtime.prefs);
        runtime.theme_dirty = true;
    }
    if do_save && let Err(err) = commit_settings_draft(runtime, settings_ui) {
        runtime.push_toast(err, true);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_category_nav_item(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    cat: SettingsCategory,
    lang: Language,
    active: bool,
    dirty: bool,
    show_count: bool,
    narrow: bool,
    on_select: impl FnOnce(SettingsCategory),
) {
    let bg = if active {
        theme.accent.tint12
    } else {
        Color::hex(0x000000).alpha(0.0)
    };
    let border = if active {
        theme.accent.tint25
    } else {
        Color::hex(0x000000).alpha(0.0)
    };
    let mut item = ui
        .column()
        .p(if narrow { 8 } else { 10 })
        .gap(3)
        .rounded(7)
        .bg(bg)
        .border(1, border)
        .hover(|s| {
            s.bg(if active {
                theme.accent.tint15
            } else {
                theme.fill_hover
            })
        });
    if !narrow {
        item = item.w_fill();
    }
    let label_text = if show_count {
        format!("{} ({})", cat.label_for(lang), cat.section_count())
    } else {
        cat.label_for(lang).to_string()
    };
    let (_, resp) = item.children_with_response(|ui| {
        ui.row().gap(6).items_center().children(|ui| {
            ui.text(&label_text)
                .text_size(12)
                .font_weight(if active {
                    cpui::FontWeight::BOLD
                } else {
                    cpui::FontWeight::MEDIUM
                })
                .text_color(if active {
                    theme.accent.primary
                } else {
                    theme.text
                });
            if dirty {
                ui.row().size(6, 6).rounded_full().bg(theme.accent.primary);
            }
        });
        if !narrow {
            ui.text(cat.description_for(lang))
                .text_size(10)
                .text_color(theme.text2);
        }
    });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    if resp.clicked() {
        on_select(cat);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_settings_content_pane(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    settings_ui: &mut SettingsUiState,
    active_modal: &mut ModalKind,
    registered_fonts: &RegisteredFonts,
    matching_cats: &[SettingsCategory],
    dirty_cats: &[SettingsCategory],
    lang: Language,
    narrow: bool,
) {
    let theme = runtime.resolved_theme;
    ui.scroll()
        .fill()
        .scrollbar(Scrollbar::Auto)
        .children(|ui| {
            ui.row().w_fill().justify_center().children(|ui| {
                ui.column()
                    .w_fill()
                    .max_w(760)
                    .px(if narrow { 12.0 } else { 24.0 })
                    .pt(if narrow { 12.0 } else { 24.0 })
                    .pb(48)
                    .gap(12)
                    .children(|ui| {
                        if matching_cats.is_empty() {
                            ui.column()
                                .w_fill()
                                .p(28)
                                .gap(8)
                                .rounded(14)
                                .bg(theme.surface)
                                .border(1, theme.border)
                                .items_center()
                                .children(|ui| {
                                    ui_icon(
                                        ui,
                                        &mut runtime.icon_cache,
                                        UiIcon::Search,
                                        24.0,
                                        theme.text2,
                                    );
                                    ui.text(tr(lang, "No matching settings", "Ничего не найдено"))
                                        .text_size(15)
                                        .font_semibold()
                                        .text_color(theme.text);
                                    ui.text(match lang {
                                        Language::En => format!(
                                            "Nothing matched \"{}\". Try another keyword or clear search.",
                                            settings_ui.search_query
                                        ),
                                        Language::Ru => format!(
                                            "По запросу «{}» ничего не найдено. Попробуйте другой запрос или очистите поиск.",
                                            settings_ui.search_query
                                        ),
                                    })
                                    .text_size(12)
                                    .text_color(theme.text2);
                                });
                            return;
                        }

                        let cat = settings_ui.active_category;
                        let is_dirty = dirty_cats.contains(&cat);
                        match cat {
                            SettingsCategory::General => general_import::render_general_category(
                                ui,
                                runtime,
                                settings_ui,
                                active_modal,
                                registered_fonts,
                                is_dirty,
                                narrow,
                            ),
                            SettingsCategory::Import => general_import::render_import_category(
                                ui,
                                runtime,
                                settings_ui,
                                narrow,
                            ),
                            SettingsCategory::Chat => chat_sections::render_chat_category(
                                ui,
                                runtime,
                                settings_ui,
                                active_modal,
                                is_dirty,
                                narrow,
                            ),
                            SettingsCategory::Emotes => other_sections::render_emotes_category(
                                ui,
                                runtime,
                                settings_ui,
                                is_dirty,
                                narrow,
                            ),
                            SettingsCategory::Privacy => other_sections::render_privacy_category(
                                ui,
                                runtime,
                                settings_ui,
                                is_dirty,
                                narrow,
                            ),
                            SettingsCategory::Translation => {
                                other_sections::render_translation_category(
                                    ui,
                                    runtime,
                                    settings_ui,
                                    is_dirty,
                                    narrow,
                                )
                            }
                            SettingsCategory::Moderation => {
                                other_sections::render_moderation_category(
                                    ui,
                                    runtime,
                                    settings_ui,
                                    is_dirty,
                                    narrow,
                                )
                            }
                            SettingsCategory::Commands => other_sections::render_commands_category(
                                ui,
                                runtime,
                                settings_ui,
                                is_dirty,
                                narrow,
                            ),
                            SettingsCategory::Twir => other_sections::render_twir_category(
                                ui,
                                runtime,
                                settings_ui,
                                is_dirty,
                                narrow,
                            ),
                            SettingsCategory::Plugins => other_sections::render_plugins_category(
                                ui,
                                runtime,
                                settings_ui,
                                narrow,
                            ),
                            SettingsCategory::Integrations => {
                                other_sections::render_integrations_category(
                                    ui,
                                    runtime,
                                    lang,
                                    narrow,
                                )
                            }
                            SettingsCategory::Donations => {
                                other_sections::render_donations_category(
                                    ui,
                                    runtime,
                                    settings_ui,
                                    narrow,
                                )
                            }
                            SettingsCategory::Overlay => other_sections::render_overlay_category(
                                ui,
                                runtime,
                                settings_ui,
                                is_dirty,
                                narrow,
                            ),
                            SettingsCategory::Shortcuts => {
                                other_sections::render_shortcuts_category(
                                    ui,
                                    runtime,
                                    settings_ui,
                                    is_dirty,
                                    narrow,
                                )
                            }
                            SettingsCategory::TwitchSession => {
                                other_sections::render_twitch_session_category(
                                    ui,
                                    runtime,
                                    lang,
                                    narrow,
                                )
                            }
                        }
                    });
            });
        });
}

// ============================================================
// Shared Settings Layout Primitives
// ============================================================

#[allow(clippy::too_many_arguments)]
pub fn settings_section_card(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &ResolvedTheme,
    icon: Option<UiIcon>,
    title: &str,
    dirty: bool,
    narrow: bool,
    body: impl FnOnce(&mut Ui<'_>, &mut crate::assets::IconCache),
) {
    settings_section_card_with_desc(
        ui,
        icon_cache,
        theme,
        icon,
        title,
        None,
        Language::En,
        dirty,
        narrow,
        body,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn settings_section_card_with_desc(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &ResolvedTheme,
    icon: Option<UiIcon>,
    title: &str,
    desc: Option<&str>,
    lang: Language,
    dirty: bool,
    narrow: bool,
    body: impl FnOnce(&mut Ui<'_>, &mut crate::assets::IconCache),
) {
    ui.column()
        .w_fill()
        .py(20)
        .px(if narrow { 14.0 } else { 20.0 })
        .gap(10)
        .rounded(14)
        .bg(theme.surface)
        .border(1, theme.border)
        .children(|ui| {
            ui.row()
                .w_fill()
                .justify_between()
                .items_center()
                .gap(12)
                .pb(if desc.is_some() { 0 } else { 4 })
                .children(|ui| {
                    ui.row().gap(8).items_center().children(|ui| {
                        ui.text(title.to_uppercase())
                            .text_size(16)
                            .font_black()
                            .text_color(theme.text2);
                        if let Some(ic) = icon {
                            ui.row().pt(2).children(|ui| {
                                ui_icon(ui, icon_cache, ic, 16.0, theme.text);
                            });
                        }
                    });
                    if dirty {
                        ui.row().gap(5).items_center().children(|ui| {
                            ui.row().size(6, 6).rounded_full().bg(theme.accent.primary);
                            ui.text(tr(lang, "UNSAVED", "НЕ СОХРАНЕНО"))
                                .text_size(10)
                                .font_bold()
                                .text_color(theme.accent.primary);
                        });
                    }
                });
            if let Some(description) = desc {
                ui.text(description).text_size(12).text_color(theme.text2);
            }
            body(ui, icon_cache);
        });
}

pub fn settings_row(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    label: &str,
    hint: Option<&str>,
    narrow: bool,
    control: impl FnOnce(&mut Ui<'_>),
) {
    if narrow {
        ui.column().w_fill().py(8).gap(8).children(|ui| {
            ui.column().w_fill().gap(2).children(|ui| {
                ui.text(label)
                    .text_size(14)
                    .font_medium()
                    .text_color(theme.text);
                if let Some(h) = hint {
                    ui.text(h).text_size(11).text_color(theme.text2);
                }
            });
            control(ui);
        });
    } else {
        ui.row()
            .w_fill()
            .py(8)
            .gap(16)
            .justify_between()
            .items_center()
            .children(|ui| {
                ui.column().fill().gap(2).children(|ui| {
                    ui.text(label)
                        .text_size(14)
                        .font_medium()
                        .text_color(theme.text);
                    if let Some(h) = hint {
                        ui.text(h).text_size(11).text_color(theme.text2);
                    }
                });
                control(ui);
            });
    }
}

pub fn settings_small_input(
    ui: &mut Ui<'_>,
    theme: &ResolvedTheme,
    buf: &mut String,
    width: f32,
    placeholder: &str,
) -> bool {
    let mut changed = false;
    ui.row().w(width).children(|ui| {
        if form_input(ui, theme, buf, placeholder).changed() {
            changed = true;
        }
    });
    changed
}
