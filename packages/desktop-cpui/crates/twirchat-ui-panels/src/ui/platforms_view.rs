use std::collections::HashMap;
use std::time::{Duration, Instant};

use cpui::{Color, CursorIcon, Key, Place, Scrollbar, Side, Ui};

use crate::assets::UiIcon;
use crate::i18n::tr;
use crate::model::{Account, Language, Platform, PlatformConnectionState, PlatformStatus};
use crate::runtime::{AppRuntime, StreamEditorInfo};
use crate::ui::widgets::{
    ActionButtonVariant, action_button, avatar_circle, clicked_outside_rects, form_input,
    format_viewer_count, hairline_h, icon_button, menu_item_row, ui_icon,
};

/// Canonical GPUIX platform card order (`['twitch', 'youtube', 'vkplay', 'kick']`).
pub const PLATFORM_ORDER: [Platform; 4] = [
    Platform::Twitch,
    Platform::YouTube,
    Platform::VkPlay,
    Platform::Kick,
];

const STREAM_POLL_INTERVAL: Duration = Duration::from_secs(60);
const MAX_STREAM_TITLE_CHARS: usize = 140;

#[derive(Debug, Default, Clone)]
pub struct StreamEditorDraft {
    pub editing: bool,
    pub title: String,
    pub category_query: String,
    pub selected_category_id: String,
    pub selected_category_name: String,
    pub last_searched_query: String,
    pub dropdown_open: bool,
    pub last_poll: Option<Instant>,
}

#[derive(Debug, Default)]
pub struct PlatformsUiState {
    /// Per-platform expanded state (default `true`; collapsing flips body to `Add account`).
    pub expanded: HashMap<Platform, bool>,
    /// Open split-dropdown on `AddAccountButton`.
    pub add_menu_platform: Option<(Platform, f32, f32)>,
    /// Open `⋮` account action menu in `SavedAccounts` (`(platform, account_id, x, y)`).
    pub account_menu: Option<(Platform, String, f32, f32)>,
    /// Per-platform embedded `StreamEditor` state (Twitch & Kick).
    pub stream_editors: HashMap<Platform, StreamEditorDraft>,
}

impl PlatformsUiState {
    pub fn is_expanded(&self, platform: Platform) -> bool {
        self.expanded.get(&platform).copied().unwrap_or(true)
    }

    pub fn toggle_expanded(&mut self, platform: Platform) {
        let next = !self.is_expanded(platform);
        self.expanded.insert(platform, next);
    }
}

/// Computes live status dot color and human-readable status label for a `PlatformCard`.
pub fn platform_status_summary(
    platform: Platform,
    active_account: Option<&Account>,
    saved_count: usize,
    conn_state: Option<&PlatformConnectionState>,
) -> (Color, String) {
    platform_status_summary_for(
        platform,
        active_account,
        saved_count,
        conn_state,
        Language::En,
    )
}

pub fn platform_status_summary_for(
    platform: Platform,
    active_account: Option<&Account>,
    saved_count: usize,
    conn_state: Option<&PlatformConnectionState>,
    lang: Language,
) -> (Color, String) {
    let green = Color::hex(0x22C55E);
    let amber = Color::hex(0xF59E0B);
    let red = Color::hex(0xEF4444);
    let gray = Color::hex(0x4B5563);

    match conn_state.map(|s| s.status) {
        Some(PlatformStatus::Connecting) => (
            amber,
            tr(lang, "Connecting...", "Подключение...").to_string(),
        ),
        Some(PlatformStatus::Error) => {
            let msg = conn_state.and_then(|s| s.error.as_deref()).unwrap_or("");
            let short = if msg.is_empty() {
                tr(lang, "Connection error", "Ошибка подключения").to_string()
            } else {
                msg.chars().take(48).collect()
            };
            (red, short)
        }
        Some(PlatformStatus::Connected) => {
            if active_account.is_some() {
                if saved_count > 1 {
                    (
                        green,
                        match lang {
                            Language::En => format!("Connected ({saved_count} accounts)"),
                            Language::Ru => format!("Подключено (аккаунтов: {saved_count})"),
                        },
                    )
                } else {
                    (green, tr(lang, "Connected", "Подключено").to_string())
                }
            } else {
                (
                    green,
                    tr(lang, "Connected (anonymous)", "Подключено (анонимно)").to_string(),
                )
            }
        }
        _ => {
            if active_account.is_some() {
                if saved_count > 1 {
                    (
                        green,
                        match lang {
                            Language::En => format!("Connected ({saved_count} accounts)"),
                            Language::Ru => format!("Подключено (аккаунтов: {saved_count})"),
                        },
                    )
                } else {
                    (green, tr(lang, "Connected", "Подключено").to_string())
                }
            } else if saved_count > 0 {
                (
                    gray,
                    match lang {
                        Language::En => format!("{saved_count} saved (anonymous)"),
                        Language::Ru => format!("Сохранено: {saved_count} (анонимно)"),
                    },
                )
            } else {
                let _ = platform;
                (gray, tr(lang, "Not connected", "Не подключено").to_string())
            }
        }
    }
}

/// Renders the full 1-to-1 `PlatformsPanel` main view.
pub fn render_platforms_view(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    platforms_ui: &mut PlatformsUiState,
) {
    let theme = runtime.resolved_theme;
    let lang = runtime.prefs.app_settings.language;
    let (win_w, _) = ui.window_size();
    let narrow = win_w < 760.0;

    // Schedule periodic stream info refreshes for connected Twitch & Kick accounts.
    let now = Instant::now();
    for platform in [Platform::Twitch, Platform::Kick] {
        if runtime.active_accounts.contains_key(&platform) {
            let editor = platforms_ui.stream_editors.entry(platform).or_default();
            let needs_poll = editor
                .last_poll
                .is_none_or(|t| now.saturating_duration_since(t) >= STREAM_POLL_INTERVAL);
            if needs_poll {
                editor.last_poll = Some(now);
                runtime.fetch_stream_editor_info(platform);
            }
        }
    }

    let accounts = runtime.accounts.clone();
    let active_accounts = runtime.active_accounts.clone();
    let conn_states = runtime.connection_states.clone();

    let mut actions = PendingPlatformActions::default();

    ui.scroll()
        .fill()
        .bg(theme.bg)
        .scrollbar(Scrollbar::Auto)
        .children(|ui| {
            ui.column()
                .w_fill()
                .px(if narrow { 16.0 } else { 32.0 })
                .py(if narrow { 20.0 } else { 28.0 })
                .gap(24)
                .children(|ui| {
                    // 1. Header (`globe` 30px + `"Platforms"` 30px bold + underlined 18px subtitle)
                    ui.column().pl(8).gap(4).children(|ui| {
                        ui.row().gap(10).items_center().children(|ui| {
                            ui_icon(ui, &mut runtime.icon_cache, UiIcon::Globe, 30.0, theme.text);
                            ui.text(tr(lang, "Platforms", "Платформы"))
                                .text_size(30)
                                .font_bold()
                                .text_color(theme.text);
                        });
                        ui.rich_text::<()>(|t| {
                            t.text(tr(
                                lang,
                                "Connect accounts, manage multiple logins, and edit stream metadata",
                                "Подключайте аккаунты, управляйте профилями и редактируйте данные стрима",
                            ))
                            .underline();
                        })
                        .text_size(18)
                        .text_color(theme.text2);
                    });

                    // 2. Responsive 4-card grid in exact `['twitch', 'youtube', 'vkplay', 'kick']` order
                    let cols = if win_w >= 1180.0 {
                        4
                    } else if win_w >= 640.0 {
                        2
                    } else {
                        1
                    };
                    ui.column().w_fill().gap(16).children(|ui| {
                        for chunk in PLATFORM_ORDER.chunks(cols) {
                            ui.row().w_fill().gap(16).items_stretch().children(|ui| {
                                for &platform in chunk {
                                    let plat_saved: Vec<Account> = accounts
                                        .iter()
                                        .filter(|a| a.platform == platform)
                                        .cloned()
                                        .collect();
                                    let active = active_accounts.get(&platform).cloned();
                                    let conn =
                                        find_platform_connection_state(&conn_states, platform);
                                    ui.column().w_fill().h_fill().children(|ui| {
                                        ui.key(platform.as_str(), |ui| {
                                            render_platform_card(
                                                ui,
                                                runtime,
                                                platforms_ui,
                                                platform,
                                                active.as_ref(),
                                                &plat_saved,
                                                conn,
                                                &mut actions,
                                            );
                                        });
                                    });
                                }
                            });
                        }
                    });

                    // 3. Saved Accounts section below cards
                    render_saved_accounts_section(
                        ui,
                        runtime,
                        platforms_ui,
                        &accounts,
                        &active_accounts,
                        &mut actions,
                    );
                });
        });

    // 4. Floating dropdowns for `AddAccountButton` and `SavedAccounts` `⋮` menus
    render_add_account_dropdown(ui, runtime, platforms_ui, &mut actions);
    render_saved_account_menu(ui, runtime, platforms_ui, &mut actions);

    // 5. Execute deferred runtime mutations cleanly outside borrow scopes
    apply_pending_platform_actions(runtime, platforms_ui, actions);
}

#[derive(Default)]
struct PendingPlatformActions {
    start_oauth: Option<Platform>,
    copy_auth_link: Option<Platform>,
    set_active: Option<(Platform, Option<String>)>,
    forget_account: Option<String>,
    search_categories: Option<(Platform, String)>,
    save_stream: Option<(Platform, String, String, String)>,
    refresh_stream: Option<Platform>,
}

fn find_platform_connection_state(
    states: &HashMap<String, PlatformConnectionState>,
    platform: Platform,
) -> Option<&PlatformConnectionState> {
    let prefix = format!("{}:", platform.as_str());
    let mut best: Option<&PlatformConnectionState> = None;
    for (k, v) in states {
        if k == platform.as_str() || k.starts_with(&prefix) {
            match v.status {
                PlatformStatus::Connected => return Some(v),
                PlatformStatus::Connecting => best = Some(v),
                PlatformStatus::Error if best.is_none() => best = Some(v),
                _ => {}
            }
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn render_platform_card(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    platforms_ui: &mut PlatformsUiState,
    platform: Platform,
    active: Option<&Account>,
    saved: &[Account],
    conn: Option<&PlatformConnectionState>,
    actions: &mut PendingPlatformActions,
) {
    let theme = runtime.resolved_theme;
    let lang = runtime.prefs.app_settings.language;
    let brand = theme.platform_colors.for_platform(platform);
    let emblem_fg = if platform == Platform::Kick {
        Color::hex(0x000000)
    } else {
        Color::hex(0xFFFFFF)
    };
    let (dot_color, status_label) =
        platform_status_summary_for(platform, active, saved.len(), conn, lang);
    let has_accounts = active.is_some() || !saved.is_empty();
    let expanded = has_accounts && platforms_ui.is_expanded(platform);

    ui.column()
        .w_fill()
        .h_fill()
        .bg(theme.surface)
        .border(1, theme.border)
        .rounded(14)
        .children(|ui| {
            // Card Header
            ui.row()
                .w_fill()
                .p(16)
                .gap(12)
                .items_center()
                .children(|ui| {
                    // 40x40 rounded(10) brand emblem
                    ui.row()
                        .size(40, 40)
                        .rounded(10)
                        .bg(brand)
                        .center()
                        .children(|ui| {
                            ui_icon(
                                ui,
                                &mut runtime.icon_cache,
                                UiIcon::for_platform(platform),
                                20.0,
                                emblem_fg,
                            );
                        });

                    // Platform name + status dot & label
                    ui.column().w_fill().gap(4).children(|ui| {
                        ui.text(platform.display_name())
                            .text_size(15)
                            .font_bold()
                            .text_color(theme.text)
                            .truncate();
                        ui.row().gap(6).items_center().children(|ui| {
                            ui.row().size(7, 7).rounded_full().bg(dot_color);
                            ui.text(&status_label)
                                .text_size(12)
                                .text_color(theme.text2)
                                .truncate();
                        });
                    });

                    // Collapse/expand chevron button (flips body to Add account)
                    if has_accounts {
                        let chev = if expanded {
                            UiIcon::ChevronDown
                        } else {
                            UiIcon::ChevronRight
                        };
                        let resp = icon_button(
                            ui,
                            &mut runtime.icon_cache,
                            &theme,
                            chev,
                            28.0,
                            16.0,
                            8.0,
                            false,
                            false,
                            Some(if expanded {
                                tr(lang, "Add another account", "Добавить ещё аккаунт")
                            } else {
                                tr(lang, "Show active account", "Показать активный аккаунт")
                            }),
                        );
                        if resp.clicked() {
                            platforms_ui.toggle_expanded(platform);
                        }
                    }
                });

            hairline_h(ui, theme.border);

            // Card Body
            if expanded {
                // Active account row or anonymous prompt
                ui.column().w_fill().p(16).gap(12).children(|ui| {
                    if let Some(acc) = active {
                        let rt_handle = runtime.tokio_rt.handle().clone();
                        ui.row().w_fill().gap(10).items_center().children(|ui| {
                            // 36x36 avatar with 2px platform ring
                            ui.row()
                                .size(36, 36)
                                .rounded_full()
                                .bg(brand)
                                .border(2, brand)
                                .center()
                                .overflow_hidden()
                                .children(|ui| {
                                    avatar_circle(
                                        ui,
                                        &mut runtime.image_cache,
                                        Some(&rt_handle),
                                        acc.avatar_url.as_deref(),
                                        &acc.display_name,
                                        None,
                                        32.0,
                                    );
                                });

                            ui.column().w_fill().gap(2).children(|ui| {
                                ui.text(&acc.display_name)
                                    .text_size(13)
                                    .font_semibold()
                                    .text_color(theme.text)
                                    .truncate();
                                ui.text(format!("@{}", acc.username))
                                    .text_size(11)
                                    .text_color(theme.text2)
                                    .truncate();
                            });

                            // Danger-hover DisconnectButton (switches to anonymous)
                            let (_, disc_resp) = ui
                                .row()
                                .px(12)
                                .py(7)
                                .rounded(8)
                                .bg(theme.fill)
                                .border(1, theme.border)
                                .hover(|s| {
                                    s.bg(Color::hex(0xEF4444).alpha(0.14))
                                        .border(1, Color::hex(0xEF4444).alpha(0.35))
                                })
                                .center()
                                .children_with_response(|ui| {
                                    ui.text(tr(lang, "Disconnect", "Отключить"))
                                        .text_size(12)
                                        .font_semibold()
                                        .text_color(theme.text2);
                                });
                            if disc_resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if disc_resp.clicked() {
                                actions.set_active = Some((platform, None));
                            }
                        });
                    } else {
                        // Anonymous mode with saved accounts available
                        ui.column().w_fill().gap(10).children(|ui| {
                            ui.text(tr(
                                lang,
                                "Browsing anonymously (read-only)",
                                "Анонимный режим (только чтение)",
                            ))
                            .text_size(12)
                            .text_color(theme.text2);
                            if let Some(first) = saved.first()
                                && action_button(
                                    ui,
                                    &theme,
                                    &match lang {
                                        Language::En => {
                                            format!("Use first added (@{})", first.username)
                                        }
                                        Language::Ru => {
                                            format!("Использовать @{}", first.username)
                                        }
                                    },
                                    ActionButtonVariant::Accent,
                                    false,
                                )
                                .clicked()
                            {
                                actions.set_active = Some((platform, Some(first.id.clone())));
                            }
                        });
                    }
                });

                // Embedded StreamEditor inside connected Twitch & Kick cards
                if active.is_some() && matches!(platform, Platform::Twitch | Platform::Kick) {
                    hairline_h(ui, theme.border);
                    let info = runtime
                        .stream_info_cache
                        .get(&platform)
                        .cloned()
                        .unwrap_or_default();
                    let categories = runtime
                        .stream_categories
                        .get(&platform)
                        .map(|(_, items)| items.clone())
                        .unwrap_or_default();
                    render_stream_editor(
                        ui,
                        runtime,
                        platforms_ui,
                        platform,
                        &info,
                        &categories,
                        actions,
                    );
                }
            } else {
                // Add Account Body (default when no accounts, or when user collapsed card to add another)
                ui.column().fill().p(16).gap(14).center().children(|ui| {
                    ui_icon(ui, &mut runtime.icon_cache, UiIcon::Link, 28.0, theme.text2);
                    ui.text(if saved.is_empty() {
                        match lang {
                            Language::En => format!(
                                "Sign in with {} to send messages and moderate.",
                                platform.display_name()
                            ),
                            Language::Ru => format!(
                                "Войдите в {}, чтобы отправлять сообщения и модерировать.",
                                platform.display_name()
                            ),
                        }
                    } else {
                        match lang {
                            Language::En => format!(
                                "Add another {} account to switch quickly.",
                                platform.display_name()
                            ),
                            Language::Ru => format!(
                                "Добавьте ещё один аккаунт {} для быстрого переключения.",
                                platform.display_name()
                            ),
                        }
                    })
                    .text_size(12)
                    .text_color(theme.text2);

                    // Split AddAccountButton (primary "Add account" + right chevron dropdown)
                    ui.row()
                        .w_fill()
                        .rounded(8)
                        .bg(theme.fill)
                        .border(1, theme.border)
                        .children(|ui| {
                            let (_, primary_resp) = ui
                                .row()
                                .w_fill()
                                .px(14)
                                .py(9)
                                .gap(8)
                                .center()
                                .hover(|s| s.bg(theme.fill_hover))
                                .children_with_response(|ui| {
                                    ui_icon(
                                        ui,
                                        &mut runtime.icon_cache,
                                        UiIcon::Plus,
                                        14.0,
                                        theme.text,
                                    );
                                    ui.text(tr(lang, "Add account", "Добавить аккаунт"))
                                        .text_size(13)
                                        .font_semibold()
                                        .text_color(theme.text);
                                });
                            if primary_resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if primary_resp.clicked() {
                                actions.start_oauth = Some(platform);
                            }

                            ui.column().w(1).h(34).bg(theme.border);

                            let (_, more_resp) = ui
                                .row()
                                .px(10)
                                .py(9)
                                .center()
                                .hover(|s| s.bg(theme.fill_hover))
                                .children_with_response(|ui| {
                                    ui_icon(
                                        ui,
                                        &mut runtime.icon_cache,
                                        UiIcon::ChevronDown,
                                        12.0,
                                        theme.text2,
                                    );
                                });
                            if more_resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if more_resp.clicked() {
                                let rect = more_resp.rect();
                                platforms_ui.add_menu_platform = Some((
                                    platform,
                                    (rect.x - 190.0).max(8.0),
                                    rect.y + rect.h + 4.0,
                                ));
                            }
                        });
                });
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn render_stream_editor(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    platforms_ui: &mut PlatformsUiState,
    platform: Platform,
    info: &StreamEditorInfo,
    categories: &[crate::runtime::StreamCategoryResult],
    actions: &mut PendingPlatformActions,
) {
    let theme = runtime.resolved_theme;
    let lang = runtime.prefs.app_settings.language;
    let editor = platforms_ui.stream_editors.entry(platform).or_default();
    let just_saved = info
        .last_saved_at
        .is_some_and(|t| t.elapsed() < Duration::from_millis(1500));

    ui.column()
        .w_fill()
        .px(16)
        .pt(14)
        .pb(16)
        .gap(8)
        .children(|ui| {
            if !editor.editing {
                // Read mode: LIVE/OFFLINE badge, viewers, Refresh + Edit pill
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    let (badge_bg, badge_border, badge_fg, badge_txt) = if info.is_live {
                        (
                            Color::hex(0xEF4444).alpha(0.15),
                            Color::hex(0xEF4444).alpha(0.35),
                            Color::hex(0xEF4444),
                            tr(lang, "LIVE", "В ЭФИРЕ"),
                        )
                    } else {
                        (
                            theme.surface2,
                            theme.border,
                            theme.text2,
                            tr(lang, "OFFLINE", "НЕ В СЕТИ"),
                        )
                    };
                    ui.row()
                        .px(7)
                        .py(2)
                        .rounded(4)
                        .bg(badge_bg)
                        .border(1, badge_border)
                        .children(|ui| {
                            ui.text(badge_txt)
                                .text_size(10)
                                .font_bold()
                                .text_color(badge_fg);
                        });

                    if info.is_live {
                        ui.text(match lang {
                            Language::En => {
                                format!("{} viewers", format_viewer_count(info.viewers))
                            }
                            Language::Ru => {
                                format!("{} на стриме", format_viewer_count(info.viewers))
                            }
                        })
                        .text_size(12)
                        .text_color(theme.text2);
                    }
                    if just_saved {
                        ui.text(tr(lang, "Saved", "Сохранено"))
                            .text_size(11)
                            .font_semibold()
                            .text_color(theme.success_text);
                    }

                    ui.spacer();

                    let refresh_resp = icon_button(
                        ui,
                        &mut runtime.icon_cache,
                        &theme,
                        UiIcon::Refresh,
                        22.0,
                        12.0,
                        5.0,
                        false,
                        info.loading,
                        Some(tr(lang, "Refresh stream status", "Обновить статус стрима")),
                    );
                    if refresh_resp.clicked() && !info.loading {
                        actions.refresh_stream = Some(platform);
                    }

                    let (_, edit_resp) = ui
                        .row()
                        .px(8)
                        .py(3)
                        .gap(5)
                        .rounded(6)
                        .bg(theme.accent.tint10)
                        .border(1, theme.accent.tint20)
                        .hover(|s| s.bg(theme.accent.tint20))
                        .items_center()
                        .children_with_response(|ui| {
                            ui_icon(
                                ui,
                                &mut runtime.icon_cache,
                                UiIcon::Edit,
                                12.0,
                                theme.accent.primary,
                            );
                            ui.text(tr(lang, "Edit", "Изменить"))
                                .text_size(11)
                                .font_semibold()
                                .text_color(theme.accent.primary);
                        });
                    if edit_resp.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if edit_resp.clicked() {
                        editor.editing = true;
                        editor.title = info.title.clone();
                        editor.category_query = info.category_name.clone();
                        editor.selected_category_id = info.category_id.clone();
                        editor.selected_category_name = info.category_name.clone();
                        editor.last_searched_query = info.category_name.clone();
                        editor.dropdown_open = false;
                    }
                });

                let title_display = if info.title.trim().is_empty() {
                    if info.loading {
                        tr(lang, "Loading stream info...", "Загрузка данных стрима...")
                    } else {
                        tr(lang, "No stream title set", "Название стрима не задано")
                    }
                } else {
                    info.title.as_str()
                };
                ui.text(title_display)
                    .text_size(13)
                    .font_semibold()
                    .text_color(theme.text)
                    .truncate();

                if !info.category_name.is_empty() {
                    ui.text(&info.category_name)
                        .text_size(12)
                        .text_color(theme.text2)
                        .truncate();
                }
                if let Some(err) = &info.error {
                    ui.text(err).text_size(11).text_color(theme.danger_text);
                }
            } else {
                // Edit mode: top action bar + title (max 140) + category search + results dropdown
                ui.row()
                    .w_fill()
                    .justify_between()
                    .items_center()
                    .children(|ui| {
                        ui.row().gap(5).items_center().children(|ui| {
                            ui_icon(
                                ui,
                                &mut runtime.icon_cache,
                                UiIcon::Pencil,
                                12.0,
                                theme.text2,
                            );
                            ui.text(tr(lang, "EDIT STREAM", "РЕДАКТИРОВАНИЕ СТРИМА"))
                                .text_size(11)
                                .font_bold()
                                .text_color(theme.text2);
                        });

                        ui.row().gap(6).children(|ui| {
                            let (_, cancel_resp) = ui
                                .row()
                                .size(28, 28)
                                .rounded(7)
                                .bg(theme.fill)
                                .border(1, theme.border)
                                .hover(|s| s.bg(theme.fill_hover))
                                .center()
                                .children_with_response(|ui| {
                                    ui_icon(
                                        ui,
                                        &mut runtime.icon_cache,
                                        UiIcon::Close,
                                        14.0,
                                        theme.text2,
                                    );
                                });
                            if cancel_resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if cancel_resp.clicked() {
                                editor.editing = false;
                                editor.dropdown_open = false;
                            }

                            let (_, save_resp) = ui
                                .row()
                                .size(28, 28)
                                .rounded(7)
                                .bg(theme.accent.primary)
                                .hover(|s| s.bg(theme.accent.deep))
                                .center()
                                .children_with_response(|ui| {
                                    ui_icon(
                                        ui,
                                        &mut runtime.icon_cache,
                                        UiIcon::Check,
                                        14.0,
                                        theme.accent.on_primary,
                                    );
                                });
                            if save_resp.hovered() {
                                ui.set_cursor(CursorIcon::Pointer);
                            }
                            if save_resp.clicked() && !info.saving {
                                actions.save_stream = Some((
                                    platform,
                                    editor.title.trim().to_string(),
                                    editor.selected_category_id.clone(),
                                    editor.selected_category_name.clone(),
                                ));
                                editor.editing = false;
                                editor.dropdown_open = false;
                            }
                        });
                    });

                // Title input (max 140 chars)
                ui.row().w_fill().justify_between().children(|ui| {
                    ui.text(tr(lang, "TITLE", "НАЗВАНИЕ"))
                        .text_size(10)
                        .font_bold()
                        .text_color(theme.text2);
                    ui.text(format!(
                        "{}/{MAX_STREAM_TITLE_CHARS}",
                        editor.title.chars().count()
                    ))
                    .text_size(10)
                    .text_color(theme.text2);
                });
                let title_resp = form_input(
                    ui,
                    &theme,
                    &mut editor.title,
                    tr(lang, "Stream title...", "Название стрима..."),
                );
                if editor.title.chars().count() > MAX_STREAM_TITLE_CHARS {
                    editor.title = editor.title.chars().take(MAX_STREAM_TITLE_CHARS).collect();
                }
                if title_resp.submitted() {
                    actions.save_stream = Some((
                        platform,
                        editor.title.trim().to_string(),
                        editor.selected_category_id.clone(),
                        editor.selected_category_name.clone(),
                    ));
                    editor.editing = false;
                    editor.dropdown_open = false;
                }

                // Category search input + live results dropdown
                ui.row().gap(5).items_center().children(|ui| {
                    ui_icon(
                        ui,
                        &mut runtime.icon_cache,
                        UiIcon::Search,
                        11.0,
                        theme.text2,
                    );
                    ui.text(tr(lang, "CATEGORY", "КАТЕГОРИЯ"))
                        .text_size(10)
                        .font_bold()
                        .text_color(theme.text2);
                });
                let cat_resp = form_input(
                    ui,
                    &theme,
                    &mut editor.category_query,
                    tr(
                        lang,
                        "Search category / game...",
                        "Поиск категории / игры...",
                    ),
                );
                if cat_resp.changed() {
                    editor.dropdown_open = true;
                    let q = editor.category_query.trim().to_string();
                    if q != editor.last_searched_query && q.len() >= 2 {
                        editor.last_searched_query = q.clone();
                        actions.search_categories = Some((platform, q));
                    }
                }

                if editor.dropdown_open && !categories.is_empty() {
                    ui.column()
                        .w_fill()
                        .max_h(180)
                        .p(4)
                        .gap(2)
                        .rounded(8)
                        .bg(theme.surface2)
                        .border(1, theme.border)
                        .overflow_hidden()
                        .children(|ui| {
                            ui.scroll()
                                .w_fill()
                                .max_h(172)
                                .scrollbar(Scrollbar::Auto)
                                .children(|ui| {
                                    for cat in categories {
                                        let (_, row_resp) = ui
                                            .row()
                                            .w_fill()
                                            .px(8)
                                            .py(6)
                                            .rounded(6)
                                            .hover(|s| s.bg(theme.accent.tint12))
                                            .items_center()
                                            .children_with_response(|ui| {
                                                ui.text(&cat.name)
                                                    .text_size(12)
                                                    .text_color(theme.text)
                                                    .truncate();
                                            });
                                        if row_resp.hovered() {
                                            ui.set_cursor(CursorIcon::Pointer);
                                        }
                                        if row_resp.clicked() {
                                            editor.selected_category_id = cat.id.clone();
                                            editor.selected_category_name = cat.name.clone();
                                            editor.category_query = cat.name.clone();
                                            editor.last_searched_query = cat.name.clone();
                                            editor.dropdown_open = false;
                                        }
                                    }
                                });
                        });
                }
            }
        });
}

/// Renders the `SavedAccounts` section (used at the bottom of `PlatformsPanel` and reusable inside
/// Account Selector modals).
fn render_saved_accounts_section(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    platforms_ui: &mut PlatformsUiState,
    accounts: &[Account],
    active_accounts: &HashMap<Platform, Account>,
    actions: &mut PendingPlatformActions,
) {
    let theme = runtime.resolved_theme;
    let lang = runtime.prefs.app_settings.language;
    let rt_handle = runtime.tokio_rt.handle().clone();

    ui.column().w_fill().gap(12).children(|ui| {
        // Section header
        ui.column().pl(8).gap(4).children(|ui| {
            ui.row().gap(8).items_center().children(|ui| {
                ui_icon(ui, &mut runtime.icon_cache, UiIcon::Users, 18.0, theme.text);
                ui.text(tr(lang, "Saved Accounts", "Сохранённые аккаунты"))
                    .text_size(20)
                    .font_bold()
                    .text_color(theme.text);
            });
            ui.text(tr(
                lang,
                "Click any saved account to make it the active login for its platform",
                "Нажмите на любой сохранённый аккаунт, чтобы сделать его активным",
            ))
            .text_size(12)
            .text_color(theme.text2);
        });

        // 4-platform rows panel
        ui.column()
            .w_fill()
            .bg(theme.surface)
            .border(1, theme.border)
            .rounded(12)
            .px(16)
            .py(6)
            .children(|ui| {
                for (idx, platform) in PLATFORM_ORDER.iter().copied().enumerate() {
                    if idx > 0 {
                        hairline_h(ui, theme.border);
                    }
                    let brand = theme.platform_colors.for_platform(platform);
                    let emblem_fg = if platform == Platform::Kick {
                        Color::hex(0x000000)
                    } else {
                        Color::hex(0xFFFFFF)
                    };
                    let plat_accounts: Vec<&Account> =
                        accounts.iter().filter(|a| a.platform == platform).collect();
                    let active_id = active_accounts.get(&platform).map(|a| a.id.as_str());

                    ui.row()
                        .w_fill()
                        .py(14)
                        .gap(16)
                        .items_start()
                        .children(|ui| {
                            // Left identity column (180px)
                            ui.row().w(180).gap(12).items_center().children(|ui| {
                                ui.row()
                                    .size(40, 40)
                                    .rounded(10)
                                    .bg(brand)
                                    .center()
                                    .children(|ui| {
                                        ui_icon(
                                            ui,
                                            &mut runtime.icon_cache,
                                            UiIcon::for_platform(platform),
                                            20.0,
                                            emblem_fg,
                                        );
                                    });
                                ui.column().w_fill().gap(2).children(|ui| {
                                    ui.text(platform.display_name())
                                        .text_size(13)
                                        .font_bold()
                                        .text_color(theme.text);
                                    let sub = match active_accounts.get(&platform) {
                                        Some(acc) => format!("@{}", acc.username),
                                        None => match lang {
                                            Language::En => {
                                                format!("{} saved", plat_accounts.len())
                                            }
                                            Language::Ru => {
                                                format!("Сохранено: {}", plat_accounts.len())
                                            }
                                        },
                                    };
                                    ui.text(sub)
                                        .text_size(11)
                                        .text_color(theme.text2)
                                        .truncate();
                                });
                            });

                            // Right accounts list
                            ui.column().fill().gap(4).children(|ui| {
                                if plat_accounts.is_empty() {
                                    ui.row().py(10).children(|ui| {
                                        ui.text(tr(
                                            lang,
                                            "No saved accounts",
                                            "Нет сохранённых аккаунтов",
                                        ))
                                        .text_size(12)
                                        .text_color(theme.text2);
                                    });
                                } else {
                                    for acc in plat_accounts {
                                        let is_active = active_id == Some(acc.id.as_str());
                                        let is_anonymous_mode = active_id.is_none();

                                        ui.key(acc.id.as_str(), |ui| {
                                            let (_, row_resp) = ui
                                                .row()
                                                .w_fill()
                                                .px(10)
                                                .py(7)
                                                .gap(10)
                                                .rounded(8)
                                                .items_center()
                                                .hover(|s| s.bg(theme.fill_hover))
                                                .children_with_response(|ui| {
                                                    avatar_circle(
                                                        ui,
                                                        &mut runtime.image_cache,
                                                        Some(&rt_handle),
                                                        acc.avatar_url.as_deref(),
                                                        &acc.display_name,
                                                        None,
                                                        34.0,
                                                    );
                                                    ui.column().fill().gap(1).children(|ui| {
                                                        ui.text(&acc.display_name)
                                                            .text_size(13)
                                                            .font_semibold()
                                                            .text_color(theme.text)
                                                            .truncate();
                                                        ui.text(format!("@{}", acc.username))
                                                            .text_size(12)
                                                            .text_color(theme.text2)
                                                            .truncate();
                                                    });

                                                    if is_active {
                                                        ui.row()
                                                            .px(8)
                                                            .py(3)
                                                            .rounded(999)
                                                            .bg(Color::hex(0x22C55E).alpha(0.12))
                                                            .border(
                                                                1,
                                                                Color::hex(0x22C55E).alpha(0.28),
                                                            )
                                                            .children(|ui| {
                                                                ui.text(tr(
                                                                    lang,
                                                                    "ACTIVE",
                                                                    "АКТИВЕН",
                                                                ))
                                                                .text_size(10)
                                                                .font_bold()
                                                                .text_color(Color::hex(0x22C55E));
                                                            });
                                                    } else if is_anonymous_mode {
                                                        ui.row()
                                                            .px(8)
                                                            .py(3)
                                                            .rounded(999)
                                                            .bg(theme.fill)
                                                            .border(1, theme.border)
                                                            .children(|ui| {
                                                                ui.text(tr(
                                                                    lang,
                                                                    "ANONYMOUS",
                                                                    "АНОНИМНО",
                                                                ))
                                                                .text_size(10)
                                                                .font_bold()
                                                                .text_color(theme.text2);
                                                            });
                                                    }

                                                    let menu_btn = icon_button(
                                                        ui,
                                                        &mut runtime.icon_cache,
                                                        &theme,
                                                        UiIcon::MoreVertical,
                                                        28.0,
                                                        16.0,
                                                        6.0,
                                                        false,
                                                        false,
                                                        Some(tr(
                                                            lang,
                                                            "Account options",
                                                            "Параметры аккаунта",
                                                        )),
                                                    );
                                                    if menu_btn.clicked() {
                                                        let rect = menu_btn.rect();
                                                        platforms_ui.account_menu = Some((
                                                            platform,
                                                            acc.id.clone(),
                                                            (rect.x - 156.0).max(8.0),
                                                            rect.y + rect.h + 4.0,
                                                        ));
                                                    }
                                                });

                                            if !is_active && row_resp.hovered() {
                                                ui.set_cursor(CursorIcon::Pointer);
                                            }
                                            if !is_active && row_resp.clicked() {
                                                actions.set_active =
                                                    Some((platform, Some(acc.id.clone())));
                                            }
                                        });
                                    }
                                }
                            });
                        });
                }
            });
    });
}

fn render_add_account_dropdown(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    platforms_ui: &mut PlatformsUiState,
    actions: &mut PendingPlatformActions,
) {
    let Some((platform, x, y)) = platforms_ui.add_menu_platform else {
        return;
    };
    let theme = runtime.resolved_theme;
    let lang = runtime.prefs.app_settings.language;
    let mut close = ui.take_key(Key::Escape);

    let (_, resp) = ui
        .overlay(Place::At(x, y))
        .w(240)
        .p(4)
        .rounded(7)
        .bg(theme.popover)
        .border(1, theme.border)
        .shadow_md()
        .children_with_response(|ui| {
            let (_, open_r) = ui
                .column()
                .w_fill()
                .px(10)
                .py(7)
                .gap(2)
                .rounded(5)
                .hover(|s| s.bg(theme.fill_hover))
                .children_with_response(|ui| {
                    ui.text(tr(lang, "Open in browser", "Открыть в браузере"))
                        .text_size(12)
                        .font_semibold()
                        .text_color(theme.text);
                    ui.text(tr(
                        lang,
                        "Start sign-in flow in your default browser",
                        "Начать вход в браузере по умолчанию",
                    ))
                    .text_size(11)
                    .text_color(theme.text2);
                });
            if open_r.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if open_r.clicked() {
                actions.start_oauth = Some(platform);
                close = true;
            }

            let (_, copy_r) = ui
                .column()
                .w_fill()
                .px(10)
                .py(7)
                .gap(2)
                .rounded(5)
                .hover(|s| s.bg(theme.fill_hover))
                .children_with_response(|ui| {
                    ui.text(tr(lang, "Copy auth link", "Скопировать ссылку входа"))
                        .text_size(12)
                        .font_semibold()
                        .text_color(theme.text);
                    ui.text(tr(
                        lang,
                        "Copy sign-in URL to clipboard for another browser",
                        "Скопировать ссылку авторизации для другого браузера",
                    ))
                    .text_size(11)
                    .text_color(theme.text2);
                });
            if copy_r.hovered() {
                ui.set_cursor(CursorIcon::Pointer);
            }
            if copy_r.clicked() {
                actions.copy_auth_link = Some(platform);
                close = true;
            }
        });

    if clicked_outside_rects(ui, &[resp.rect()]) {
        close = true;
    }
    if close {
        platforms_ui.add_menu_platform = None;
    }
}

fn render_saved_account_menu(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    platforms_ui: &mut PlatformsUiState,
    actions: &mut PendingPlatformActions,
) {
    let Some((platform, account_id, x, y)) = platforms_ui.account_menu.clone() else {
        return;
    };
    let theme = runtime.resolved_theme;
    let lang = runtime.prefs.app_settings.language;
    let is_active = runtime
        .active_accounts
        .get(&platform)
        .is_some_and(|a| a.id == account_id);
    let mut close = ui.take_key(Key::Escape);

    let (_, resp) = ui
        .overlay(Place::At(x, y))
        .w(188)
        .p(4)
        .rounded(7)
        .bg(theme.popover)
        .border(1, theme.border)
        .shadow_md()
        .children_with_response(|ui| {
            if is_active
                && menu_item_row(
                    ui,
                    &mut runtime.icon_cache,
                    &theme,
                    Some(UiIcon::Eye),
                    tr(lang, "Use anonymously", "Войти анонимно"),
                    false,
                )
                .clicked()
            {
                actions.set_active = Some((platform, None));
                close = true;
            }
            if menu_item_row(
                ui,
                &mut runtime.icon_cache,
                &theme,
                Some(UiIcon::Trash),
                tr(lang, "Forget account", "Забыть аккаунт"),
                true,
            )
            .clicked()
            {
                actions.forget_account = Some(account_id.clone());
                close = true;
            }
        });

    if clicked_outside_rects(ui, &[resp.rect()]) {
        close = true;
    }
    if close {
        platforms_ui.account_menu = None;
    }
}

fn apply_pending_platform_actions(
    runtime: &mut AppRuntime,
    platforms_ui: &mut PlatformsUiState,
    actions: PendingPlatformActions,
) {
    if let Some(p) = actions.start_oauth {
        runtime.start_oauth_login(p);
    }
    if let Some(p) = actions.copy_auth_link {
        runtime.request_oauth_link(p);
    }
    if let Some((p, id)) = actions.set_active {
        runtime.set_active_account(p, id.as_deref());
        if id.is_some() {
            platforms_ui.expanded.insert(p, true);
        }
    }
    if let Some(id) = actions.forget_account {
        runtime.remove_account(&id);
    }
    if let Some((p, q)) = actions.search_categories {
        runtime.search_stream_categories(p, q);
    }
    if let Some((p, title, cat_id, cat_name)) = actions.save_stream {
        runtime.update_stream_info(p, title, cat_id, cat_name);
    }
    if let Some(p) = actions.refresh_stream {
        runtime.fetch_stream_editor_info(p);
    }
}

/// Reusable modal wrapper for the `openAccountSelector` action hotkey.
#[allow(dead_code)]
pub fn render_account_selector_modal(
    ui: &mut Ui<'_>,
    runtime: &mut AppRuntime,
    platforms_ui: &mut PlatformsUiState,
) -> bool {
    let theme = runtime.resolved_theme;
    let lang = runtime.prefs.app_settings.language;
    let (_, win_h) = ui.window_size();
    let list_max_h = ((win_h * 0.85).max(200.0) - 68.0).clamp(140.0, 500.0);
    let accounts = runtime.accounts.clone();
    let active_accounts = runtime.active_accounts.clone();
    let mut actions = PendingPlatformActions::default();
    let mut modal_icons = crate::assets::IconCache::new(64);

    let dismissed = crate::ui::widgets::modal_backdrop_and_card(
        ui,
        &theme,
        660.0,
        tr(lang, "Account Selector", "Выбор аккаунта"),
        &mut modal_icons,
        |ui, _| {
            ui.scroll()
                .w_fill()
                .max_h(list_max_h)
                .scrollbar(Scrollbar::Auto)
                .children(|ui| {
                    ui.column().w_fill().p(16).children(|ui| {
                        render_saved_accounts_section(
                            ui,
                            runtime,
                            platforms_ui,
                            &accounts,
                            &active_accounts,
                            &mut actions,
                        );
                    });
                });
        },
    );

    render_saved_account_menu(ui, runtime, platforms_ui, &mut actions);
    apply_pending_platform_actions(runtime, platforms_ui, actions);
    dismissed
}

// Keep unused Side import clean if not needed
const _: fn(Side) = |_| {};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_order_matches_gpuix_spec() {
        assert_eq!(
            PLATFORM_ORDER,
            [
                Platform::Twitch,
                Platform::YouTube,
                Platform::VkPlay,
                Platform::Kick,
            ]
        );
    }

    #[test]
    fn status_summary_handles_connected_connecting_error_and_anonymous() {
        let dummy_acc = Account {
            id: "twitch:1".to_string(),
            platform: Platform::Twitch,
            platform_user_id: "1".to_string(),
            username: "tester".to_string(),
            display_name: "Tester".to_string(),
            avatar_url: None,
            scopes: vec![],
            created_at: 0,
            updated_at: 0,
        };
        let conn_ok = PlatformConnectionState {
            platform: Platform::Twitch,
            status: PlatformStatus::Connected,
            error: None,
            mode: crate::model::ConnectionMode::Authenticated,
            channel_login: None,
            channel_id: None,
        };
        let (dot, label) =
            platform_status_summary(Platform::Twitch, Some(&dummy_acc), 2, Some(&conn_ok));
        assert_eq!(dot, Color::hex(0x22C55E));
        assert_eq!(label, "Connected (2 accounts)");

        let (dot_anon, label_anon) =
            platform_status_summary(Platform::Twitch, None, 1, Some(&conn_ok));
        assert_eq!(dot_anon, Color::hex(0x22C55E));
        assert_eq!(label_anon, "Connected (anonymous)");

        let conn_err = PlatformConnectionState {
            platform: Platform::Kick,
            status: PlatformStatus::Error,
            error: Some("timeout".to_string()),
            mode: crate::model::ConnectionMode::Anonymous,
            channel_login: None,
            channel_id: None,
        };
        let (dot_err, label_err) =
            platform_status_summary(Platform::Kick, None, 0, Some(&conn_err));
        assert_eq!(dot_err, Color::hex(0xEF4444));
        assert_eq!(label_err, "timeout");
    }
}
