pub use crate::ui::settings::appearance_modals::{
    FontPickerEntry, build_font_picker_entries, render_chat_appearance_modal,
    render_font_picker_modal,
};
pub use crate::ui::settings::{
    FontFilter, FontPickerTarget, SettingsCategory, SettingsUiState, commit_settings_draft,
    filter_settings_categories, format_captured_shortcut, render_settings_leave_dialog,
    render_settings_view, request_main_view_switch,
};

#[cfg(test)]
mod tests {
    use cpui::{Key, KeyCode, Mods, Shortcut};

    use super::*;
    use crate::model::{CustomPalette, Language, ThemePreset, ThemeSelection};
    use crate::runtime::parse_fc_list_families;
    use crate::store::AllPreferences;

    fn default_all_prefs() -> AllPreferences {
        AllPreferences {
            app_settings: Default::default(),
            tab_channel_ids: Vec::new(),
            chat_tabs: Default::default(),
            chat_rules: Default::default(),
            notifications: Default::default(),
            emote_preferences: Default::default(),
            message_similarity: Default::default(),
            moderation_settings: Default::default(),
            streamer_mode: Default::default(),
            custom_commands: Vec::new(),
            action_bindings: Default::default(),
            player_settings: Default::default(),
            chat_logging: Default::default(),
            translation: Default::default(),
            chat_pause: Default::default(),
            image_uploader: Default::default(),
            skipped_update_sha256: None,
            home_composer_disabled_platforms: Vec::new(),
            home_plugin_channels: Vec::new(),
        }
    }

    #[test]
    fn settings_search_supports_english_and_russian_queries() {
        assert_eq!(filter_settings_categories("").len(), 15);
        assert!(filter_settings_categories("chatterino").contains(&SettingsCategory::Import));
        assert!(filter_settings_categories("палитра").contains(&SettingsCategory::General));
        assert!(filter_settings_categories("донаты").contains(&SettingsCategory::Donations));
        assert!(filter_settings_categories("хоткеи").contains(&SettingsCategory::Shortcuts));
        assert!(filter_settings_categories("модерация").contains(&SettingsCategory::Moderation));
        assert!(filter_settings_categories("оверлей").contains(&SettingsCategory::Overlay));
        assert!(filter_settings_categories("zzznonexistent").is_empty());
    }

    #[test]
    fn settings_draft_tracks_dirty_sections_and_validates_custom_palette() {
        let live = default_all_prefs();
        let mut ui = SettingsUiState::default();
        assert!(!ui.has_unsaved_changes(&live));

        let draft = ui.ensure_draft(&live);
        draft.app_settings.language = Language::Ru;
        draft.streamer_mode.hide_mod_actions = true;
        let dirty = ui.dirty_categories(&live);
        assert!(dirty.contains(&SettingsCategory::General));
        assert!(dirty.contains(&SettingsCategory::Privacy));
        assert_eq!(dirty.len(), 2);

        // Invalid custom palette blocks save
        let draft = ui.ensure_draft(&live);
        draft.app_settings.theme = ThemeSelection::Custom;
        draft.app_settings.custom_palette = Some(CustomPalette {
            background: "not-a-hex".to_string(),
            surface: "#1c1b22".to_string(),
            text: "#ecebf1".to_string(),
            muted: "#9896a8".to_string(),
            accent: "#a78bfa".to_string(),
            ..Default::default()
        });
        assert!(ui.validation_error().is_some());

        // Valid custom palette clears validation error
        let draft = ui.ensure_draft(&live);
        draft
            .app_settings
            .custom_palette
            .as_mut()
            .unwrap()
            .background = "#17161ccc".to_string();
        assert!(ui.validation_error().is_none());

        // Discard restores clean state
        ui.discard_draft(&live);
        assert!(!ui.has_unsaved_changes(&live));
        assert_eq!(
            ui.ensure_draft(&live).app_settings.theme,
            ThemeSelection::Preset(ThemePreset::Dark)
        );
    }

    #[test]
    fn shortcut_formatter_encodes_chords_cleanly() {
        let sc = Shortcut {
            mods: Mods {
                cmd: false,
                ctrl: true,
                alt: false,
                shift: true,
            },
            key: KeyCode::Char('F'),
        };
        assert_eq!(
            format_captured_shortcut(&sc).as_deref(),
            Some("ctrl+shift+f")
        );

        let nav = Shortcut {
            mods: Mods {
                cmd: false,
                ctrl: false,
                alt: true,
                shift: false,
            },
            key: KeyCode::Named(Key::Left),
        };
        assert_eq!(
            format_captured_shortcut(&nav).as_deref(),
            Some("alt+arrowleft")
        );
    }

    #[test]
    fn font_discovery_and_filtering_deduplicates_and_sorts() {
        let raw = "Noto Sans,Noto Sans Regular\nJetBrains Mono\nInter\nFira Code\nnoto sans\n";
        let discovered = parse_fc_list_families(raw);
        assert_eq!(
            discovered,
            vec![
                "Fira Code",
                "JetBrains Mono",
                "Noto Sans",
                "Noto Sans Regular"
            ]
        );

        let all =
            build_font_picker_entries(FontPickerTarget::ChatFont, &discovered, FontFilter::All, "");
        assert_eq!(all[0].value, "inherit");
        assert!(all.iter().any(|e| e.value == "inter"));
        assert!(all.iter().any(|e| e.value == "manrope"));
        assert!(all.iter().any(|e| e.value == "JetBrains Mono"));

        let sys_only = build_font_picker_entries(
            FontPickerTarget::AppFont,
            &discovered,
            FontFilter::System,
            "mono",
        );
        assert_eq!(sys_only.len(), 1);
        assert_eq!(sys_only[0].label, "JetBrains Mono");
    }

    #[test]
    fn settings_draft_commits_to_sqlite_and_persists_across_reload() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = crate::config::AppConfig::from_env();
        cfg.db_path = dir.path().join("settings_test.db");
        cfg.image_cache_dir = dir.path().join("cache");

        {
            let mut rt = crate::runtime::AppRuntime::new(cfg.clone(), false).unwrap();
            let mut ui = SettingsUiState::default();
            let draft = ui.ensure_draft(&rt.prefs);
            draft.app_settings.theme = ThemeSelection::Preset(ThemePreset::Dracula);
            draft.app_settings.show_obs_remote_button = true;
            draft.streamer_mode.hide_mod_actions = true;
            draft.translation.decode_morse = true;
            assert!(ui.has_unsaved_changes(&rt.prefs));

            commit_settings_draft(&mut rt, &mut ui).unwrap();
            assert!(!ui.has_unsaved_changes(&rt.prefs));

            // Also verify encrypted OBS password and translation API key persistence.
            rt.save_obs_profile_password("obs-1", "super-secret-pw");
            assert_eq!(rt.load_obs_profile_password("obs-1"), "super-secret-pw");
            rt.save_translation_api_key(crate::model::TranslationProvider::Deepl, "deepl-key-123");
            assert!(rt.has_translation_api_key(crate::model::TranslationProvider::Deepl));
        }

        let reloaded = crate::runtime::AppRuntime::new(cfg, false).unwrap();
        assert_eq!(
            reloaded.prefs.app_settings.theme,
            ThemeSelection::Preset(ThemePreset::Dracula)
        );
        assert!(reloaded.prefs.app_settings.show_obs_remote_button);
        assert!(reloaded.prefs.streamer_mode.hide_mod_actions);
        assert!(reloaded.prefs.translation.decode_morse);
        assert_eq!(
            reloaded.load_obs_profile_password("obs-1"),
            "super-secret-pw"
        );
        assert!(reloaded.has_translation_api_key(crate::model::TranslationProvider::Deepl));
    }

    #[test]
    fn live_theme_and_language_preview_reverts_cleanly_without_saving() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = crate::config::AppConfig::from_env();
        cfg.db_path = dir.path().join("preview_revert_test.db");
        cfg.image_cache_dir = dir.path().join("cache");

        let mut rt = crate::runtime::AppRuntime::new(cfg, false).unwrap();
        let persisted_theme = rt.prefs.app_settings.theme;
        let persisted_lang = rt.prefs.app_settings.language;

        let mut ui_state = crate::ui::state::UiState {
            main_view: crate::ui::state::ActiveMainView::Settings,
            ..Default::default()
        };

        // Mutate Settings draft only — persisted AppSettings must stay untouched.
        {
            let draft = ui_state.settings_ui.ensure_draft(&rt.prefs);
            draft.app_settings.theme = ThemeSelection::Preset(ThemePreset::Dracula);
            draft.app_settings.language = Language::Ru;
            draft.app_settings.app_font_size = 16;
        }
        assert_eq!(rt.prefs.app_settings.theme, persisted_theme);
        assert_eq!(rt.prefs.app_settings.language, persisted_lang);

        // While in Settings, effective_app_settings reflects the live draft.
        let eff = ui_state.effective_app_settings(&rt.prefs.app_settings);
        assert_eq!(eff.theme, ThemeSelection::Preset(ThemePreset::Dracula));
        assert_eq!(eff.language, Language::Ru);
        assert_eq!(eff.app_font_size, 16);

        // Requesting to leave opens SettingsLeaveDialog while keeping preview active.
        request_main_view_switch(
            &mut rt,
            &mut ui_state.main_view,
            &mut ui_state.settings_ui,
            crate::ui::state::ActiveMainView::Chat,
        );
        assert_eq!(
            ui_state.main_view,
            crate::ui::state::ActiveMainView::Settings
        );
        assert_eq!(
            ui_state.settings_ui.pending_leave_view,
            Some(crate::ui::state::ActiveMainView::Chat)
        );
        assert_eq!(
            ui_state
                .effective_app_settings(&rt.prefs.app_settings)
                .theme,
            ThemeSelection::Preset(ThemePreset::Dracula)
        );

        // Clicking Discard restores draft to persisted settings immediately.
        ui_state.settings_ui.discard_draft(&rt.prefs);
        assert_eq!(
            ui_state
                .effective_app_settings(&rt.prefs.app_settings)
                .theme,
            persisted_theme
        );
        assert_eq!(
            ui_state
                .effective_app_settings(&rt.prefs.app_settings)
                .language,
            persisted_lang
        );

        // Clean leave clears draft and reverts to persisted settings.
        ui_state.settings_ui.pending_leave_view = None;
        request_main_view_switch(
            &mut rt,
            &mut ui_state.main_view,
            &mut ui_state.settings_ui,
            crate::ui::state::ActiveMainView::Chat,
        );
        assert_eq!(ui_state.main_view, crate::ui::state::ActiveMainView::Chat);
        assert!(ui_state.settings_ui.draft.is_none());
        assert!(rt.theme_dirty);
        assert_eq!(
            ui_state
                .effective_app_settings(&rt.prefs.app_settings)
                .theme,
            persisted_theme
        );
    }

    #[test]
    fn home_composer_target_prefers_active_account_before_saved_home_channels() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = crate::config::AppConfig::from_env();
        cfg.db_path = dir.path().join("home_target_test.db");
        cfg.image_cache_dir = dir.path().join("cache");

        let mut rt = crate::runtime::AppRuntime::new(cfg, false).unwrap();
        rt.saved_home_channels.insert(
            crate::model::Platform::Twitch,
            vec!["justovich221337".to_string()],
        );

        // Without an active account, falls back to saved_home_channels.
        assert_eq!(
            crate::ui::composer::resolve_home_target_channel(&rt, crate::model::Platform::Twitch),
            "justovich221337"
        );

        // With an active account, active_accounts takes precedence over stale saved_home_channels.
        rt.active_accounts.insert(
            crate::model::Platform::Twitch,
            crate::model::Account {
                id: "acc-1".to_string(),
                platform: crate::model::Platform::Twitch,
                platform_user_id: "42".to_string(),
                username: "oceanofapathy".to_string(),
                display_name: "oceanofapathy".to_string(),
                avatar_url: None,
                scopes: Vec::new(),
                created_at: 0,
                updated_at: 0,
            },
        );
        assert_eq!(
            crate::ui::composer::resolve_home_target_channel(&rt, crate::model::Platform::Twitch),
            "oceanofapathy"
        );
    }

    #[test]
    fn font_picker_escape_returns_to_chat_appearance_and_supports_bilingual_tags() {
        let mut ui_state = crate::ui::state::UiState::default();
        ui_state
            .settings_ui
            .open_font_picker(FontPickerTarget::ChatAppearanceChatFont, "inherit");
        ui_state.modal = crate::ui::state::ModalKind::FontPicker;

        assert!(ui_state.settings_ui.font_picker_return_to_appearance);
        assert!(crate::ui::hotkeys::handle_escape_layered(&mut ui_state));
        assert_eq!(ui_state.modal, crate::ui::state::ModalKind::ChatAppearance);

        // Next Escape dismisses ChatAppearance completely.
        assert!(crate::ui::hotkeys::handle_escape_layered(&mut ui_state));
        assert_eq!(ui_state.modal, crate::ui::state::ModalKind::None);

        // Bilingual kind-tag search matches Russian "Системный" and "Встроенный".
        let discovered = vec!["JetBrains Mono".to_string()];
        let sys_ru = build_font_picker_entries(
            FontPickerTarget::ChatAppearanceChatFont,
            &discovered,
            FontFilter::All,
            "системный",
        );
        assert!(sys_ru.iter().any(|e| e.label == "JetBrains Mono"));
        let bundled_ru = build_font_picker_entries(
            FontPickerTarget::ChatAppearanceChatFont,
            &discovered,
            FontFilter::All,
            "встроенный",
        );
        assert!(bundled_ru.iter().any(|e| e.value == "inter"));
        assert!(bundled_ru.iter().any(|e| e.value == "manrope"));
    }
}
