pub mod autocomplete;
pub mod chat_view;
pub mod composer;
pub mod drawers_modals;
pub mod emote_picker;
pub mod hotkeys;
pub mod menus;
pub mod message_row;
pub mod nav;
pub mod obs_remote_view;
pub mod pane_header;
pub mod platforms_view;
pub mod settings;
pub mod settings_view;
pub mod splits;
pub mod state;
pub mod tab_bar;
pub mod user_card;
pub mod widgets;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use cpui::{AppControl, Appearance, Place, SubpixelOrder, TextAntialias, TextScale, Ui, Window};

use crate::assets::fonts::RegisteredFonts;
use crate::i18n::cpui_locale;
use crate::model::{Language, ThemeSelection};
use crate::runtime::{AppRuntime, UiRuntimeCallback};
use crate::theme::{clamp_app_font_size, resolve_theme_from_settings};
use crate::ui::drawers_modals::{ComposerImageUploadState, render_image_preview_window};
use crate::ui::hotkeys::handle_global_hotkeys;
use crate::ui::menus::{render_active_modal, render_message_actions_menu, render_tab_context_menu};
use crate::ui::obs_remote_view::render_obs_remote_view;
use crate::ui::platforms_view::render_platforms_view;
use crate::ui::settings_view::{render_settings_leave_dialog, render_settings_view};
use crate::ui::splits::render_watched_splits;
use crate::ui::state::{ActiveMainView, ModalKind, PaneFilteredCache, UiState};
use crate::ui::tab_bar::render_app_header;

pub struct TwirChatApp {
    pub runtime: AppRuntime,
    pub ui_state: UiState,
    waker_bound: bool,
    last_unfocused_anim_at: Option<Instant>,
    applied_app_font_size: u16,
    applied_language: Language,
    applied_font_tuple: (String, String, Option<String>),
    last_active_tab_id: String,
    last_main_view: ActiveMainView,
}

impl TwirChatApp {
    pub fn new(runtime: AppRuntime, registered_fonts: RegisteredFonts) -> Self {
        let applied_app_font_size = clamp_app_font_size(runtime.prefs.app_settings.app_font_size);
        let applied_language = runtime.prefs.app_settings.language;
        let applied_font_tuple = (
            runtime.prefs.app_settings.font_family.clone(),
            runtime.prefs.app_settings.chat_font_family.clone(),
            None,
        );
        let last_active_tab_id = runtime.active_tab_id.clone();
        let ui_state = UiState {
            registered_fonts,
            ..UiState::default()
        };
        let last_main_view = ui_state.main_view;
        Self {
            runtime,
            ui_state,
            waker_bound: false,
            last_unfocused_anim_at: None,
            applied_app_font_size,
            applied_language,
            applied_font_tuple,
            last_active_tab_id,
            last_main_view,
        }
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
        }
    }

    fn sync_text_antialias(&self, ui: &mut Ui<'_>) {
        let antialias = if ui.scale_factor() < 1.75
            && self.runtime.resolved_theme.window_background.is_none()
        {
            TextAntialias::Subpixel(SubpixelOrder::Rgb)
        } else {
            TextAntialias::System
        };
        ui.set_text_antialias(antialias);
    }

    fn sync_live_appearance_preview(&mut self, ui: &mut Ui<'_>) -> bool {
        self.sync_preview_app_settings();
        let effective = self.runtime.effective_app_settings();
        let next_theme = if effective.theme == ThemeSelection::Custom
            && self.ui_state.settings_ui.validation_error().is_some()
        {
            self.runtime.resolved_theme
        } else {
            resolve_theme_from_settings(effective)
        };
        let next_font_size = clamp_app_font_size(effective.app_font_size);
        let next_language = effective.language;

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

        if fonts_missing || app_or_chat_font_changed {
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

    fn drain_runtime_callbacks(&mut self) {
        while let Some(cb) = self.runtime.pending_callbacks.pop_front() {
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
                    let pane = self.ui_state.pane_mut(&pane_id);
                    pane.pending_insert_text = Some(format!("{image_url} "));
                    pane.image_upload = ComposerImageUploadState::Complete {
                        image_url,
                        deletion_url,
                    };
                }
                UiRuntimeCallback::ImageUploadFailed { pane_id, error } => {
                    let pane = self.ui_state.pane_mut(&pane_id);
                    let prev_bytes = match std::mem::take(&mut pane.image_upload) {
                        ComposerImageUploadState::Uploading { png_bytes }
                        | ComposerImageUploadState::Confirm { png_bytes, .. }
                        | ComposerImageUploadState::Failed { png_bytes, .. } => png_bytes,
                        _ => Vec::new(),
                    };
                    pane.image_upload = ComposerImageUploadState::Failed {
                        png_bytes: prev_bytes,
                        error,
                    };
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
    }

    fn handle_global_shortcuts(&mut self, ui: &mut Ui<'_>) {
        handle_global_hotkeys(ui, &mut self.runtime, &mut self.ui_state);
    }
}

impl cpui::App for TwirChatApp {
    fn update(&mut self, app: &mut AppControl<'_>) {
        if !self.waker_bound {
            self.runtime.set_waker(app.waker());
            self.waker_bound = true;
        }
        self.runtime.poll();
        self.drain_runtime_callbacks();
        if app.windows().is_empty() {
            self.runtime.flush_persistence();
            app.quit();
        }
    }

    fn close_requested(&mut self, _window: Window) -> bool {
        self.runtime.flush_persistence();
        true
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        if !self.waker_bound {
            self.runtime.set_waker(ui.waker());
            self.waker_bound = true;
        }
        self.runtime.window_focused = ui.window_focused();
        self.runtime.frame_no = self.runtime.frame_no.saturating_add(1);
        self.runtime.image_cache.set_frame_no(self.runtime.frame_no);
        self.runtime.paint_cache.set_frame_no(self.runtime.frame_no);
        self.runtime.poll();
        self.drain_runtime_callbacks();
        self.ui_state
            .dialogs_ui
            .poll_whisper_errors(&mut self.runtime);
        self.ui_state.active_rendered_panes.clear();

        if let Some(copy_text) = self.runtime.pending_copy_text.take() {
            ui.copy_text(&copy_text);
        }

        // Apply live theme, text_scale, locale, and subpixel AA at frame start.
        self.sync_live_appearance_preview(ui);
        self.sync_text_antialias(ui);

        // Advance only visible animated emotes (4-frame visibility window, 90-frame hibernation).
        // When the window is unfocused, throttle animation advancement to 100ms so background CPU
        // stays near-zero.
        let now = Instant::now();
        let should_advance_anims = if self.runtime.window_focused {
            self.last_unfocused_anim_at = None;
            true
        } else {
            let due = self
                .last_unfocused_anim_at
                .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(100));
            if due {
                self.last_unfocused_anim_at = Some(now);
            }
            due
        };
        if should_advance_anims {
            self.runtime
                .image_cache
                .advance_animations(now, self.runtime.frame_no);
        }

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
        render_tab_context_menu(ui, &mut self.runtime, &mut self.ui_state);
        render_message_actions_menu(ui, &mut self.runtime, &mut self.ui_state);
        render_active_modal(ui, &mut self.runtime, &mut self.ui_state);
        render_image_preview_window(ui, &mut self.runtime, &mut self.ui_state);
        render_settings_leave_dialog(
            ui,
            &mut self.runtime,
            &mut self.ui_state.main_view,
            &mut self.ui_state.settings_ui,
        );

        // 4. Global top-center ToastNotice
        if let Some(toast) = &self.runtime.toast_notice {
            let dot_color = if toast.is_error {
                theme.semantic.error
            } else {
                theme.semantic.success
            };
            ui.overlay(Place::Edge(cpui::Side::Top))
                .mt(12)
                .py(8)
                .px(12)
                .gap(8)
                .rounded(10)
                .bg(theme.popover)
                .border(1, theme.dialog_border)
                .shadow_md()
                .items_center()
                .children(|ui| {
                    ui.row().size(8, 8).rounded_full().bg(dot_color);
                    ui.text(&toast.text).text_size(13).text_color(theme.text);
                });
        }

        // 5. Clear active chat selection whenever the active tab changes or the user leaves Chat.
        if self.runtime.active_tab_id != self.last_active_tab_id
            || (self.last_main_view == ActiveMainView::Chat
                && self.ui_state.main_view != ActiveMainView::Chat)
        {
            crate::ui::chat_view::selection::clear_active_selection();
            self.last_active_tab_id = self.runtime.active_tab_id.clone();
            self.last_main_view = self.ui_state.main_view;
        } else if self.ui_state.main_view != self.last_main_view {
            self.last_main_view = self.ui_state.main_view;
        }

        // 6. Release filtered row caches for non-rendered background tabs and prune removed panes.
        self.prune_inactive_pane_caches();

        // 6. Sync live appearance preview after Settings/modals handled clicks this frame so any
        //    theme, font size, or language change repaints immediately on the next frame.
        if self.sync_live_appearance_preview(ui) {
            ui.request_repaint();
        }

        // 7. Optimal frame pacing: schedule next repaint ONLY for visible animated emotes or toast
        //    expiry so an idle window with no visible animations uses 0% CPU.
        //    Clamp focused repaints to 16ms (60 FPS max) and unfocused animations to 100ms.
        let after_now = Instant::now();
        let min_anim_delay = if self.runtime.window_focused {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(100)
        };
        let mut next_delay = self
            .runtime
            .image_cache
            .next_due_repaint_delay(after_now, self.runtime.frame_no)
            .map(|d| d.max(min_anim_delay));
        if let Some(toast) = &self.runtime.toast_notice {
            let rem = toast.expires_at.saturating_duration_since(after_now);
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
            ui.request_repaint_after(delay.max(Duration::from_millis(16)));
        }
    }
}
