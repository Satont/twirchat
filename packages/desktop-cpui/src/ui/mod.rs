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

use std::time::{Duration, Instant};

use cpui::{AppControl, Appearance, Place, Ui, Window};

use crate::runtime::{AppRuntime, UiRuntimeCallback};
use crate::ui::drawers_modals::{ComposerImageUploadState, render_image_preview_window};
use crate::ui::hotkeys::handle_global_hotkeys;
use crate::ui::menus::{render_active_modal, render_message_actions_menu, render_tab_context_menu};
use crate::ui::obs_remote_view::render_obs_remote_view;
use crate::ui::platforms_view::render_platforms_view;
use crate::ui::settings_view::{render_settings_leave_dialog, render_settings_view};
use crate::ui::splits::render_watched_splits;
use crate::ui::state::{ActiveMainView, ModalKind, UiState};
use crate::ui::tab_bar::render_app_header;

pub struct TwirChatApp {
    pub runtime: AppRuntime,
    pub ui_state: UiState,
    waker_bound: bool,
    last_unfocused_anim_at: Option<Instant>,
}

impl TwirChatApp {
    pub fn new(runtime: AppRuntime) -> Self {
        Self {
            runtime,
            ui_state: UiState::default(),
            waker_bound: false,
            last_unfocused_anim_at: None,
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
        self.runtime.poll();
        self.drain_runtime_callbacks();

        if let Some(copy_text) = self.runtime.pending_copy_text.take() {
            ui.copy_text(&copy_text);
        }

        if self.runtime.theme_dirty {
            self.runtime.theme_dirty = false;
            ui.set_theme(self.runtime.current_cpui_theme());
            ui.set_appearance(if self.runtime.resolved_theme.is_light {
                Appearance::Light
            } else {
                Appearance::Dark
            });
        }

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

        ui.column().fill().bg(root_bg).children(|ui| {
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
                        );
                    }
                    ActiveMainView::ObsRemote => {
                        render_obs_remote_view(ui, &mut self.runtime, &mut self.ui_state.obs_ui);
                    }
                });
        });

        // 3. Global floating overlays & modals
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

        // 5. Optimal frame pacing: schedule next repaint ONLY for visible animated emotes or toast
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
