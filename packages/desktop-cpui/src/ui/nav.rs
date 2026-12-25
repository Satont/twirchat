use cpui::{Color, CursorIcon, Ui};

use crate::assets::UiIcon;
use crate::i18n::tr;
use crate::model::StreamerMode;
use crate::runtime::AppRuntime;
use crate::ui::settings_view::request_main_view_switch;
use crate::ui::state::{ActiveMainView, ModalKind, UiState};
use crate::ui::widgets::{hairline_v, ui_icon};

/// Renders the leading `AppNavigation` cluster inside `app-header` matching GPUIX `AppNavigation.tsx`.
pub fn render_app_navigation(ui: &mut Ui<'_>, runtime: &mut AppRuntime, ui_state: &mut UiState) {
    let theme = runtime.resolved_theme;
    let connected_accounts = runtime.active_accounts.len();
    let streamer_mode_on = runtime.prefs.streamer_mode.mode == StreamerMode::On;
    let (show_obs, lang) = {
        let effective = ui_state.effective_app_settings(&runtime.prefs.app_settings);
        (effective.show_obs_remote_button, effective.language)
    };

    ui.row()
        .gap(4)
        .pb(2)
        .mr(6)
        .self_start()
        .items_center()
        .children(|ui| {
            // 1. Chat
            if nav_button(
                ui,
                &mut runtime.icon_cache,
                &theme,
                UiIcon::Chat,
                ui_state.main_view == ActiveMainView::Chat,
                tr(lang, "Chat", "Чат"),
                None,
                false,
            ) {
                request_main_view_switch(
                    runtime,
                    &mut ui_state.main_view,
                    &mut ui_state.settings_ui,
                    ActiveMainView::Chat,
                );
            }

            // 2. Platforms (with green connected count badge when > 0)
            let count_badge = (connected_accounts > 0).then_some(connected_accounts);
            if nav_button(
                ui,
                &mut runtime.icon_cache,
                &theme,
                UiIcon::Globe,
                ui_state.main_view == ActiveMainView::Platforms,
                tr(lang, "Platforms", "Платформы"),
                count_badge,
                false,
            ) {
                request_main_view_switch(
                    runtime,
                    &mut ui_state.main_view,
                    &mut ui_state.settings_ui,
                    ActiveMainView::Platforms,
                );
            }

            // 3. Settings (with red 6x6 StreamerModeDot when active)
            if nav_button(
                ui,
                &mut runtime.icon_cache,
                &theme,
                UiIcon::Settings,
                ui_state.main_view == ActiveMainView::Settings,
                tr(lang, "Settings", "Настройки"),
                None,
                streamer_mode_on,
            ) {
                request_main_view_switch(
                    runtime,
                    &mut ui_state.main_view,
                    &mut ui_state.settings_ui,
                    ActiveMainView::Settings,
                );
            }

            // 4. Optional OBS Remote
            if show_obs
                && nav_button(
                    ui,
                    &mut runtime.icon_cache,
                    &theme,
                    UiIcon::Monitor,
                    ui_state.main_view == ActiveMainView::ObsRemote,
                    "OBS Remote",
                    None,
                    false,
                )
            {
                request_main_view_switch(
                    runtime,
                    &mut ui_state.main_view,
                    &mut ui_state.settings_ui,
                    ActiveMainView::ObsRemote,
                );
            }

            // Vertical divider (1x18px)
            ui.row().mx(2).children(|ui| {
                hairline_v(ui, 18.0, theme.border);
            });

            // 5. Search all chats
            if nav_button(
                ui,
                &mut runtime.icon_cache,
                &theme,
                UiIcon::Search,
                matches!(ui_state.modal, ModalKind::SearchAllChats),
                tr(lang, "Search all chats", "Поиск по всем чатам"),
                None,
                false,
            ) {
                ui_state.dialogs_ui.search_all.snapshot_taken = false;
                ui_state.modal = ModalKind::SearchAllChats;
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn nav_button(
    ui: &mut Ui<'_>,
    icon_cache: &mut crate::assets::IconCache,
    theme: &crate::theme::ResolvedTheme,
    icon: UiIcon,
    active: bool,
    tooltip: &str,
    count_badge: Option<usize>,
    streamer_dot: bool,
) -> bool {
    let bg = if active {
        theme.nav_active_bg
    } else {
        Color::hex(0x000000).alpha(0.0)
    };
    let icon_color = if active { theme.link } else { theme.text2 };
    let hover_bg = if active {
        theme.nav_active_bg
    } else {
        theme.fill_hover
    };

    let (_, resp) = ui
        .stack()
        .size(28, 28)
        .rounded(6)
        .bg(bg)
        .center()
        .hover(|s| s.bg(hover_bg))
        .children_with_response(|ui| {
            ui_icon(ui, icon_cache, icon, 16.0, icon_color);

            if let Some(count) = count_badge {
                ui.row()
                    .absolute()
                    .top(-1)
                    .right(-2)
                    .min_w(12)
                    .h(13)
                    .px(2)
                    .rounded(7)
                    .bg(theme.surface2)
                    .border(1, theme.nav_bg)
                    .center()
                    .children(|ui| {
                        ui.text(count.to_string())
                            .text_size(9)
                            .font_bold()
                            .line_height(11)
                            .text_color(theme.success_text);
                    });
            }

            if streamer_dot {
                ui.row()
                    .absolute()
                    .top(4)
                    .right(3)
                    .size(6, 6)
                    .rounded_full()
                    .bg(theme.semantic.error);
            }
        });

    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    ui.tooltip(&resp, tooltip);
    resp.clicked()
}
