pub mod autocomplete;
pub mod autoscroll;
pub mod chat_view;
pub mod composer;
pub mod drawers_modals;
pub mod emote_picker;
pub mod hotkeys;
pub mod menus;
pub mod message_row;
pub mod nav;
pub mod pane_header;
pub mod settings_view;
pub mod splits;
pub mod state;
pub mod tab_bar;
pub mod user_card;
pub mod window_chrome;

pub use twirchat_ui_panels::ui::{obs_remote_view, platforms_view, settings, widgets};

use std::collections::HashSet;
use std::time::{Duration, Instant};

use cpui::{
    Align, AppControl, Appearance, Color, FontSet, Options, Place, Rect, Side, SubpixelOrder,
    TextAntialias, TextScale, Ui, Window,
};

use crate::assets::app_window_icon;
use crate::assets::fonts::RegisteredFonts;
use crate::cosmetics::MIN_ANIMATION_REPAINT_INTERVAL;
use crate::i18n::cpui_locale;
use crate::integrations::{
    NotificationAction, SystemTray, TrayAction, TrayError, TrayMenuState,
    drain_notification_actions, drain_tray_actions, mention_notifications_active,
    set_notification_waker, set_single_instance_waker, set_tray_waker, take_activation_requested,
    tray_unavailable_notice,
};
use crate::model::{CustomPalette, Language, Platform, ThemeMode, ThemeSelection};
use crate::runtime::{AppRuntime, HOME_TAB_ID, ToastNotice, UiRuntimeCallback, channel_buffer_key};
use crate::theme::{clamp_app_font_size, resolve_theme_from_settings};
use crate::ui::drawers_modals::{
    ComposerImageUploadState, handle_composer_clipboard_images, render_image_preview_window,
};
use crate::ui::hotkeys::handle_global_hotkeys;
use crate::ui::menus::{render_active_modal, render_message_actions_menu};
use crate::ui::obs_remote_view::render_obs_remote_view;
use crate::ui::platforms_view::render_platforms_view;
use crate::ui::settings_view::{render_settings_leave_dialog, render_settings_view};
use crate::ui::splits::render_watched_splits;
use crate::ui::state::{ActiveMainView, ModalKind, PaneFilteredCache, UiState};
use crate::ui::tab_bar::render_app_header;
use crate::ui::widgets::{hairline_h, styled_button};
use crate::ui::window_chrome::uses_frameless_windows_titlebar;

pub const DEFAULT_MAIN_WINDOW_SIZE: (f32, f32) = (1280.0, 800.0);

/// Builds the main CPUI window [`Options`] from the current [`AppRuntime`] configuration and
/// theme, used both on initial launch and when reopening the window from the system tray on
/// Wayland or after `start_minimized`.
pub fn build_main_window_options(
    runtime: &AppRuntime,
    size: (f32, f32),
    fonts: Option<FontSet>,
) -> Options {
    let app_font_size = clamp_app_font_size(runtime.prefs.app_settings.app_font_size);
    let scale = f32::from(app_font_size) / 14.0;
    let cpui_theme = runtime.resolved_theme.to_cpui_theme(14.0);
    let is_light = runtime.resolved_theme.is_light;
    let locale = cpui_locale(runtime.prefs.app_settings.language);
    let (w, h) = (size.0.max(320.0), size.1.max(240.0));

    let mut options = Options::new(&runtime.config.app_name)
        .size(w, h)
        .min_size(320, 240)
        .resizable(true)
        .decorations(!uses_frameless_windows_titlebar())
        .app_id("dev.twirchat.app")
        .transparent(runtime.resolved_theme.window_background.is_some())
        .appearance(if is_light {
            Appearance::Light
        } else {
            Appearance::Dark
        })
        .text_scale(TextScale::Fixed(scale))
        .locale(locale)
        .theme(cpui_theme);

    if let Some(font_set) = fonts {
        options = options.fonts(font_set);
    }
    if let Ok(icon) = app_window_icon() {
        options = options.icon(icon);
    }
    options
}

pub struct TwirChatApp {
    pub runtime: AppRuntime,
    pub ui_state: UiState,
    waker_bound: bool,
    applied_app_font_size: u16,
    applied_language: Language,
    applied_theme_inputs: (ThemeSelection, ThemeMode, Option<CustomPalette>),
    applied_font_tuple: (String, String, Option<String>),
    applied_text_antialias: Option<TextAntialias>,
    force_font_resync: bool,
    last_window_size: (f32, f32),
    last_active_tab_id: String,
    last_main_view: ActiveMainView,
    last_pruned_layout_rev: u64,
    last_pruned_active_tab: String,
    system_tray_enabled: bool,
    tray_init_attempted: bool,
    simulated_tray_active: bool,
    system_tray: Option<SystemTray>,
    had_window_once: bool,
    hidden_to_tray: bool,
    pending_hide_to_tray: bool,
    explicit_quit: bool,
}

impl TwirChatApp {
    pub fn new(runtime: AppRuntime, registered_fonts: RegisteredFonts) -> Self {
        let applied_app_font_size = clamp_app_font_size(runtime.prefs.app_settings.app_font_size);
        let applied_language = runtime.prefs.app_settings.language;
        let applied_theme_inputs = (
            runtime.prefs.app_settings.theme,
            runtime.prefs.app_settings.theme_mode,
            runtime.prefs.app_settings.custom_palette.clone(),
        );
        let applied_font_tuple = (
            runtime.prefs.app_settings.font_family.clone(),
            runtime.prefs.app_settings.chat_font_family.clone(),
            None,
        );
        let last_active_tab_id = runtime.active_tab_id.clone();
        let last_pruned_layout_rev = runtime.tab_layout_revision;
        let last_pruned_active_tab = runtime.active_tab_id.clone();
        let ui_state = UiState {
            registered_fonts,
            ..UiState::default()
        };
        let last_main_view = ui_state.main_view;
        Self {
            runtime,
            ui_state,
            waker_bound: false,
            applied_app_font_size,
            applied_language,
            applied_theme_inputs,
            applied_font_tuple,
            applied_text_antialias: None,
            force_font_resync: false,
            last_window_size: DEFAULT_MAIN_WINDOW_SIZE,
            last_active_tab_id,
            last_main_view,
            last_pruned_layout_rev,
            last_pruned_active_tab,
            system_tray_enabled: false,
            tray_init_attempted: false,
            simulated_tray_active: false,
            system_tray: None,
            had_window_once: false,
            hidden_to_tray: false,
            pending_hide_to_tray: false,
            explicit_quit: false,
        }
    }

    /// Enables or disables native OS system tray bootstrapping on startup.
    ///
    /// Enabled by the desktop binary (`main.rs`); left disabled by default so headless unit and
    /// integration tests never attach to a host desktop tray or session D-Bus.
    #[must_use]
    pub fn with_system_tray_enabled(mut self, enabled: bool) -> Self {
        self.system_tray_enabled = enabled;
        self
    }

    /// Simulates an active system tray without spawning a native OS tray icon (for headless tests).
    #[must_use]
    pub fn with_simulated_tray_active(mut self, active: bool) -> Self {
        self.simulated_tray_active = active;
        self.tray_init_attempted = true;
        self
    }

    /// Returns whether a native or simulated system tray is currently active.
    pub fn has_active_tray(&self) -> bool {
        self.system_tray.is_some() || self.simulated_tray_active
    }

    /// Returns whether closing the main window should currently hide to the system tray instead of
    /// exiting the application.
    pub fn should_close_to_tray(&self) -> bool {
        self.runtime.prefs.app_settings.close_to_tray
            && self.has_active_tray()
            && !self.explicit_quit
            && !self.ui_state.hotkeys_ui.quit_requested
    }

    /// Returns whether the main window is currently hidden to the system tray.
    pub fn is_hidden_to_tray(&self) -> bool {
        self.hidden_to_tray
    }

    /// Computes the current tray menu state for localization and checkmark syncing.
    pub fn tray_menu_state(&self, window_visible: bool) -> TrayMenuState {
        TrayMenuState {
            language: self.runtime.effective_app_settings().language,
            window_visible,
            mention_notifications_enabled: mention_notifications_active(
                &self.runtime.prefs.notifications,
            ),
        }
    }

    fn shutdown_tray(&mut self) {
        self.system_tray = None;
        self.simulated_tray_active = false;
        if self.system_tray_enabled {
            set_tray_waker(None);
        }
    }

    fn ensure_system_tray_initialized(&mut self, window_visible: bool) {
        if !self.system_tray_enabled || self.tray_init_attempted {
            return;
        }
        self.tray_init_attempted = true;
        let initial_state = self.tray_menu_state(window_visible);
        match SystemTray::try_new(initial_state) {
            Ok(tray) => {
                self.system_tray = Some(tray);
                tracing::info!("System tray initialized");
            }
            Err(err) => {
                tracing::warn!(
                    error = %err,
                    "System tray unavailable; falling back to standard window close behavior"
                );
                if !matches!(err, TrayError::DisabledByEnv | TrayError::NoSessionBus) {
                    let lang = self.runtime.prefs.app_settings.language;
                    self.runtime
                        .push_toast(tray_unavailable_notice(lang, &err.to_string()), true);
                }
            }
        }
    }

    fn hide_main_window_to_tray(&mut self, app: &mut AppControl<'_>) {
        self.hidden_to_tray = true;
        self.runtime.window_focused = false;
        if app.windows().contains(&Window::MAIN) {
            if app.can_hide_window(Window::MAIN) {
                app.hide_window(Window::MAIN);
            } else {
                // Wayland does not support hiding an already-shown window in place; closing
                // unmaps the surface at 0% CPU while keeping TwirChatApp alive until reopened.
                app.close_window(Window::MAIN);
            }
        }
    }

    fn show_and_focus_main_window(&mut self, app: &mut AppControl<'_>, token: Option<&str>) {
        self.hidden_to_tray = false;
        if app.windows().contains(&Window::MAIN) {
            app.focus_window_with_token(Window::MAIN, token);
        } else {
            self.applied_text_antialias = None;
            self.runtime.theme_dirty = true;
            self.force_font_resync = true;
            let options = build_main_window_options(&self.runtime, self.last_window_size, None);
            app.open_window(Window::MAIN, options);
            if token.is_some() {
                app.focus_window_with_token(Window::MAIN, token);
            }
        }
    }

    fn handle_notification_action(&mut self, app: &mut AppControl<'_>, action: NotificationAction) {
        self.show_and_focus_main_window(app, action.activation_token.as_deref());
        activate_notification_chat(
            &mut self.runtime,
            &mut self.ui_state,
            action.platform,
            &action.channel_id,
            action.message_id.as_deref(),
        );
    }

    pub fn sync_preview_app_settings(&mut self) {
        let desired = if self.ui_state.main_view == ActiveMainView::Settings
            || self.ui_state.settings_ui.pending_leave_view.is_some()
        {
            self.ui_state
                .settings_ui
                .draft
                .as_ref()
                .map(|d| &d.app_settings)
        } else {
            None
        };
        if self.runtime.preview_app_settings.as_ref() != desired {
            self.runtime.preview_app_settings = desired.cloned();
            self.runtime.sync_show_twitch_join_part_flag();
        }
    }

    fn sync_visible_wake_context(&mut self) {
        let has_global_chat_modal = matches!(
            self.ui_state.modal,
            ModalKind::SearchAllChats
                | ModalKind::ChatHistory {
                    channel_id: None,
                    ..
                }
        );
        let mut modal_channels: Vec<(Platform, String)> = Vec::new();
        match &self.ui_state.modal {
            ModalKind::ChatHistory {
                platform: Some(p),
                channel_id: Some(c),
            } => {
                modal_channels.push((*p, c.clone()));
            }
            ModalKind::UserCard {
                platform,
                channel_id,
                ..
            } if !channel_id.is_empty() => {
                modal_channels.push((*platform, channel_id.clone()));
            }
            _ => {}
        }
        for pane_id in &self.ui_state.active_rendered_panes {
            if let Some(pane) = self.ui_state.panes.get(pane_id)
                && let Some(thread) = &pane.open_thread
            {
                modal_channels.push((thread.platform, thread.channel_id.clone()));
            }
        }
        self.runtime.sync_visible_wake_context(
            self.ui_state.main_view,
            modal_channels,
            has_global_chat_modal,
        );
    }

    fn sync_text_antialias(&mut self, ui: &mut Ui<'_>) {
        let antialias = if ui.scale_factor() < 1.75
            && self.runtime.resolved_theme.window_background.is_none()
        {
            TextAntialias::Subpixel(SubpixelOrder::Rgb)
        } else {
            TextAntialias::System
        };
        if self.applied_text_antialias != Some(antialias) {
            ui.set_text_antialias(antialias);
            self.applied_text_antialias = Some(antialias);
        }
    }

    fn sync_live_appearance_preview(&mut self, ui: &mut Ui<'_>) -> bool {
        self.sync_preview_app_settings();
        let effective = self.runtime.effective_app_settings();
        let theme_inputs_changed = self.runtime.theme_dirty
            || effective.theme != self.applied_theme_inputs.0
            || effective.theme_mode != self.applied_theme_inputs.1
            || effective.custom_palette != self.applied_theme_inputs.2;
        let next_theme = if !theme_inputs_changed
            || (effective.theme == ThemeSelection::Custom
                && self.ui_state.settings_ui.validation_error().is_some())
        {
            self.runtime.resolved_theme
        } else {
            resolve_theme_from_settings(effective)
        };
        let next_font_size = clamp_app_font_size(effective.app_font_size);
        let next_language = effective.language;
        let next_theme_inputs = if theme_inputs_changed {
            Some((
                effective.theme,
                effective.theme_mode,
                effective.custom_palette.clone(),
            ))
        } else {
            None
        };

        let preview_font_ref: Option<&str> = if matches!(self.ui_state.modal, ModalKind::FontPicker)
        {
            self.ui_state
                .settings_ui
                .font_picker_highlighted
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        } else {
            None
        };
        let app_font_ref = effective.font_family.trim();
        let chat_font_ref = effective.chat_font_family.trim();
        let fonts_missing = !self.ui_state.registered_fonts.contains_family(app_font_ref)
            || !self
                .ui_state
                .registered_fonts
                .contains_family(chat_font_ref)
            || preview_font_ref.is_some_and(|p| !self.ui_state.registered_fonts.contains_family(p));
        let app_or_chat_font_changed =
            !self.applied_font_tuple.0.eq_ignore_ascii_case(app_font_ref)
                || !self
                    .applied_font_tuple
                    .1
                    .eq_ignore_ascii_case(chat_font_ref);
        let mut changed = false;

        if std::mem::take(&mut self.force_font_resync) || fonts_missing || app_or_chat_font_changed
        {
            let app_font_owned = app_font_ref.to_string();
            let chat_font_owned = chat_font_ref.to_string();
            let preview_font_owned = preview_font_ref.map(str::to_string);
            let (font_set, new_registered_fonts) =
                crate::assets::fonts::build_registered_font_set_with_preview(
                    &app_font_owned,
                    &chat_font_owned,
                    preview_font_owned.as_deref(),
                );
            ui.set_fonts(font_set);
            self.ui_state.registered_fonts = new_registered_fonts;
            self.applied_font_tuple = (app_font_owned, chat_font_owned, preview_font_owned);
            changed = true;
        }

        if next_theme != self.runtime.resolved_theme
            || self.runtime.theme_dirty
            || next_font_size != self.applied_app_font_size
            || next_language != self.applied_language
        {
            if next_theme != self.runtime.resolved_theme {
                self.runtime.readable_color_cache.clear();
                self.runtime.tab_bar_revision = self.runtime.tab_bar_revision.wrapping_add(1);
            }
            self.runtime.resolved_theme = next_theme;
            self.runtime.theme_dirty = false;
            ui.set_theme(next_theme.to_cpui_theme(14.0));
            ui.set_appearance(if next_theme.is_light {
                Appearance::Light
            } else {
                Appearance::Dark
            });
            ui.set_text_scale(TextScale::Fixed(f32::from(next_font_size) / 14.0));
            ui.set_locale(cpui_locale(next_language));
            self.sync_text_antialias(ui);
            self.applied_app_font_size = next_font_size;
            self.applied_language = next_language;
            changed = true;
        }
        if let Some(inputs) = next_theme_inputs {
            self.applied_theme_inputs = inputs;
        }

        changed
    }

    pub fn prune_inactive_pane_caches(&mut self) {
        let valid_pane_ids: HashSet<String> = self
            .runtime
            .tab_layouts
            .values()
            .flat_map(|layout| {
                layout
                    .collect_panels()
                    .into_iter()
                    .map(|panel| panel.id.to_string())
            })
            .collect();

        self.ui_state
            .panes
            .retain(|pane_id, _| valid_pane_ids.contains(pane_id));

        for (pane_id, pane) in &mut self.ui_state.panes {
            if !self.ui_state.active_rendered_panes.contains(pane_id) {
                pane.filtered_cache = PaneFilteredCache::default();
            }
        }

        if self.ui_state.pending_cache_trim {
            self.ui_state.pending_cache_trim = false;
            if !matches!(self.ui_state.modal, ModalKind::ChatHistory { .. }) {
                self.ui_state
                    .dialogs_ui
                    .chat_history
                    .loaded_messages
                    .clear();
                self.ui_state
                    .dialogs_ui
                    .chat_history
                    .loaded_messages
                    .shrink_to_fit();
            }
            if !matches!(self.ui_state.modal, ModalKind::UserCard { .. }) {
                self.ui_state.dialogs_ui.user_card.history_messages.clear();
                self.ui_state
                    .dialogs_ui
                    .user_card
                    .history_messages
                    .shrink_to_fit();
            }
            self.runtime.trim_offscreen_caches();
        }
    }

    fn drain_runtime_callbacks(&mut self) -> bool {
        let mut drained = false;
        while let Some(cb) = self.runtime.pending_callbacks.pop_front() {
            drained = true;
            match cb {
                UiRuntimeCallback::SendSucceeded {
                    pane_id,
                    submitted,
                    keep_input,
                } => {
                    self.ui_state
                        .pane_mut(&pane_id)
                        .composer
                        .complete_send(&submitted, keep_input, true);
                }
                UiRuntimeCallback::ImageUploaded {
                    pane_id,
                    image_url,
                    deletion_url,
                } => {
                    let next_upload = {
                        let pane = self.ui_state.pane_mut(&pane_id);
                        let existing = pane.pending_insert_text.get_or_insert_with(String::new);
                        existing.push_str(&image_url);
                        existing.push(' ');
                        match std::mem::take(&mut pane.image_upload) {
                            ComposerImageUploadState::Uploading {
                                images,
                                next_index,
                                mut deletion_urls,
                                uploaded_count,
                            } => {
                                if let Some(del) = deletion_url {
                                    deletion_urls.push(del);
                                }
                                let next_idx = next_index + 1;
                                let done_count = uploaded_count + 1;
                                if let Some(next_img) = images.get(next_idx).cloned() {
                                    pane.image_upload = ComposerImageUploadState::Uploading {
                                        images,
                                        next_index: next_idx,
                                        deletion_urls,
                                        uploaded_count: done_count,
                                    };
                                    Some(next_img)
                                } else {
                                    pane.image_upload = ComposerImageUploadState::Complete {
                                        uploaded_count: done_count,
                                        deletion_urls,
                                    };
                                    None
                                }
                            }
                            _ => {
                                pane.image_upload = ComposerImageUploadState::Complete {
                                    uploaded_count: 1,
                                    deletion_urls: deletion_url.into_iter().collect(),
                                };
                                None
                            }
                        }
                    };
                    if let Some(next_img) = next_upload {
                        self.runtime.upload_clipboard_image(pane_id, next_img);
                    }
                }
                UiRuntimeCallback::ImageUploadFailed { pane_id, error } => {
                    let pane = self.ui_state.pane_mut(&pane_id);
                    let (images, next_index, deletion_urls, uploaded_count) =
                        match std::mem::take(&mut pane.image_upload) {
                            ComposerImageUploadState::Uploading {
                                images,
                                next_index,
                                deletion_urls,
                                uploaded_count,
                            }
                            | ComposerImageUploadState::Failed {
                                images,
                                next_index,
                                deletion_urls,
                                uploaded_count,
                                ..
                            } => (images, next_index, deletion_urls, uploaded_count),
                            ComposerImageUploadState::Confirm { images, .. } => {
                                (images, 0, Vec::new(), 0)
                            }
                            _ => (Vec::new(), 0, Vec::new(), 0),
                        };
                    pane.image_upload = ComposerImageUploadState::Failed {
                        images,
                        next_index,
                        deletion_urls,
                        uploaded_count,
                        error,
                    };
                }
                UiRuntimeCallback::ClipboardImagesReady { pane_id, images } => {
                    handle_composer_clipboard_images(
                        &mut self.runtime,
                        &mut self.ui_state,
                        &pane_id,
                        images,
                    );
                }
                UiRuntimeCallback::DeviceCodeOpened(_) => {
                    self.ui_state.modal = ModalKind::TwitchDeviceCode;
                }
                UiRuntimeCallback::DeviceCodeClosed => {
                    if matches!(self.ui_state.modal, ModalKind::TwitchDeviceCode) {
                        self.ui_state.modal = ModalKind::None;
                    }
                }
            }
        }
        drained
    }

    fn has_pending_ui_transition(&self) -> bool {
        self.runtime.theme_dirty
            || self.runtime.pending_copy_text.is_some()
            || self.ui_state.pending_cache_trim
            || self.ui_state.modal != self.ui_state.last_modal
            || self.ui_state.focus_modal_input_next
            || self.ui_state.panes.values().any(|pane| {
                pane.focus_composer_next
                    || pane.focus_search_next
                    || pane.move_caret_to_end_next
                    || pane.scroll_to_end_next
                    || pane.scroll_to_top_next
                    || pane.scroll_page_delta != 0
                    || pane.pending_insert_text.is_some()
                    || pane.scroll_to_message_id.is_some()
            })
    }

    fn handle_global_shortcuts(&mut self, ui: &mut Ui<'_>) {
        handle_global_hotkeys(ui, &mut self.runtime, &mut self.ui_state);
    }
}

impl Drop for TwirChatApp {
    fn drop(&mut self) {
        set_notification_waker(None);
        if self.system_tray_enabled || self.simulated_tray_active {
            set_tray_waker(None);
        }
    }
}

impl cpui::App for TwirChatApp {
    fn update(&mut self, app: &mut AppControl<'_>) {
        if !self.waker_bound {
            let waker = app.waker();
            self.runtime.set_waker(waker.clone());
            set_single_instance_waker(Some(waker.clone()));
            set_notification_waker(Some(waker.clone()));
            if self.system_tray_enabled || self.simulated_tray_active {
                set_tray_waker(Some(waker));
            }
            self.waker_bound = true;
        }

        if !app.windows().is_empty() {
            self.had_window_once = true;
        }

        let mut window_visible_after = app.is_window_visible(Window::MAIN);
        self.ensure_system_tray_initialized(window_visible_after);

        // If started minimized to tray (`run_in_background`) but no tray host is available,
        // open the main window immediately instead of leaving the app unreachable.
        if app.windows().is_empty()
            && !self.had_window_once
            && !self.has_active_tray()
            && !self.explicit_quit
        {
            self.had_window_once = true;
            self.show_and_focus_main_window(app, None);
            window_visible_after = true;
        }

        let mut visual_dirty = self.runtime.poll();
        visual_dirty |= self.drain_runtime_callbacks();
        visual_dirty |= self.ui_state.dialogs_ui.poll_all_async(&mut self.runtime);

        if std::mem::take(&mut self.pending_hide_to_tray) {
            self.hide_main_window_to_tray(app);
            window_visible_after = false;
        }

        if app.reopened() || take_activation_requested() {
            self.show_and_focus_main_window(app, None);
            window_visible_after = true;
            visual_dirty = true;
        }

        for action in drain_notification_actions() {
            self.handle_notification_action(app, action);
            window_visible_after = true;
            visual_dirty = true;
        }

        if self.has_active_tray() {
            for action in drain_tray_actions() {
                match action {
                    TrayAction::ToggleWindow { activation_token } => {
                        let currently_shown =
                            window_visible_after && !app.is_window_minimized(Window::MAIN);
                        if currently_shown {
                            self.hide_main_window_to_tray(app);
                            window_visible_after = false;
                        } else {
                            self.show_and_focus_main_window(app, activation_token.as_deref());
                            window_visible_after = true;
                            visual_dirty = true;
                        }
                    }
                    TrayAction::ToggleMentionNotifications => {
                        self.runtime.toggle_mention_notifications();
                        if let Some(draft) = self.ui_state.settings_ui.draft.as_mut() {
                            draft.notifications.enabled = self.runtime.prefs.notifications.enabled;
                            draft.notifications.mentions_enabled =
                                self.runtime.prefs.notifications.mentions_enabled;
                        }
                        visual_dirty = true;
                    }
                    TrayAction::OpenSettings => {
                        self.show_and_focus_main_window(app, None);
                        self.ui_state.main_view = ActiveMainView::Settings;
                        window_visible_after = true;
                        visual_dirty = true;
                    }
                    TrayAction::Quit => {
                        self.explicit_quit = true;
                        self.hidden_to_tray = false;
                        self.runtime.flush_persistence();
                        self.shutdown_tray();
                        app.quit();
                        return;
                    }
                }
            }
        }

        if !window_visible_after {
            self.runtime.window_focused = false;
        }

        let next_tray_state = self.tray_menu_state(window_visible_after);
        if let Some(tray) = self.system_tray.as_mut() {
            tray.sync(next_tray_state);
        }

        let keep_running_without_window = !self.explicit_quit
            && self.has_active_tray()
            && (self.hidden_to_tray || !self.had_window_once);

        if app.windows().is_empty() && !window_visible_after && !keep_running_without_window {
            self.runtime.flush_persistence();
            self.shutdown_tray();
            app.quit();
        } else if !window_visible_after || (!visual_dirty && !self.has_pending_ui_transition()) {
            app.request_skip_wake_redraw();
        }
    }

    fn close_requested(&mut self, window: Window) -> bool {
        if window != Window::MAIN {
            return true;
        }
        let _ = self
            .runtime
            .settings_store
            .save_main_window_size(self.last_window_size.0, self.last_window_size.1);
        self.runtime.flush_persistence();
        if self.should_close_to_tray() {
            self.pending_hide_to_tray = true;
            return false;
        }
        self.explicit_quit = true;
        self.shutdown_tray();
        true
    }

    fn quit_requested(&mut self) -> Option<bool> {
        self.explicit_quit = true;
        self.hidden_to_tray = false;
        self.runtime.flush_persistence();
        self.shutdown_tray();
        Some(true)
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        if !self.waker_bound {
            let waker = ui.waker();
            self.runtime.set_waker(waker.clone());
            set_single_instance_waker(Some(waker.clone()));
            set_notification_waker(Some(waker.clone()));
            if self.system_tray_enabled || self.simulated_tray_active {
                set_tray_waker(Some(waker));
            }
            self.waker_bound = true;
        }
        let (win_w, win_h) = ui.window_size();
        if win_w >= 320.0 && win_h >= 240.0 {
            self.last_window_size = (win_w, win_h);
        }
        self.runtime.window_focused = ui.window_focused();
        self.runtime.frame_no = self.runtime.frame_no.saturating_add(1);
        self.runtime.image_cache.set_frame_no(self.runtime.frame_no);
        self.runtime.paint_cache.set_frame_no(self.runtime.frame_no);
        self.runtime.poll();
        self.drain_runtime_callbacks();
        self.runtime
            .set_obs_metering_active(self.ui_state.main_view == ActiveMainView::ObsRemote);
        self.ui_state
            .dialogs_ui
            .poll_whisper_errors(&mut self.runtime);
        self.ui_state.active_rendered_panes.clear();

        if let Some(copy_text) = self.runtime.pending_copy_text.take() {
            ui.copy_text(&copy_text);
        }
        if self.runtime.take_pending_taskbar_flash() {
            ui.request_attention(cpui::Attention::Informational);
        }

        // Apply live theme, text_scale, locale, and subpixel AA at frame start.
        self.sync_live_appearance_preview(ui);
        self.sync_text_antialias(ui);

        // Advance only visible animated emotes (4-frame visibility window, 90-frame hibernation).
        // Painted frames run at full speed even when unfocused (e.g. tiled/multi-monitor);
        // truly hidden/occluded windows stop painting in cpui and sleep at 0% CPU.
        let now = Instant::now();
        self.runtime
            .image_cache
            .advance_animations(now, self.runtime.frame_no);

        autoscroll::begin_autoscroll_frame(
            ui,
            &mut self.ui_state,
            &self.runtime.active_tab_id,
            &self.last_active_tab_id,
        );

        self.handle_global_shortcuts(ui);

        let theme = self.runtime.resolved_theme;
        let root_bg = theme.window_background.unwrap_or(theme.bg);
        let app_font_kind = {
            let eff = self
                .ui_state
                .effective_app_settings(&self.runtime.prefs.app_settings);
            self.ui_state
                .registered_fonts
                .resolve_app_font(&eff.font_family)
        };

        ui.column()
            .fill()
            .bg(root_bg)
            .font(app_font_kind)
            .children(|ui| {
                // 1. Top `app-header` (Navigation + ChannelTabBar + `+`)
                render_app_header(ui, &mut self.runtime, &mut self.ui_state);

                // 1b. Compact dismissible main-window OTA update bar when ReadyToRestart
                if let Some(ready_version) = self.runtime.updater.ready_banner_version() {
                    let lang = self
                        .ui_state
                        .effective_app_settings(&self.runtime.prefs.app_settings)
                        .language;
                    let (_, banner_action) =
                        render_update_ready_banner(ui, &theme, &ready_version, lang);
                    match banner_action {
                        UpdateBannerAction::None => {}
                        UpdateBannerAction::Restart => {
                            self.runtime.updater.apply_and_restart();
                        }
                        UpdateBannerAction::Later => {
                            self.runtime.updater.dismiss_banner();
                        }
                    }
                }

                // 2. Main content view area
                ui.column()
                    .fill()
                    .overflow_hidden()
                    .children(|ui| match self.ui_state.main_view {
                        ActiveMainView::Chat => {
                            render_watched_splits(ui, &mut self.runtime, &mut self.ui_state);
                        }
                        ActiveMainView::Platforms => {
                            render_platforms_view(
                                ui,
                                &mut self.runtime,
                                &mut self.ui_state.platforms_ui,
                            );
                        }
                        ActiveMainView::Settings => {
                            render_settings_view(
                                ui,
                                &mut self.runtime,
                                &mut self.ui_state.settings_ui,
                                &mut self.ui_state.modal,
                                &self.ui_state.registered_fonts,
                            );
                        }
                        ActiveMainView::ObsRemote => {
                            render_obs_remote_view(
                                ui,
                                &mut self.runtime,
                                &mut self.ui_state.obs_ui,
                            );
                        }
                    });
            });

        // 3. Global floating overlays & modals
        // When transitioning into a modal, drop background composer focus and flush SQLite if needed.
        if self.ui_state.modal != self.ui_state.last_modal {
            if matches!(self.ui_state.last_modal, ModalKind::Chatters { .. })
                && !matches!(self.ui_state.modal, ModalKind::Chatters { .. })
            {
                self.ui_state.dialogs_ui.chatters.reset();
            }
            if !matches!(self.ui_state.modal, ModalKind::None) {
                ui.clear_focus();
                self.ui_state.focus_modal_input_next = true;
                if matches!(
                    self.ui_state.modal,
                    ModalKind::ChatHistory { .. } | ModalKind::UserCard { .. }
                ) {
                    self.runtime.flush_persistence();
                }
            }
            self.ui_state.last_modal = self.ui_state.modal.clone();
        }
        render_message_actions_menu(ui, &mut self.runtime, &mut self.ui_state);
        render_active_modal(ui, &mut self.runtime, &mut self.ui_state);
        render_image_preview_window(ui, &mut self.runtime, &mut self.ui_state);
        render_settings_leave_dialog(
            ui,
            &mut self.runtime,
            &mut self.ui_state.main_view,
            &mut self.ui_state.settings_ui,
        );
        autoscroll::render_autoscroll_overlay(ui, &mut self.ui_state, &self.runtime.resolved_theme);

        // 4. Global top-center ChatNotice toast (matches GPUIX `App.tsx:ChatNotice`)
        let mut dismiss_toast = false;
        if let Some(toast) = &self.runtime.toast_notice {
            let (_, clicked) = render_toast_notice(ui, toast);
            if clicked {
                dismiss_toast = true;
            }
        }
        if dismiss_toast {
            self.runtime.toast_notice = None;
        }

        // 5. Clear active chat selection whenever the active tab changes or the user leaves Chat.
        if self.runtime.active_tab_id != self.last_active_tab_id
            || (self.last_main_view == ActiveMainView::Chat
                && self.ui_state.main_view != ActiveMainView::Chat)
        {
            crate::ui::chat_view::selection::clear_active_selection();
            self.ui_state.autoscroll = None;
            self.last_active_tab_id = self.runtime.active_tab_id.clone();
            self.last_main_view = self.ui_state.main_view;
        } else if self.ui_state.main_view != self.last_main_view {
            self.last_main_view = self.ui_state.main_view;
        }

        // 6. Release filtered row caches for non-rendered background tabs and prune removed panes
        //    ONLY when tab layout, active tab, or explicit trim flag actually changed.
        if self.ui_state.pending_cache_trim
            || self.runtime.tab_layout_revision != self.last_pruned_layout_rev
            || self.runtime.active_tab_id != self.last_pruned_active_tab
        {
            self.prune_inactive_pane_caches();
            self.last_pruned_layout_rev = self.runtime.tab_layout_revision;
            self.last_pruned_active_tab = self.runtime.active_tab_id.clone();
        }

        // Keep OBS metering gate and background wake filter synced with post-click view/modal state.
        self.runtime
            .set_obs_metering_active(self.ui_state.main_view == ActiveMainView::ObsRemote);
        self.sync_visible_wake_context();

        // 6. Sync live appearance preview after Settings/modals handled clicks this frame so any
        //    theme, font size, or language change repaints immediately on the next frame.
        if (self.ui_state.main_view == ActiveMainView::Settings
            || self.ui_state.settings_ui.pending_leave_view.is_some()
            || matches!(
                self.ui_state.modal,
                ModalKind::FontPicker | ModalKind::ChatAppearance
            )
            || self.runtime.theme_dirty)
            && self.sync_live_appearance_preview(ui)
        {
            ui.request_repaint();
        }

        // Keep tray menu labels and notification checkmark synced immediately after UI edits.
        if self.system_tray.is_some() {
            let next_tray_state = self.tray_menu_state(true);
            if let Some(tray) = self.system_tray.as_mut() {
                tray.sync(next_tray_state);
            }
        }

        // 7. Optimal frame pacing: schedule next repaint ONLY for visible animated emotes or toast
        //    expiry so an idle window with no visible animations uses 0% CPU.
        //    Cap animated emote wakeups to `MIN_ANIMATION_REPAINT_INTERVAL` (~30 FPS) with
        //    coalesced advancing so multiple staggered emotes lock in phase instead of driving
        //    continuous 60+ FPS full-UI passes; truly occluded windows sleep at 0% CPU in cpui.
        let after_now = Instant::now();
        let mut next_delay = self
            .runtime
            .image_cache
            .next_due_repaint_delay(after_now, self.runtime.frame_no)
            .map(|d| d.max(MIN_ANIMATION_REPAINT_INTERVAL));
        if let Some(toast) = &self.runtime.toast_notice {
            let rem = toast
                .expires_at
                .saturating_duration_since(after_now)
                .max(Duration::from_millis(16));
            next_delay = Some(match next_delay {
                Some(prev) => prev.min(rem),
                None => rem,
            });
        }
        if self.ui_state.main_view == ActiveMainView::ObsRemote
            && self
                .runtime
                .obs_snapshot
                .as_ref()
                .is_some_and(|s| s.connected)
        {
            let obs_delay = Duration::from_secs(1);
            next_delay = Some(match next_delay {
                Some(prev) => prev.min(obs_delay),
                None => obs_delay,
            });
        }
        if let Some(delay) = next_delay {
            ui.request_repaint_after(delay);
        }
    }
}

/// User action triggered from the main-window ready-to-install update banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UpdateBannerAction {
    None,
    Restart,
    Later,
}

/// Renders a compact, non-intrusive dismissible update bar in the main window when an OTA
/// update has finished downloading (`UpdateStatus::ReadyToRestart`) and has not been dismissed
/// for the current session.
pub(crate) fn render_update_ready_banner(
    ui: &mut Ui<'_>,
    theme: &crate::theme::ResolvedTheme,
    version: &str,
    lang: Language,
) -> (Rect, UpdateBannerAction) {
    let message = match lang {
        Language::En => format!("Update v{version} ready to install"),
        Language::Ru => format!("Обновление v{version} готово к установке"),
    };
    let restart_label = match lang {
        Language::En => "Restart",
        Language::Ru => "Перезапустить",
    };
    let later_label = match lang {
        Language::En => "Later",
        Language::Ru => "Позже",
    };

    let mut action = UpdateBannerAction::None;
    let mut bar_rect = Rect::default();

    ui.column().w_fill().bg(theme.accent.tint12).children(|ui| {
        let (_, row_resp) = ui
            .row()
            .w_fill()
            .px(12)
            .py(5)
            .gap(8)
            .items_center()
            .justify_between()
            .children_with_response(|ui| {
                ui.row().fill().gap(8).items_center().children(|ui| {
                    ui.row().size(6, 6).rounded_full().bg(theme.accent.primary);
                    ui.text(&message)
                        .text_size(12)
                        .font_medium()
                        .text_color(theme.text)
                        .truncate();
                });

                ui.row().gap(6).items_center().children(|ui| {
                    if styled_button(
                        ui,
                        restart_label,
                        theme.accent.deep,
                        theme.accent.deep_hover,
                        theme.accent.on_deep,
                        None,
                        10.0,
                        3.0,
                        12.0,
                        5.0,
                        false,
                        false,
                        None,
                    )
                    .clicked()
                    {
                        action = UpdateBannerAction::Restart;
                    }

                    if styled_button(
                        ui,
                        later_label,
                        Color::hex(0x000000).alpha(0.0),
                        theme.fill_hover,
                        theme.text2,
                        None,
                        8.0,
                        3.0,
                        12.0,
                        5.0,
                        false,
                        false,
                        None,
                    )
                    .clicked()
                    {
                        action = UpdateBannerAction::Later;
                    }
                });
            });
        bar_rect = row_resp.rect();
        hairline_h(ui, theme.accent.tint45);
    });

    (bar_rect, action)
}

/// Renders the global top-center `ChatNotice` toast matching GPUIX `App.tsx:ChatNotice`.
///
/// Positioned horizontally centered at `y = 12px` via a tight pill overlay (`Place::Anchored`
/// against a full-width top strip so the rest of the window keeps full pointer pass-through),
/// with horizontal `[dot] [text]` row layout and click-to-dismiss.
pub(crate) fn render_toast_notice(ui: &mut Ui<'_>, toast: &ToastNotice) -> (Rect, bool) {
    let (win_w, _) = ui.window_size();
    let max_w = (win_w - 24.0).clamp(160.0, 560.0);
    let (bg_color, text_color, dot_color, border_color) = if toast.is_error {
        (
            Color::hex(0x7F1D1D).alpha(0.97),
            Color::hex(0xFECACA),
            Color::hex(0xEF4444),
            Color::hex(0xEF4444).alpha(0.32),
        )
    } else {
        (
            Color::hex(0x14532D).alpha(0.97),
            Color::hex(0xBBF7D0),
            Color::hex(0x22C55E),
            Color::hex(0x22C55E).alpha(0.28),
        )
    };

    // `Place::Anchored` adds `FLOAT_GAP = 4.0` below `anchor.bottom()`, so `h = 8.0` yields
    // `y = 12.0` and `Align::Center` over `w = win_w` horizontally centers on frame 1.
    let place = Place::Anchored {
        anchor: Rect::new(0.0, 0.0, win_w, 8.0),
        side: Side::Bottom,
        align: Align::Center,
    };

    let mut pill_rect = Rect::default();
    let mut clicked = false;
    let (_, overlay_resp) = ui.overlay(place).max_w(max_w).children_with_response(|ui| {
        let (_, row_resp) = ui
            .row()
            .max_w(max_w)
            .py(8)
            .px(12)
            .gap(8)
            .rounded(10)
            .bg(bg_color)
            .border(1, border_color)
            .shadow(16, 4, Color::hex(0x000000).alpha(0.33))
            .items_center()
            .children_with_response(|ui| {
                ui.row().size(8, 8).rounded_full().bg(dot_color);
                ui.text(&toast.text).text_size(13).text_color(text_color);
            });
        pill_rect = row_resp.rect();
        if row_resp.clicked() {
            clicked = true;
        }
    });
    if overlay_resp.clicked() {
        clicked = true;
    }
    (pill_rect, clicked)
}

/// Switches the UI to the chat tab and pane where a mention notification occurred, revealing and
/// scrolling to the mentioned message when still retained in the buffer.
pub fn activate_notification_chat(
    runtime: &mut AppRuntime,
    ui_state: &mut UiState,
    platform: Platform,
    channel_id: &str,
    message_id: Option<&str>,
) -> Option<(String, String)> {
    ui_state.main_view = ActiveMainView::Chat;
    if !matches!(
        ui_state.modal,
        ModalKind::None | ModalKind::TwitchDeviceCode
    ) {
        ui_state.modal = ModalKind::None;
    }

    let (target_tab, target_pane, is_home_pane) =
        runtime.open_channel_for_notification(platform, channel_id)?;
    ui_state.focused_pane_id = Some(target_pane.clone());

    let pane = ui_state.pane_mut(&target_pane);
    pane.focus_composer_next = true;

    if let Some(mid) = message_id.filter(|s| !s.is_empty()) {
        let norm = platform.normalize_channel_id(channel_id);
        let buffer_key = if is_home_pane {
            HOME_TAB_ID.to_string()
        } else {
            channel_buffer_key(platform, &norm)
        };
        if let Some(distance_from_end) = runtime.message_distance_from_end(&buffer_key, mid) {
            pane.revealed_message_id = Some(mid.to_string());
            pane.scroll_to_message_id = Some(mid.to_string());
            if distance_from_end > 5 {
                pane.manual_paused = true;
            }
        }
    }

    Some((target_tab, target_pane))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::integrations::{ObsRemoteSnapshot, ObsScene};
    use crate::model::{AppSettings, Language};
    use crate::ui::obs_remote_view::{ObsUiState, render_preview_frame_box};
    use crate::ui::settings::appearance_modals::{
        render_chat_appearance_modal, render_live_chat_preview_card,
    };
    use crate::ui::settings::general_import::render_typography_preview_cards;
    use crate::ui::settings::{SettingsUiState, commit_settings_draft};
    use crate::ui::state::ModalKind;

    fn isolated_test_runtime() -> (tempfile::TempDir, AppRuntime) {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let db_path = dir.path().join("db.sqlite").to_string_lossy().to_string();
        let cfg = AppConfig::from_lookup(
            |k| match k {
                "DB_PATH" => Some(db_path.clone()),
                _ => None,
            },
            dir.path(),
        );
        let rt = AppRuntime::new(cfg, false).expect("init runtime");
        (dir, rt)
    }

    #[test]
    fn typography_preview_cards_expand_to_natural_height() {
        struct PreviewHarness {
            app: AppSettings,
            fonts: RegisteredFonts,
            iface_rect: Rect,
            chat_rect: Rect,
        }

        impl cpui::App for PreviewHarness {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                ui.scroll().fill().children(|ui| {
                    ui.column().w_fill().p(16).children(|ui| {
                        let (iface, chat) = render_typography_preview_cards(
                            ui,
                            &self.app,
                            &self.fonts,
                            Language::Ru,
                        );
                        self.iface_rect = iface;
                        self.chat_rect = chat;
                    });
                });
            }
        }

        let mut target = cpui::Offscreen::new(760.0, 600.0, 1.0).expect("offscreen target");
        let mut ctx = cpui::Context::new(cpui::Theme::dark());
        let mut harness = PreviewHarness {
            app: AppSettings::default(),
            fonts: RegisteredFonts::default(),
            iface_rect: Rect::default(),
            chat_rect: Rect::default(),
        };
        // Frame 1 lays out the tree; Frame 2 reads the committed previous-frame rects.
        ctx.frame(&mut target, &mut harness);
        ctx.frame(&mut target, &mut harness);

        assert!(
            harness.iface_rect.h > 50.0,
            "INTERFACE TypographyPreview card collapsed: {:?}",
            harness.iface_rect
        );
        assert!(
            harness.chat_rect.h > 50.0,
            "CHAT TypographyPreview card collapsed: {:?}",
            harness.chat_rect
        );
        assert!(
            harness.iface_rect.w > 200.0 && harness.chat_rect.w > 200.0,
            "TypographyPreview cards collapsed horizontally: iface={:?}, chat={:?}",
            harness.iface_rect,
            harness.chat_rect
        );
    }

    #[test]
    fn chat_appearance_dialog_and_preview_cards_do_not_collapse() {
        struct AppearanceDialogHarness {
            runtime: AppRuntime,
            settings_ui: SettingsUiState,
            modal: ModalKind,
            fonts: RegisteredFonts,
            live_preview_rect: Rect,
            outer_preview_rect: Rect,
        }

        impl cpui::App for AppearanceDialogHarness {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                let theme = self.runtime.resolved_theme;
                let chat_font = self.fonts.resolve_chat_font(
                    &self.runtime.prefs.app_settings.chat_font_family,
                    &self.runtime.prefs.app_settings.font_family,
                );
                ui.scroll().fill().children(|ui| {
                    ui.column().w_fill().p(16).gap(12).children(|ui| {
                        self.live_preview_rect = render_live_chat_preview_card(
                            ui,
                            &mut self.runtime.icon_cache,
                            &theme,
                            &self.runtime.prefs.app_settings,
                            chat_font,
                            1.0,
                            Language::En,
                            false,
                        );
                        let (_, preview_r) = ui.column().w_fill().children_with_response(|ui| {
                            let _ = render_typography_preview_cards(
                                ui,
                                &self.runtime.prefs.app_settings,
                                &self.fonts,
                                Language::En,
                            );
                        });
                        self.outer_preview_rect = preview_r.rect();
                    });
                });
                render_chat_appearance_modal(
                    ui,
                    &mut self.runtime,
                    &mut self.settings_ui,
                    &mut self.modal,
                    &self.fonts,
                );
            }
        }

        let mut target = cpui::Offscreen::new(1000.0, 800.0, 1.0).expect("offscreen target");
        let (_dir, runtime) = isolated_test_runtime();
        let mut ctx = cpui::Context::new(cpui::Theme::dark());
        let mut harness = AppearanceDialogHarness {
            runtime,
            settings_ui: SettingsUiState::default(),
            modal: ModalKind::ChatAppearance,
            fonts: RegisteredFonts::default(),
            live_preview_rect: Rect::default(),
            outer_preview_rect: Rect::default(),
        };
        let out1 = ctx.frame(&mut target, &mut harness);
        let out2 = ctx.frame(&mut target, &mut harness);
        assert!(out1.drawn && out2.drawn);
        assert!(
            harness.live_preview_rect.h > 250.0,
            "ChatAppearanceDialog live preview card collapsed: {:?}",
            harness.live_preview_rect
        );
        assert!(
            harness.outer_preview_rect.h > 50.0,
            "TypographyPreview wrapper collapsed: {:?}",
            harness.outer_preview_rect
        );
    }

    #[test]
    fn obs_preview_frame_and_scene_cards_do_not_collapse() {
        struct ObsHarness {
            runtime: AppRuntime,
            obs_ui: ObsUiState,
            preview_rect: Rect,
            program_rect: Rect,
        }

        impl cpui::App for ObsHarness {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                let theme = self.runtime.resolved_theme;
                ui.scroll().fill().children(|ui| {
                    ui.row().w_fill().p(16).gap(12).children(|ui| {
                        self.preview_rect = render_preview_frame_box(
                            ui,
                            &theme,
                            Language::Ru,
                            "Предпросмотр",
                            Color::hex(0x22C55E),
                            "Scene 1",
                            None,
                        );
                        self.program_rect = render_preview_frame_box(
                            ui,
                            &theme,
                            Language::Ru,
                            "Эфир",
                            Color::hex(0xEF4444),
                            "Scene 2",
                            None,
                        );
                    });
                });
                // Also render the full connected OBS Remote view including scene grid cards.
                ui.column().fill().children(|ui| {
                    render_obs_remote_view(ui, &mut self.runtime, &mut self.obs_ui);
                });
            }
        }

        let mut target = cpui::Offscreen::new(1200.0, 800.0, 1.0).expect("offscreen target");
        let (_dir, mut runtime) = isolated_test_runtime();
        runtime.obs_snapshot = Some(ObsRemoteSnapshot {
            connected: true,
            studio_mode: true,
            version: "31.1.0".to_string(),
            program_scene: "Main".to_string(),
            preview_scene: "BRB".to_string(),
            scenes: vec![
                ObsScene {
                    name: "Main".to_string(),
                    items: Vec::new(),
                },
                ObsScene {
                    name: "BRB".to_string(),
                    items: Vec::new(),
                },
            ],
            ..ObsRemoteSnapshot::default()
        });
        let mut ctx = cpui::Context::new(cpui::Theme::dark());
        let mut harness = ObsHarness {
            runtime,
            obs_ui: ObsUiState::default(),
            preview_rect: Rect::default(),
            program_rect: Rect::default(),
        };
        ctx.frame(&mut target, &mut harness);
        ctx.frame(&mut target, &mut harness);

        assert!(
            harness.preview_rect.h > 100.0,
            "OBS Preview frame box collapsed: {:?}",
            harness.preview_rect
        );
        assert!(
            harness.program_rect.h > 100.0,
            "OBS Program frame box collapsed: {:?}",
            harness.program_rect
        );
    }

    #[test]
    fn toast_notice_renders_top_center_horizontal_pill() {
        struct ToastHarness {
            toast: ToastNotice,
            pill_rect: Rect,
        }

        impl cpui::App for ToastHarness {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                ui.column().fill().children(|ui| {
                    ui.text("Background content");
                });
                let (rect, _) = render_toast_notice(ui, &self.toast);
                self.pill_rect = rect;
            }
        }

        let win_w = 1280.0;
        let mut target = cpui::Offscreen::new(win_w, 800.0, 1.0).expect("offscreen target");
        let mut ctx = cpui::Context::new(cpui::Theme::dark());
        let mut harness = ToastHarness {
            toast: ToastNotice {
                text: "Copied URL to clipboard".to_string(),
                is_error: false,
                expires_at: Instant::now() + Duration::from_secs(4),
            },
            pill_rect: Rect::default(),
        };
        ctx.frame(&mut target, &mut harness);
        ctx.frame(&mut target, &mut harness);

        let r = harness.pill_rect;
        assert!(
            (r.y - 12.0).abs() <= 1.0,
            "Toast should sit at y=12px (not y=0): {r:?}"
        );
        let center_x = r.x + r.w / 2.0;
        assert!(
            (center_x - win_w / 2.0).abs() <= 2.0,
            "Toast should be horizontally centered (expected ~{}, got {}): {r:?}",
            win_w / 2.0,
            center_x
        );
        assert!(
            r.h >= 24.0 && r.h <= 48.0,
            "Toast should be a compact single horizontal row (not stacked vertically): {r:?}"
        );
        assert!(
            r.w < win_w / 2.0,
            "Toast overlay should stay tightly sized to pill so outer area passes pointer events: {r:?}"
        );
    }

    #[test]
    fn commit_settings_draft_does_not_emit_noisy_toast() {
        let (_dir, mut runtime) = isolated_test_runtime();
        let mut settings_ui = SettingsUiState::default();
        let draft = settings_ui.ensure_draft(&runtime.prefs);
        draft.app_settings.font_size = 15;
        commit_settings_draft(&mut runtime, &mut settings_ui).expect("commit settings");
        assert!(
            runtime.toast_notice.is_none(),
            "Saving settings should update inline header status without emitting a floating toast"
        );
    }

    #[test]
    fn idle_chat_frame_has_zero_repaint_zero_damage_and_no_wake() {
        use crate::assets::fonts::build_registered_font_set;
        use crate::model::{
            AccountUpsert, ChatAuthor, ChatBadge, ChatTheme, MessageKind, NormalizedChatMessage,
            Platform,
        };

        let (_dir, mut runtime) = isolated_test_runtime();
        runtime.prefs.app_settings.chat_theme = ChatTheme::Compact;
        runtime.prefs.app_settings.chat_font_family = "Segoe UI Variable Static Text".to_string();
        runtime.prefs.app_settings.font_size = 16;
        runtime.prefs.app_settings.show_avatars = true;
        runtime.prefs.app_settings.show_badges = true;
        runtime.prefs.app_settings.show_timestamp = true;
        runtime
            .account_store
            .upsert(&AccountUpsert {
                id: "acc-1".to_string(),
                platform: Platform::Twitch,
                platform_user_id: "100".to_string(),
                username: "satont".to_string(),
                display_name: "Satont".to_string(),
                avatar_url: None,
                access_token: "tok".to_string(),
                refresh_token: None,
                expires_at: None,
                scopes: vec!["chat:read".to_string()],
            })
            .expect("upsert");
        let acc = runtime
            .account_store
            .find_by_id("acc-1")
            .expect("find")
            .expect("account");
        runtime.accounts.push(acc.clone());
        runtime.active_accounts.insert(Platform::Twitch, acc);

        for i in 0..30 {
            runtime.ingest_message(
                NormalizedChatMessage {
                    id: format!("m-{i}"),
                    local_twitch_echo_id: None,
                    platform: Platform::Twitch,
                    channel_id: "satont".to_string(),
                    author: ChatAuthor {
                        id: format!("u-{}", i % 5),
                        username: Some(format!("user_{}", i % 5)),
                        display_name: format!("User{}", i % 5),
                        color: Some("#ff5555".to_string()),
                        avatar_url: None,
                        badges: vec![ChatBadge {
                            id: "mod/1".to_string(),
                            badge_type: "moderator".to_string(),
                            text: "Moderator".to_string(),
                            description: Some("Channel Moderator".to_string()),
                            image_url: None,
                        }],
                    },
                    text: format!("Hey @satont idle message number {i} without animated emotes"),
                    emotes: Vec::new(),
                    timestamp_ms: 1_700_000_000_000 + i as i64 * 1000,
                    kind: MessageKind::Message,
                    metadata: None,
                    reply: None,
                    delivery: None,
                },
                false,
            );
        }

        let (font_set, reg_fonts) = build_registered_font_set(
            &runtime.prefs.app_settings.font_family,
            &runtime.prefs.app_settings.chat_font_family,
        );
        let mut app = TwirChatApp::new(runtime, reg_fonts);
        let mut target = cpui::Offscreen::new(1280.0, 800.0, 1.0).expect("offscreen");
        let mut ctx = cpui::Context::new(app.runtime.resolved_theme.to_cpui_theme(14.0));
        ctx.set_fonts(font_set);

        // Warmup layout frames settle initial rects and theme/AA state.
        let _ = ctx.frame(&mut target, &mut app);
        let _ = ctx.frame(&mut target, &mut app);

        let steady = ctx.frame(&mut target, &mut app);
        assert!(steady.drawn, "steady frame should report drawn");
        assert!(
            !steady.repaint,
            "idle TwirChatApp frame must not request continuous repaint"
        );
        assert_eq!(
            steady.damaged, 0.0,
            "idle TwirChatApp frame must report 0 damaged pixels"
        );
        assert!(
            steady.wake.is_none(),
            "idle TwirChatApp with no visible animations or toast must schedule no timer wake: {:?}",
            steady.wake
        );
    }

    #[test]
    fn animated_emotes_coalesce_staggered_ticks_and_pace_at_30fps() {
        use crate::cosmetics::{ImageCache, encode_animated_gif};

        let dir = tempfile::TempDir::new().expect("tempdir");
        let mut cache = ImageCache::new(dir.path().to_path_buf());
        cache.set_frame_no(1);

        let make_gif = |delay_ms: u32| {
            let f0 = vec![255u8; 4 * 4 * 4];
            let f1 = vec![100u8; 4 * 4 * 4];
            encode_animated_gif(&[(4, 4, f0, delay_ms), (4, 4, f1, delay_ms)]).expect("gif")
        };

        let t0 = Instant::now();
        // Emote A due at t0 + 30ms, Emote B due at t0 + 40ms (10ms apart, within 12ms coalesce window).
        cache
            .insert_bytes("https://cdn.example/a.gif", make_gif(30), t0)
            .expect("insert a");
        cache
            .insert_bytes("https://cdn.example/b.gif", make_gif(40), t0)
            .expect("insert b");

        // Mark both visible on frame 1.
        assert!(
            cache
                .get_or_request("https://cdn.example/a.gif", 1, None)
                .is_some()
        );
        assert!(
            cache
                .get_or_request("https://cdn.example/b.gif", 1, None)
                .is_some()
        );

        // Unrelated event at t0 + 22ms (neither due yet): must NOT prematurely advance either emote.
        cache.advance_animations(t0 + Duration::from_millis(22), 2);
        assert_eq!(
            cache.animated_frame_decodes("https://cdn.example/a.gif"),
            Some(1)
        );
        assert_eq!(
            cache.animated_frame_decodes("https://cdn.example/b.gif"),
            Some(1)
        );

        // At t0 + 30ms Emote A is due and Emote B is only 10ms away (<= 12ms): BOTH advance together!
        cache.advance_animations(t0 + Duration::from_millis(30), 3);
        assert_eq!(
            cache.animated_frame_decodes("https://cdn.example/a.gif"),
            Some(2)
        );
        assert_eq!(
            cache.animated_frame_decodes("https://cdn.example/b.gif"),
            Some(2),
            "nearly-due staggered emote should coalesce into the same repaint tick"
        );

        // Next due delay is now >= 30ms instead of waking again 10ms later!
        let next = cache
            .next_due_repaint_delay(t0 + Duration::from_millis(30), 3)
            .expect("next delay");
        assert!(
            next >= Duration::from_millis(30),
            "coalesced emotes should defer next wakeup to >= 30ms, got {next:?}"
        );
    }

    #[test]
    fn update_ready_banner_renders_compact_bar_and_dismissal_marks_runtime_dirty() {
        use crate::updater::{UpdateService, UpdateStatus};

        struct BannerHarness {
            theme: crate::theme::ResolvedTheme,
            lang: Language,
            rect: Rect,
        }

        impl cpui::App for BannerHarness {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                ui.column().fill().children(|ui| {
                    let (rect, _) = render_update_ready_banner(ui, &self.theme, "1.9.0", self.lang);
                    self.rect = rect;
                });
            }
        }

        let (_dir, mut runtime) = isolated_test_runtime();
        let updater = UpdateService::new();
        runtime.set_updater(updater.clone());

        updater.set_status_for_test(UpdateStatus::ReadyToRestart {
            version: "1.9.0".to_string(),
        });
        assert!(runtime.poll());
        assert_eq!(updater.ready_banner_version().as_deref(), Some("1.9.0"));

        for lang in [Language::En, Language::Ru] {
            let mut target = cpui::Offscreen::new(640.0, 200.0, 1.0).expect("offscreen");
            let mut ctx = cpui::Context::new(cpui::Theme::dark());
            let mut harness = BannerHarness {
                theme: runtime.resolved_theme,
                lang,
                rect: Rect::default(),
            };
            ctx.frame(&mut target, &mut harness);
            ctx.frame(&mut target, &mut harness);
            assert!(
                harness.rect.w > 200.0 && harness.rect.h > 18.0 && harness.rect.h < 60.0,
                "update ready banner for {lang:?} must be compact and visible: {:?}",
                harness.rect
            );
        }

        // Dismissing the banner must mark runtime.poll() visually dirty and hide the banner
        // while keeping the gear attention indicator active.
        assert!(!runtime.poll());
        updater.dismiss_banner();
        assert!(
            runtime.poll(),
            "dismissing main-window update banner must mark AppRuntime::poll() visually dirty"
        );
        assert_eq!(updater.ready_banner_version(), None);
        assert!(updater.has_attention_indicator());
        updater.shutdown();
    }

    #[test]
    fn clicking_notification_opens_watched_channel_and_reveals_mention() {
        use crate::model::{ChatAuthor, MessageKind, NormalizedChatMessage};

        let (_dir, mut runtime) = isolated_test_runtime();
        let wc = runtime
            .add_watched_channel(Platform::Twitch, "forsen", true, None)
            .expect("add watched channel");

        // Switch back to Home + Settings view + open a modal so the click must restore Chat & tab.
        runtime.select_tab(HOME_TAB_ID);
        let mut ui_state = UiState {
            main_view: ActiveMainView::Settings,
            modal: ModalKind::AddChannel {
                target_panel_id: None,
                split_direction: None,
            },
            ..UiState::default()
        };

        let make_msg = |id: &str, text: &str| NormalizedChatMessage {
            id: id.to_string(),
            local_twitch_echo_id: None,
            platform: Platform::Twitch,
            channel_id: "forsen".to_string(),
            author: ChatAuthor {
                id: "100".to_string(),
                username: Some("alice".to_string()),
                display_name: "Alice".to_string(),
                color: None,
                avatar_url: None,
                badges: Vec::new(),
            },
            text: text.to_string(),
            timestamp_ms: 1_700_000_000_000,
            kind: MessageKind::Message,
            emotes: Vec::new(),
            reply: None,
            metadata: None,
            delivery: None,
        };

        // Case 1: Recent mention near the bottom of chat -> reveals & scrolls without pausing.
        runtime.ingest_message(make_msg("mention-recent", "@me hello!"), false);
        let (tab_id, pane_id) = activate_notification_chat(
            &mut runtime,
            &mut ui_state,
            Platform::Twitch,
            "forsen",
            Some("mention-recent"),
        )
        .expect("notification click should resolve watched channel");
        assert_eq!(tab_id, wc.id);
        assert_eq!(runtime.active_tab_id, wc.id);
        assert_eq!(ui_state.main_view, ActiveMainView::Chat);
        assert!(matches!(ui_state.modal, ModalKind::None));
        assert_eq!(ui_state.focused_pane_id.as_deref(), Some(pane_id.as_str()));
        {
            let pane = ui_state.pane_mut(&pane_id);
            assert!(pane.focus_composer_next);
            assert!(!pane.manual_paused);
            assert_eq!(pane.revealed_message_id.as_deref(), Some("mention-recent"));
            assert_eq!(pane.scroll_to_message_id.as_deref(), Some("mention-recent"));
        }

        // Case 2: Older mention scrolled past 8 newer messages -> pauses pane so mention stays visible.
        for idx in 0..8 {
            runtime.ingest_message(make_msg(&format!("later-{idx}"), "chatter"), false);
        }
        runtime.select_tab(HOME_TAB_ID);
        let (_tab2, pane_id2) = activate_notification_chat(
            &mut runtime,
            &mut ui_state,
            Platform::Twitch,
            "forsen",
            Some("mention-recent"),
        )
        .expect("notification click should resolve older mention");
        assert_eq!(runtime.active_tab_id, wc.id);
        assert!(ui_state.pane_mut(&pane_id2).manual_paused);

        // Case 3: Closed watched channel tab -> reopens tab when notification is clicked.
        runtime.close_tab(&wc.id);
        assert_eq!(runtime.active_tab_id, HOME_TAB_ID);
        let (reopened_tab, _) = activate_notification_chat(
            &mut runtime,
            &mut ui_state,
            Platform::Twitch,
            "forsen",
            Some("mention-recent"),
        )
        .expect("notification click should reopen closed watched tab");
        assert_eq!(reopened_tab, wc.id);
        assert_eq!(runtime.active_tab_id, wc.id);
    }
}
