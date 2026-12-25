pub mod autocomplete;
pub mod chat_view;
pub mod composer;
pub mod emote_picker;
pub mod menus;
pub mod message_row;
pub mod nav;
pub mod pane_header;
pub mod splits;
pub mod state;
pub mod tab_bar;
pub mod widgets;

use std::time::{Duration, Instant};

use cpui::{AppControl, Appearance, Place, Shortcut, Ui, Window};

use crate::runtime::{AppRuntime, HOME_TAB_ID, UiRuntimeCallback};
use crate::ui::menus::{
    render_active_modal, render_message_actions_menu, render_obs_remote_view,
    render_platforms_view, render_settings_view, render_tab_context_menu,
};
use crate::ui::splits::render_watched_splits;
use crate::ui::state::{ActiveMainView, ModalKind, UiState};
use crate::ui::tab_bar::render_app_header;

pub struct TwirChatApp {
    pub runtime: AppRuntime,
    pub ui_state: UiState,
    waker_bound: bool,
}

impl TwirChatApp {
    pub fn new(runtime: AppRuntime) -> Self {
        Self {
            runtime,
            ui_state: UiState::default(),
            waker_bound: false,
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
                UiRuntimeCallback::ImageUploaded { pane_id, image_url } => {
                    self.ui_state.pane_mut(&pane_id).pending_insert_text =
                        Some(format!("{image_url} "));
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

    fn handle_global_shortcuts(&mut self, ui: &Ui<'_>) {
        if ui.shortcut_pressed(Shortcut::command('t').shift()) {
            self.runtime.reopen_closed_tab();
            return;
        }
        if ui.shortcut_pressed(Shortcut::command('t')) {
            self.ui_state.open_add_channel(None, None);
            return;
        }
        if ui.shortcut_pressed(Shortcut::command('w')) {
            let active = self.runtime.active_tab_id.clone();
            if active != HOME_TAB_ID {
                self.runtime.close_tab(&active);
            }
            return;
        }
        if ui.shortcut_pressed(Shortcut::command('l')) {
            self.ui_state.quick_switcher_query.clear();
            self.ui_state.modal = ModalKind::TabSelector;
            return;
        }
        if ui.shortcut_pressed(Shortcut::command('k')) {
            self.ui_state.modal = ModalKind::SearchAllChats;
            return;
        }
        if ui.shortcut_pressed(Shortcut::command('f'))
            && self.ui_state.main_view == ActiveMainView::Chat
            && let Some(pane_id) = self.ui_state.focused_pane_id.clone()
        {
            let pane = self.ui_state.pane_mut(&pane_id);
            pane.search_open = !pane.search_open;
            if !pane.search_open {
                pane.update_search_query(String::new());
            }
        }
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

        if self.runtime.theme_dirty {
            self.runtime.theme_dirty = false;
            ui.set_theme(self.runtime.current_cpui_theme());
            ui.set_appearance(if self.runtime.resolved_theme.is_light {
                Appearance::Light
            } else {
                Appearance::Dark
            });
        }

        // Advance only visible animated emotes (4-frame visibility window).
        let now = Instant::now();
        self.runtime
            .image_cache
            .advance_animations(now, self.runtime.frame_no);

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
                        render_platforms_view(ui, &mut self.runtime, &mut self.ui_state);
                    }
                    ActiveMainView::Settings => {
                        render_settings_view(ui, &mut self.runtime, &mut self.ui_state);
                    }
                    ActiveMainView::ObsRemote => {
                        render_obs_remote_view(ui, &mut self.runtime, &mut self.ui_state);
                    }
                });
        });

        // 3. Global floating overlays & modals
        render_tab_context_menu(ui, &mut self.runtime, &mut self.ui_state);
        render_message_actions_menu(ui, &mut self.runtime, &mut self.ui_state);
        render_active_modal(ui, &mut self.runtime, &mut self.ui_state);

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
        let after_now = Instant::now();
        let mut next_delay = self
            .runtime
            .image_cache
            .next_due_repaint_delay(after_now, self.runtime.frame_no);
        if let Some(toast) = &self.runtime.toast_notice {
            let rem = toast.expires_at.saturating_duration_since(after_now);
            next_delay = Some(match next_delay {
                Some(prev) => prev.min(rem),
                None => rem,
            });
        }
        if let Some(delay) = next_delay {
            ui.request_repaint_after(delay.max(Duration::from_millis(8)));
        }
    }
}
